//! Frame format shared by all osp protocols: a 4-byte big-endian length
//! followed by that many bytes of JSON.

use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Frames larger than this are refused, so a peer can't make us allocate without bound.
pub const MAX_FRAME_LEN: u32 = 16 * 1024 * 1024;

pub async fn write_frame<W, T>(writer: &mut W, msg: &T) -> Result<()>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let bytes = serde_json::to_vec(msg)?;
    let len = u32::try_from(bytes.len())
        .ok()
        .filter(|len| *len <= MAX_FRAME_LEN)
        .context("frame too large")?;
    writer.write_all(&len.to_be_bytes()).await?;
    // DEMONSTRATION ONLY: the asker's computer is busy just then, between a
    // request's two pieces. A reply goes as ever.
    if std::any::type_name::<T>().contains("Request")
        && let Ok(ms) = std::env::var("DEMO_PAUSE_BETWEEN_PIECES_MS")
    {
        tokio::time::sleep(std::time::Duration::from_millis(ms.parse()?)).await;
    }
    writer.write_all(&bytes).await?;
    writer.flush().await?;
    Ok(())
}

pub async fn read_frame<R, T>(reader: &mut R) -> Result<T>
where
    R: AsyncRead + Unpin,
    T: DeserializeOwned,
{
    read_frame_max(reader, MAX_FRAME_LEN).await
}

/// Like [`read_frame`], but refuses frames longer than `max` bytes. Requests
/// from other parties are small, so reading them with a small limit stops a
/// stranger making us hold a large frame.
pub async fn read_frame_max<R, T>(reader: &mut R, max: u32) -> Result<T>
where
    R: AsyncRead + Unpin,
    T: DeserializeOwned,
{
    Ok(read_frame_sized(reader, max).await?.0)
}

/// Like [`read_frame_max`], and also says how many bytes the frame held, for
/// a protocol that lets only some requests be as long as `max`.
pub async fn read_frame_sized<R, T>(reader: &mut R, max: u32) -> Result<(T, u32)>
where
    R: AsyncRead + Unpin,
    T: DeserializeOwned,
{
    let len = reader.read_u32().await?;
    ensure!(
        len <= max,
        "frame of {len} bytes exceeds the {max}-byte limit"
    );
    // Grows as bytes arrive, so announcing a large frame and then stalling
    // costs only what was actually sent.
    let mut buf = Vec::with_capacity(len.min(64 * 1024) as usize);
    reader.take(u64::from(len)).read_to_end(&mut buf).await?;
    ensure!(buf.len() == len as usize, "frame ended early");
    Ok((
        serde_json::from_slice(&buf).context("malformed frame")?,
        len,
    ))
}

/// Whether a read failed because the frame held well-formed JSON this side
/// doesn't know: a request op or field added after it was built. The
/// sender is newer, and this side needs an update.
pub fn is_unknown_message(e: &anyhow::Error) -> bool {
    e.chain()
        .filter_map(|cause| cause.downcast_ref::<serde_json::Error>())
        .any(serde_json::Error::is_data)
}

/// What a node answers a request it doesn't know.
pub const UPDATE_YOUR_NODE: &str =
    "your node doesn't know this request yet; update your node to use it";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::SocialRequest;

    #[tokio::test]
    async fn frame_round_trip() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        write_frame(
            &mut a,
            &SocialRequest::GetOutbox {
                since: 7,
                limit: 10,
            },
        )
        .await
        .unwrap();
        let got: SocialRequest = read_frame(&mut b).await.unwrap();
        assert!(matches!(
            got,
            SocialRequest::GetOutbox {
                since: 7,
                limit: 10
            }
        ));
    }

    #[tokio::test]
    async fn oversized_frame_is_refused() {
        let (mut a, mut b) = tokio::io::duplex(64);
        a.write_all(&(MAX_FRAME_LEN + 1).to_be_bytes())
            .await
            .unwrap();
        let got: Result<SocialRequest> = read_frame(&mut b).await;
        assert!(got.is_err());
    }

    #[tokio::test]
    async fn frame_over_a_smaller_limit_is_refused_before_its_bytes_arrive() {
        let (mut a, mut b) = tokio::io::duplex(64);
        // Only the length is sent; a reader that waited for the bytes would hang.
        a.write_all(&1025u32.to_be_bytes()).await.unwrap();
        let got: Result<SocialRequest> = read_frame_max(&mut b, 1024).await;
        assert!(got.unwrap_err().to_string().contains("exceeds"));
    }

    #[tokio::test]
    async fn an_unknown_op_is_told_apart_from_a_broken_frame() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        let unknown = br#"{"op":"from_the_future"}"#;
        a.write_all(&(unknown.len() as u32).to_be_bytes())
            .await
            .unwrap();
        a.write_all(unknown).await.unwrap();
        let e = read_frame::<_, SocialRequest>(&mut b).await.unwrap_err();
        assert!(is_unknown_message(&e), "{e:#}");

        let broken = b"{\"op\":";
        a.write_all(&(broken.len() as u32).to_be_bytes())
            .await
            .unwrap();
        a.write_all(broken).await.unwrap();
        let e = read_frame::<_, SocialRequest>(&mut b).await.unwrap_err();
        assert!(!is_unknown_message(&e), "{e:#}");

        drop(a);
        let e = read_frame::<_, SocialRequest>(&mut b).await.unwrap_err();
        assert!(!is_unknown_message(&e), "{e:#}");
    }

    #[tokio::test]
    async fn frame_that_ends_early_is_an_error() {
        let (mut a, mut b) = tokio::io::duplex(64);
        a.write_all(&10u32.to_be_bytes()).await.unwrap();
        a.write_all(b"{}").await.unwrap();
        drop(a);
        let got: Result<SocialRequest> = read_frame(&mut b).await;
        assert!(got.unwrap_err().to_string().contains("ended early"));
    }
}
