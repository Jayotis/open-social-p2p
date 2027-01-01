//! A small HTTP server on 127.0.0.1, so the phone's video player and image
//! widgets can load media from the home node by URL.
//!
//! Each HTTP request becomes one `ReadBlob` over the connection to the home
//! node. A `Range` header becomes an offset and length, so seeking works.
//! Media the node is still fetching arrives as the node gets it.
//! Other apps on the phone can reach 127.0.0.1 too, so every URL carries a
//! random token and requests without it are refused.
//!
//! Only what players need is supported: GET and HEAD, single byte ranges,
//! one request per connection.
//!
//! iOS takes back the sockets of an app it suspends, and a listening socket
//! it has taken back fails from then on. So the server opens a new one when
//! its socket fails, and when the app comes back to the foreground
//! (`reopen`), on the same port if it can, so URLs already handed out keep
//! working.

use std::{
    net::Ipv4Addr,
    sync::{
        Arc, Weak,
        atomic::{AtomicU16, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result};
use osp_proto::{BlobHash, CommunityId};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::Notify,
    task::JoinHandle,
};
use tracing::{debug, info, warn};

use crate::Client;

/// Longest request head accepted.
const MAX_HEAD: usize = 8 * 1024;
const HEAD_TIMEOUT: Duration = Duration::from_secs(10);
/// What a URL says before the community its blob is opened in.
const IN: &str = "in=";

pub(crate) struct MediaServer {
    /// Can change when the socket is replaced.
    port: Arc<AtomicU16>,
    token: String,
    reopen: Arc<Notify>,
    task: JoinHandle<()>,
}

impl MediaServer {
    /// Holds the client weakly, so the server never keeps it alive.
    pub async fn start(client: Weak<Client>) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .context("starting the media server")?;
        let port = Arc::new(AtomicU16::new(listener.local_addr()?.port()));
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
        let token = data_encoding::HEXLOWER.encode(&bytes);
        let reopen = Arc::new(Notify::new());
        let task = tokio::spawn(serve(
            listener,
            port.clone(),
            reopen.clone(),
            client,
            token.clone(),
        ));
        Ok(Self {
            port,
            token,
            reopen,
            task,
        })
    }

    /// With a `community`, the node gets the blob from that community's
    /// nodes, as it's opened in a post there.
    pub fn url(
        &self,
        community: Option<&CommunityId>,
        blob: &BlobHash,
        media_type: &str,
    ) -> String {
        let ext = match media_type {
            "video/mp4" => "mp4",
            "image/webp" => "webp",
            _ => "bin",
        };
        let port = self.port.load(Ordering::Relaxed);
        let within = community.map_or_else(String::new, |c| format!("?{IN}{c}"));
        format!(
            "http://127.0.0.1:{port}/{}/{blob}.{ext}{within}",
            self.token
        )
    }

    /// Replaces the listening socket, for when the app comes back to the
    /// foreground.
    pub fn reopen(&self) {
        self.reopen.notify_one();
    }
}

impl Drop for MediaServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn serve(
    mut listener: TcpListener,
    port: Arc<AtomicU16>,
    reopen: Arc<Notify>,
    client: Weak<Client>,
    token: String,
) {
    let token = Arc::new(token);
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => Some(accepted),
            () = reopen.notified() => None,
        };
        let stream = match accepted {
            Some(Ok((stream, _))) => stream,
            Some(Err(e)) => {
                warn!("the media server's socket failed ({e}); opening a new one");
                listener = replace(listener, &port).await;
                continue;
            }
            None => {
                listener = replace(listener, &port).await;
                continue;
            }
        };
        let (client, token) = (client.clone(), token.clone());
        tokio::spawn(async move {
            if let Err(e) = handle(stream, &client, &token).await {
                debug!("media request failed: {e:#}");
            }
        });
    }
}

/// Closes a listening socket and opens another, on the same port if it's
/// free. Requests already being served carry on.
async fn replace(old: TcpListener, port: &AtomicU16) -> TcpListener {
    let same = port.load(Ordering::Relaxed);
    drop(old);
    loop {
        for wanted in [same, 0] {
            let opened = TcpListener::bind((Ipv4Addr::LOCALHOST, wanted))
                .await
                .and_then(|l| l.local_addr().map(|addr| (l, addr.port())));
            match opened {
                Ok((listener, now)) => {
                    if now == same {
                        debug!("reopened the media server's socket");
                    } else {
                        info!("the media server moved from port {same} to {now}");
                    }
                    port.store(now, Ordering::Relaxed);
                    return listener;
                }
                Err(e) => debug!("couldn't open the media server's socket on port {wanted}: {e}"),
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// What a request asked for, once its head is parsed.
#[derive(Debug, PartialEq, Eq)]
struct MediaRequest {
    head_only: bool,
    blob: BlobHash,
    community: Option<CommunityId>,
    content_type: &'static str,
    /// First byte and, optionally, last byte (inclusive), from `Range`.
    range: Option<(u64, Option<u64>)>,
}

async fn handle(stream: TcpStream, client: &Weak<Client>, token: &str) -> Result<()> {
    respond(stream, token, async |community, blob, offset, len| {
        let client = client.upgrade()?;
        Some(client.read_blob(community, &blob, offset, len).await)
    })
    .await
}

/// Answers one request, with `read` asking the home node for the bytes:
/// `None` if there's no client any more. Dropping what `read` returns, or
/// the future still waiting for it, tells the node to stop.
async fn respond<B: AsyncRead + Unpin>(
    stream: TcpStream,
    token: &str,
    read: impl AsyncFnOnce(Option<CommunityId>, BlobHash, u64, Option<u64>) -> Option<Result<(u64, B)>>,
) -> Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader).take(MAX_HEAD as u64);
    let head = tokio::time::timeout(HEAD_TIMEOUT, read_head(&mut reader))
        .await
        .context("request head timed out")??;
    let req = match parse(&head, token) {
        Ok(req) => req,
        Err(status) => {
            debug!("refused a media request: {status}");
            return respond_error(&mut writer, status).await;
        }
    };
    // Without the head's size limit, so it's only the player hanging up
    // that ends a read.
    let mut reader = reader.into_inner();

    let (offset, len) = match req.range {
        _ if req.head_only => (0, Some(0)),
        None => (0, None),
        Some((first, None)) => (first, None),
        Some((first, Some(last))) => (first, Some(last.saturating_sub(first) + 1)),
    };
    // The node may be waiting for bytes still on their way to it. A player
    // that seeks elsewhere meanwhile hangs up, and the node can stop.
    let found = tokio::select! {
        found = read(req.community, req.blob, offset, len) => found,
        () = hung_up(&mut reader) => return Ok(()),
    };
    let (size, body) = match found {
        None => return respond_error(&mut writer, "503 Service Unavailable").await,
        Some(Ok(found)) => found,
        Some(Err(e)) => {
            debug!("home node couldn't serve {}: {e:#}", req.blob.fmt_short());
            return respond_error(&mut writer, "502 Bad Gateway").await;
        }
    };

    let mut headers = format!(
        "Content-Type: {}\r\nAccept-Ranges: bytes\r\n\
         Cache-Control: private, max-age=31536000, immutable\r\nConnection: close\r\n",
        req.content_type
    );
    let (status, body_len) = match req.range {
        Some((first, last)) if !req.head_only => {
            if first >= size {
                headers.push_str(&format!("Content-Range: bytes */{size}\r\n"));
                let resp = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\n{headers}Content-Length: 0\r\n\r\n"
                );
                return Ok(writer.write_all(resp.as_bytes()).await?);
            }
            let last = last.unwrap_or(u64::MAX).min(size - 1);
            headers.push_str(&format!("Content-Range: bytes {first}-{last}/{size}\r\n"));
            ("206 Partial Content", last - first + 1)
        }
        _ => ("200 OK", size),
    };
    let resp = format!("HTTP/1.1 {status}\r\n{headers}Content-Length: {body_len}\r\n\r\n");
    writer.write_all(resp.as_bytes()).await?;
    if !req.head_only {
        // Stops early if the player hangs up (a seek, say); dropping the
        // stream then tells the node to stop sending.
        let mut body = body.take(body_len);
        tokio::select! {
            copied = tokio::io::copy(&mut body, &mut writer) => {
                copied?;
            }
            () = hung_up(&mut reader) => return Ok(()),
        }
    }
    writer.shutdown().await?;
    Ok(())
}

/// Returns once the player closes the connection. Players send nothing
/// after their request (one per connection), so anything else is ignored.
async fn hung_up<R: AsyncRead + Unpin>(reader: &mut R) {
    let mut buf = [0u8; 256];
    while let Ok(n) = reader.read(&mut buf).await {
        if n == 0 {
            return;
        }
    }
}

/// Reads up to and including the blank line that ends the request head.
async fn read_head<R: AsyncBufReadExt + Unpin>(reader: &mut R) -> Result<String> {
    let mut head = String::new();
    loop {
        let n = reader.read_line(&mut head).await?;
        anyhow::ensure!(n > 0, "connection closed before the request was complete");
        if head.ends_with("\r\n\r\n") || head.ends_with("\n\n") {
            return Ok(head);
        }
    }
}

/// Parses a request head. On failure, returns the HTTP status to send.
fn parse(head: &str, token: &str) -> Result<MediaRequest, &'static str> {
    let mut lines = head.lines();
    let mut request_line = lines.next().unwrap_or("").split(' ');
    let method = request_line.next().unwrap_or("");
    let target = request_line.next().unwrap_or("");
    let head_only = match method {
        "GET" => false,
        "HEAD" => true,
        _ => return Err("405 Method Not Allowed"),
    };

    // /<token>/<blob hash>.<ext>, and ?in=<community> if it's opened in one
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut parts = path.trim_start_matches('/').splitn(2, '/');
    let given = parts.next().unwrap_or("");
    // Compare hashes, which takes the same time however much of the token matches.
    if blake3::hash(given.as_bytes()) != blake3::hash(token.as_bytes()) {
        return Err("403 Forbidden");
    }
    let file = parts.next().unwrap_or("");
    let (hash, ext) = file.split_once('.').unwrap_or((file, ""));
    let blob: BlobHash = hash.parse().map_err(|_| "404 Not Found")?;
    // One that can't be read is refused: without it, the node would go and
    // ask others than the community's nodes.
    let community = match query {
        "" => None,
        q => Some(
            q.strip_prefix(IN)
                .and_then(|c| c.parse().ok())
                .ok_or("404 Not Found")?,
        ),
    };
    let content_type = match ext {
        "mp4" => "video/mp4",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    };

    let range = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("range"))
        .and_then(|(_, value)| parse_range(value.trim()));
    Ok(MediaRequest {
        head_only,
        blob,
        community,
        content_type,
        range,
    })
}

/// `bytes=FIRST-` or `bytes=FIRST-LAST`. Anything else (suffix ranges,
/// several ranges) is ignored, and the whole blob is sent, as HTTP allows.
fn parse_range(value: &str) -> Option<(u64, Option<u64>)> {
    let spec = value.strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    let (first, last) = spec.split_once('-')?;
    let first: u64 = first.trim().parse().ok()?;
    let last = match last.trim() {
        "" => None,
        s => Some(s.parse::<u64>().ok().filter(|l| *l >= first)?),
    };
    Some((first, last))
}

async fn respond_error<W: AsyncWriteExt + Unpin>(writer: &mut W, status: &str) -> Result<()> {
    let resp = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    writer.write_all(resp.as_bytes()).await?;
    writer.shutdown().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn blob() -> BlobHash {
        BlobHash::from_bytes([9; 32])
    }

    #[test]
    fn parses_player_requests() {
        let head = format!(
            "GET /{TOKEN}/{}.mp4 HTTP/1.1\r\nHost: 127.0.0.1\r\nrange: bytes=100-\r\n\r\n",
            blob()
        );
        let req = parse(&head, TOKEN).unwrap();
        assert_eq!(
            req,
            MediaRequest {
                head_only: false,
                blob: blob(),
                community: None,
                content_type: "video/mp4",
                range: Some((100, None)),
            }
        );
        let head = format!("HEAD /{TOKEN}/{}.webp HTTP/1.1\r\n\r\n", blob());
        let req = parse(&head, TOKEN).unwrap();
        assert!(req.head_only);
        assert_eq!(req.content_type, "image/webp");
        assert_eq!(req.range, None);
    }

    /// A blob opened in a community says so in its URL, and one that names
    /// no community anyone could read is refused, not opened as any other.
    #[tokio::test]
    async fn a_url_says_the_community_a_blob_is_opened_in() {
        let server = MediaServer::start(Weak::new()).await.unwrap();
        let community = CommunityId::from_bytes([3; 32]);
        let asked = |url: String| {
            let path = url.splitn(4, '/').nth(3).unwrap().to_string();
            parse(&format!("GET /{path} HTTP/1.1\r\n\r\n"), &server.token)
        };
        let req = asked(server.url(Some(&community), &blob(), "video/mp4")).unwrap();
        assert_eq!((req.blob, req.community), (blob(), Some(community)));
        assert_eq!(req.content_type, "video/mp4");
        let plain = server.url(None, &blob(), "video/mp4");
        assert_eq!(asked(plain.clone()).unwrap().community, None);
        for wrong in ["?in=", "?in=gardeners", "?c=3"] {
            assert_eq!(asked(format!("{plain}{wrong}")), Err("404 Not Found"));
        }
    }

    #[test]
    fn refuses_wrong_token_method_or_blob() {
        let wrong = format!("GET /nottoken/{}.mp4 HTTP/1.1\r\n\r\n", blob());
        assert_eq!(parse(&wrong, TOKEN), Err("403 Forbidden"));
        let no_token = format!("GET /{}.mp4 HTTP/1.1\r\n\r\n", blob());
        assert_eq!(parse(&no_token, TOKEN), Err("403 Forbidden"));
        let post = format!("POST /{TOKEN}/{}.mp4 HTTP/1.1\r\n\r\n", blob());
        assert_eq!(parse(&post, TOKEN), Err("405 Method Not Allowed"));
        let bad_blob = format!("GET /{TOKEN}/../etc/passwd HTTP/1.1\r\n\r\n");
        assert_eq!(parse(&bad_blob, TOKEN), Err("404 Not Found"));
    }

    /// Sends a GET for `url` and returns the response's status line.
    async fn status_line(url: &str) -> std::io::Result<String> {
        let rest = url.strip_prefix("http://").unwrap();
        let (addr, path) = rest.split_once('/').unwrap();
        let mut stream = TcpStream::connect(addr).await?;
        stream
            .write_all(format!("GET /{path} HTTP/1.1\r\n\r\n").as_bytes())
            .await?;
        let mut resp = String::new();
        stream.read_to_string(&mut resp).await?;
        Ok(resp.lines().next().unwrap_or("").to_string())
    }

    #[tokio::test]
    async fn replaces_a_socket_on_the_same_port() {
        let old = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let before = old.local_addr().unwrap().port();
        let port = AtomicU16::new(before);
        let new = replace(old, &port).await;
        assert_eq!(new.local_addr().unwrap().port(), before);
        assert_eq!(port.load(Ordering::Relaxed), before);
    }

    #[tokio::test]
    async fn serves_the_same_urls_after_reopening() {
        // No client: every request gets a 503, which is enough to show
        // the socket is served.
        let server = MediaServer::start(Weak::new()).await.unwrap();
        let url = server.url(None, &blob(), "video/mp4");
        assert!(status_line(&url).await.unwrap().contains("503"));

        server.reopen();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(server.url(None, &blob(), "video/mp4"), url);
        assert!(status_line(&url).await.unwrap().contains("503"));
    }

    /// A player that sent its request for a video, and the server's side
    /// of the connection answering it with `read`, to be run alongside.
    async fn player<B: AsyncRead + Unpin>(
        read: impl AsyncFnOnce(
            Option<CommunityId>,
            BlobHash,
            u64,
            Option<u64>,
        ) -> Option<Result<(u64, B)>>,
    ) -> (TcpStream, impl Future<Output = Result<()>>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let mut player = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (stream, _) = listener.accept().await.unwrap();
        let head = format!("GET /{TOKEN}/{}.mp4 HTTP/1.1\r\n\r\n", blob());
        player.write_all(head.as_bytes()).await.unwrap();
        (player, respond(stream, TOKEN, read))
    }

    /// Long enough for a server that stops when the player hangs up.
    const PROMPTLY: Duration = Duration::from_secs(5);

    /// A player that seeks elsewhere while the node is still fetching what
    /// it asked for hangs up before any of it came: the read the node is
    /// answering is dropped, so the node stops (`send.stopped()` there).
    #[tokio::test]
    async fn a_player_hanging_up_before_the_bytes_come_stops_the_read() {
        let (held, dropped) = tokio::sync::oneshot::channel::<()>();
        let (player, server) = player(async move |_, _, _, _| {
            // The node hasn't got the bytes yet, and never does here.
            let _held = held;
            std::future::pending::<Option<Result<(u64, tokio::io::Empty)>>>().await
        })
        .await;
        let hanging_up = async {
            // The server is waiting on the read before the player goes.
            tokio::time::sleep(Duration::from_millis(100)).await;
            drop(player);
        };
        let (served, ()) =
            tokio::time::timeout(PROMPTLY, async { tokio::join!(server, hanging_up) })
                .await
                .expect("still waiting on the read");
        served.unwrap();
        assert!(dropped.await.is_err(), "the read is dropped");
    }

    /// One that hangs up partway through, while the node is waiting for
    /// more of the video, so nothing is being written that could fail:
    /// the stream from the node is dropped all the same.
    #[tokio::test]
    async fn a_player_hanging_up_partway_stops_the_stream() {
        let (mut node, body) = tokio::io::duplex(64 * 1024);
        node.write_all(b"the first bytes").await.unwrap();
        let (mut player, server) =
            player(async move |_, _, _, _| Some(Ok((1_000_000, body)))).await;
        let watching = async {
            let mut got = Vec::new();
            let mut buf = [0u8; 1024];
            while !got.ends_with(b"the first bytes") {
                let n = player.read(&mut buf).await.unwrap();
                assert!(n > 0, "closed early: {}", String::from_utf8_lossy(&got));
                got.extend_from_slice(&buf[..n]);
            }
            assert!(
                got.starts_with(b"HTTP/1.1 200 OK"),
                "{}",
                String::from_utf8_lossy(&got)
            );
            drop(player);
        };
        let (served, ()) = tokio::time::timeout(PROMPTLY, async { tokio::join!(server, watching) })
            .await
            .expect("still serving");
        served.unwrap();
        // The server's end of the node's stream is gone.
        assert!(node.write_all(b"more").await.is_err());
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-"), Some((0, None)));
        assert_eq!(parse_range("bytes=10-19"), Some((10, Some(19))));
        assert_eq!(parse_range("bytes=-500"), None);
        assert_eq!(parse_range("bytes=0-1,5-9"), None);
        assert_eq!(parse_range("bytes=20-10"), None);
        assert_eq!(parse_range("items=0-1"), None);
    }
}
