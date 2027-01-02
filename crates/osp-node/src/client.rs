//! The device protocol `osp/client/0` (ADR 0008): paired phones talking to
//! their home node, and new phones pairing with it.
//!
//! Requests are the same as on the local socket (see `control.rs`), one per
//! QUIC stream. Three carry raw bytes besides their frames: a `Post` with
//! uploads and `ResumeUpload` (both in `uploads.rs`), and `ReadBlob`.

use std::{
    collections::HashMap,
    fmt,
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use iroh::{
    EndpointAddr, EndpointId, TransportAddr,
    endpoint::{Connection, RecvStream, SendStream},
    protocol::{AcceptError, ProtocolHandler},
};
use osp_proto::{
    BlobHash, PairingRelays, PairingTicket,
    community::CommunityId,
    framing::{UPDATE_YOUR_NODE, is_unknown_message, read_frame_max, write_frame},
    rpc::{
        ClientRequest, ClientResponse, DeviceInfo, IconChange, MAX_PAIR_REQUEST_LEN,
        MAX_REQUEST_LEN,
    },
};
use tokio::sync::{Semaphore, watch};
use tracing::{debug, info};

use crate::{
    config::RelayChoice, control::Origin, db::BlobClass, node::Core, store::Download,
    uploads::NewPost,
};

/// How long a pairing ticket works.
const PAIRING_TTL: Duration = Duration::from_secs(600);
/// Longest device name kept, in characters.
const MAX_DEVICE_NAME: usize = 64;
/// Give up on a request frame, or on an upload that stops moving, after this long.
pub(crate) const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// Most requests from unknown devices handled at once. They can only try
/// to pair, which is rare, so more than this is someone probing the node.
const MAX_UNKNOWN_REQUESTS: usize = 8;
/// Give up on an unknown device's request after this long.
const UNKNOWN_TIMEOUT: Duration = Duration::from_secs(10);

/// Longest a review code lasts (`osp pair --for-review`).
const MAX_REVIEW_DAYS: u32 = 90;
/// Most devices one review code pairs.
const MAX_REVIEW_DEVICES: u32 = 10;

/// A pairing secret not used yet. Only its hash is kept.
pub(crate) struct PendingPairing {
    secret_hash: blake3::Hash,
    expires: Instant,
    /// The review code, which pairs several devices and is kept in the
    /// database (`review_pairing`), where its count is.
    review: bool,
}

impl PendingPairing {
    /// Whether it can still be used.
    pub fn is_live(&self, now: Instant) -> bool {
        self.expires > now
    }

    /// Whether this is the pairing with that secret's hash, still usable.
    /// blake3::Hash compares in constant time.
    pub fn matches(&self, hash: &blake3::Hash, now: Instant) -> bool {
        self.is_live(now) && self.secret_hash == *hash
    }
}

/// Accepts incoming `osp/client/0` connections.
#[derive(Clone)]
pub(crate) struct ClientProtocol {
    core: Arc<Core>,
    /// Shared by every connection, for `MAX_UNKNOWN_REQUESTS`.
    unknown_requests: Arc<Semaphore>,
}

impl ClientProtocol {
    pub fn new(core: Arc<Core>) -> Self {
        Self {
            core,
            unknown_requests: Arc::new(Semaphore::new(MAX_UNKNOWN_REQUESTS)),
        }
    }
}

impl fmt::Debug for ClientProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ClientProtocol")
    }
}

impl ProtocolHandler for ClientProtocol {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        // The QUIC handshake proved the device holds the key for this ID.
        let device = conn.remote_id();
        while let Ok((send, recv)) = conn.accept_bi().await {
            let core = self.core.clone();
            // Checked on every request, so a device can pair on this
            // connection and carry on, and an unpaired one is refused at once.
            let paired = match core.db.is_device(&device) {
                Ok(paired) => paired,
                Err(e) => {
                    debug!("checking device {}: {e:#}", device.fmt_short());
                    continue;
                }
            };
            if paired {
                tokio::spawn(async move {
                    if let Err(e) = serve_stream(&core, device, true, send, recv).await {
                        debug!(device = %device.fmt_short(), "client request failed: {e:#}");
                    }
                });
                continue;
            }
            let Ok(permit) = self.unknown_requests.clone().try_acquire_owned() else {
                debug!(device = %device.fmt_short(), "too many requests from unknown devices");
                continue;
            };
            tokio::spawn(async move {
                let served = tokio::time::timeout(
                    UNKNOWN_TIMEOUT,
                    serve_stream(&core, device, false, send, recv),
                )
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("took too long")));
                if let Err(e) = served {
                    debug!(device = %device.fmt_short(), "unknown device's request failed: {e:#}");
                }
                drop(permit);
            });
        }
        Ok(())
    }
}

async fn serve_stream(
    core: &Arc<Core>,
    device: EndpointId,
    paired: bool,
    mut send: SendStream,
    mut recv: RecvStream,
) -> Result<()> {
    // An unknown device may only pair, so its request is read with a small
    // limit and it can't make the node hold a large frame.
    let max = if paired {
        MAX_REQUEST_LEN
    } else {
        MAX_PAIR_REQUEST_LEN
    };
    let read = tokio::time::timeout(IDLE_TIMEOUT, read_frame_max(&mut recv, max))
        .await
        .context("request timed out")?;
    let req: ClientRequest = match read {
        Ok(req) => req,
        // A newer app asked for something this node doesn't have yet: say
        // so, rather than close the stream on it.
        Err(e) if paired && is_unknown_message(&e) => {
            let resp = ClientResponse::Error {
                message: UPDATE_YOUR_NODE.to_string(),
            };
            write_frame(&mut send, &resp).await?;
            send.finish()?;
            return Err(e);
        }
        Err(e) => return Err(e),
    };
    if let ClientRequest::Pair { secret, name } = req {
        let resp = reply(core.pair_device(device, &secret, &name));
        write_frame(&mut send, &resp).await?;
    } else if !paired {
        let resp = ClientResponse::Error {
            message: osp_proto::NOT_PAIRED.to_string(),
        };
        write_frame(&mut send, &resp).await?;
    } else {
        match req {
            ClientRequest::ReadBlob {
                blob,
                offset,
                len,
                community,
            } => {
                core.send_blob(&blob, offset, len, community, &mut send)
                    .await?;
            }
            ClientRequest::Post {
                content,
                attachments,
                uploads,
                upload,
            } if attachments.is_empty() && (!uploads.is_empty() || upload.is_some()) => {
                let post = NewPost {
                    content,
                    communities: Vec::new(),
                };
                let resp = reply(
                    core.receive_post(device, upload, post, &uploads, &mut recv)
                        .await
                        .map(|id| ClientResponse::Posted { id }),
                );
                write_frame(&mut send, &resp).await?;
            }
            ClientRequest::PostIn {
                communities,
                content,
                attachments,
                uploads,
                upload,
            } if attachments.is_empty() && (!uploads.is_empty() || upload.is_some()) => {
                let post = NewPost {
                    content,
                    communities,
                };
                let resp = reply(
                    core.receive_post(device, upload, post, &uploads, &mut recv)
                        .await
                        .map(|id| ClientResponse::Posted { id }),
                );
                write_frame(&mut send, &resp).await?;
            }
            ClientRequest::ResumeUpload {
                upload,
                content,
                uploads,
                again,
            } => {
                let post = NewPost {
                    content,
                    communities: Vec::new(),
                };
                let resp = reply(
                    core.resume_upload(device, upload, post, &uploads, again, &mut send, &mut recv)
                        .await,
                );
                write_frame(&mut send, &resp).await?;
            }
            ClientRequest::ResumePostIn {
                communities,
                upload,
                content,
                uploads,
                again,
            } => {
                let post = NewPost {
                    content,
                    communities,
                };
                let resp = reply(
                    core.resume_upload(device, upload, post, &uploads, again, &mut send, &mut recv)
                        .await,
                );
                write_frame(&mut send, &resp).await?;
            }
            ClientRequest::SetProfile {
                name,
                summary,
                links,
                icon: icon @ IconChange::Upload { .. },
            } => {
                let resp = reply(
                    core.set_profile(&name, summary.as_deref(), &links, icon, Some(&mut recv))
                        .await
                        .map(|profile| ClientResponse::Profile {
                            profile: Box::new(profile),
                        }),
                );
                write_frame(&mut send, &resp).await?;
            }
            ClientRequest::CancelUpload { upload } => {
                let resp = reply(
                    core.cancel_upload(device, &upload)
                        .await
                        .map(|()| ClientResponse::Ok),
                );
                write_frame(&mut send, &resp).await?;
            }
            ClientRequest::UploadStatus { upload } => {
                let resp = reply(
                    core.upload_status(device, &upload)
                        .map(|status| ClientResponse::UploadStatus { status }),
                );
                write_frame(&mut send, &resp).await?;
            }
            req => {
                let resp = core.handle_client(req, Origin::Device).await;
                write_frame(&mut send, &resp).await?;
            }
        }
    }
    send.finish()?;
    Ok(())
}

fn new_secret() -> Result<[u8; 16]> {
    let mut secret = [0u8; 16];
    getrandom::fill(&mut secret)
        .map_err(|e| anyhow::anyhow!("no secure random numbers available: {e}"))?;
    Ok(secret)
}

fn reply(result: Result<ClientResponse>) -> ClientResponse {
    result.unwrap_or_else(|e| ClientResponse::Error {
        message: format!("{e:#}"),
    })
}

/// The review code kept in the database, if one is still usable, as a
/// pending pairing: read when the node starts, and after each use.
pub(crate) fn stored_review_pairing(db: &crate::db::Db) -> Result<Option<PendingPairing>> {
    let now_ms = crate::db::now_ms();
    Ok(db
        .review_pairing(now_ms)?
        .map(|(secret_hash, expires_ms, _)| PendingPairing {
            secret_hash,
            expires: Instant::now() + Duration::from_millis((expires_ms - now_ms).max(0) as u64),
            review: true,
        }))
}

impl Core {
    /// Hands out a one-time pairing ticket.
    pub(crate) async fn new_pairing(&self) -> Result<ClientResponse> {
        let secret = new_secret()?;
        {
            let mut pending = self.lock_pairings();
            let now = Instant::now();
            pending.retain(|p| p.expires > now);
            pending.push(PendingPairing {
                secret_hash: blake3::hash(&secret),
                expires: now + PAIRING_TTL,
                review: false,
            });
        }
        let ticket = self.pairing_ticket(secret).await;
        Ok(ClientResponse::Pairing {
            ticket,
            expires_in_secs: PAIRING_TTL.as_secs(),
        })
    }

    /// Hands out the review code: it lasts `days` and pairs up to `devices`
    /// devices, for an app store's reviewer, replacing any made before.
    pub(crate) async fn new_review_pairing(
        &self,
        days: u32,
        devices: u32,
    ) -> Result<ClientResponse> {
        ensure!(
            (1..=MAX_REVIEW_DAYS).contains(&days),
            "a review code lasts 1 to {MAX_REVIEW_DAYS} days"
        );
        ensure!(
            (1..=MAX_REVIEW_DEVICES).contains(&devices),
            "a review code pairs 1 to {MAX_REVIEW_DEVICES} devices"
        );
        let secret = new_secret()?;
        let lasts = Duration::from_secs(u64::from(days) * 24 * 3600);
        let secret_hash = blake3::hash(&secret);
        self.db.set_review_pairing(
            &secret_hash,
            crate::db::now_ms() + lasts.as_millis() as i64,
            devices,
        )?;
        {
            let mut pending = self.lock_pairings();
            let now = Instant::now();
            pending.retain(|p| p.expires > now && !p.review);
            pending.push(PendingPairing {
                secret_hash,
                expires: now + lasts,
                review: true,
            });
        }
        info!(days, devices, "made a review pairing code");
        let ticket = self.pairing_ticket(secret).await;
        Ok(ClientResponse::Pairing {
            ticket,
            expires_in_secs: lasts.as_secs(),
        })
    }

    /// Ends a review: the review code stops working and the devices it
    /// paired are unpaired.
    pub(crate) fn end_review(&self) -> Result<ClientResponse> {
        self.lock_pairings().retain(|p| !p.review);
        let (code, devices) = self.db.end_review()?;
        for device in &devices {
            self.unpair(device)?;
        }
        Ok(ClientResponse::ReviewEnded {
            code,
            unpaired: devices.len(),
        })
    }

    async fn pairing_ticket(&self, secret: [u8; 16]) -> String {
        let relays = self.config.network.relay != RelayChoice::Disabled;
        // A phone pairs with the direct endpoint, if the node has one.
        let endpoint = match &self.endpoints {
            Some(own) => &own.direct.endpoint,
            None => &self.endpoint,
        };
        let ticket = PairingTicket {
            node: pairing_addr(self.full_addr_of(endpoint).await, relays),
            secret,
            relays: self.phone_relays(),
        };
        ticket.to_string()
    }

    /// The relays and token a phone uses, in its pairing code and after.
    pub(crate) fn phone_relays(&self) -> Option<PairingRelays> {
        phone_relays(&self.config.network)
    }

    fn pair_device(&self, device: EndpointId, secret: &str, name: &str) -> Result<ClientResponse> {
        // Bad hex hashes as empty input, which never matches.
        let secret = data_encoding::HEXLOWER_PERMISSIVE
            .decode(secret.as_bytes())
            .unwrap_or_default();
        let hash = blake3::hash(&secret);
        let review = {
            let mut pending = self.lock_pairings();
            let now = Instant::now();
            pending.retain(|p| p.expires > now);
            // blake3::Hash compares in constant time, so timing reveals nothing.
            let i = pending
                .iter()
                .position(|p| p.secret_hash == hash)
                .context(osp_proto::CODE_TURNED_DOWN)?;
            let review = pending.remove(i).review;
            if review {
                // It stays for the devices it has left.
                self.db.use_review_pairing(&hash)?;
                pending.extend(stored_review_pairing(&self.db)?);
            }
            review
        };
        let name: String = name.trim().chars().take(MAX_DEVICE_NAME).collect();
        self.db.add_device(&device, &name, review)?;
        info!(device = %device.fmt_short(), %name, review, "paired a device");
        Ok(ClientResponse::Paired {
            identity: self.signer.identity(),
            name: self.own_name(),
        })
    }

    pub(crate) fn unpair(&self, device: &EndpointId) -> Result<()> {
        ensure!(self.db.remove_device(device)?, "no paired device {device}");
        self.tracker.close_all(*device, b"unpaired");
        info!(device = %device.fmt_short(), "unpaired a device");
        Ok(())
    }

    pub(crate) fn devices(&self) -> Result<Vec<DeviceInfo>> {
        let live: Vec<EndpointId> = self.tracker.peers().iter().map(|p| p.node).collect();
        Ok(self
            .db
            .devices()?
            .into_iter()
            .map(|(id, name, paired, review)| DeviceInfo {
                id,
                name,
                paired,
                connected: live.contains(&id),
                review,
            })
            .collect())
    }

    /// Answers `ReadBlob`: a `Blob` frame, then the bytes. A blob this node
    /// doesn't have yet is fetched, and its bytes are sent as they arrive.
    /// The frame waits for the first of them, so a fetch that fails from
    /// the start still sends the device its reason.
    async fn send_blob(
        self: &Arc<Self>,
        blob: &BlobHash,
        offset: u64,
        len: Option<u64>,
        community: Option<CommunityId>,
        send: &mut SendStream,
    ) -> Result<()> {
        // The size, and the download if the blob isn't all here.
        let found = async {
            if let Some(size) = self.store.stored_size(blob).await? {
                self.db.touch_blob(blob).ok();
                ensure!(
                    offset <= size,
                    "offset {offset} is past the end of {} ({size} bytes)",
                    blob.fmt_short()
                );
                return Ok((size, None));
            }
            // The device only names the blob; our posts say how big it is:
            // those of the community it's opened in, if it is in one.
            let size = match &community {
                Some(community) => self.db.community_file_size(community, blob)?,
                None => self.db.declared_size(blob)?,
            }
            .with_context(|| format!("no post on this node includes {}", blob.fmt_short()))?;
            ensure!(
                offset <= size,
                "offset {offset} is past the end of {} ({size} bytes)",
                blob.fmt_short()
            );
            let mut download = self.open_blob(blob, size, community);
            let mut arriving = self.store.arriving(blob).await?;
            if offset < size {
                tokio::select! {
                    stored = arriving.stored_from(offset, &mut download) => { stored?; }
                    _ = send.stopped() => bail!("the device stopped waiting"),
                }
            }
            Ok((size, Some((arriving, download))))
        }
        .await;
        let (size, arriving) = match found {
            Ok(found) => found,
            Err(e) => {
                let resp = ClientResponse::Error {
                    message: format!("{e:#}"),
                };
                return write_frame(send, &resp).await;
            }
        };
        let len = len.unwrap_or(u64::MAX).min(size - offset);
        write_frame(send, &ClientResponse::Blob { size }).await?;
        let Some((mut arriving, mut download)) = arriving else {
            return self.store.write_range(blob, offset, len, send).await;
        };
        // What is here, then more as it comes, until the device hangs up.
        let end = offset + len;
        let mut position = offset;
        while position < end {
            let stored = tokio::select! {
                stored = arriving.stored_from(position, &mut download) => stored?,
                _ = send.stopped() => return Ok(()),
            };
            let upto = stored.min(end);
            self.store
                .write_range(blob, position, upto - position, send)
                .await?;
            position = upto;
        }
        Ok(())
    }

    /// Starts fetching a blob a device opened, or joins the fetch under
    /// way, so devices reading it at the same time share one download. The
    /// receiver says when it's over. One opened in a `community` comes by
    /// that community's way, and no other.
    fn open_blob(
        self: &Arc<Self>,
        blob: &BlobHash,
        declared: u64,
        community: Option<CommunityId>,
    ) -> watch::Receiver<Download> {
        let mut opening = self.lock_opening();
        // A download whose task is gone without saying how it ended is
        // started again.
        if let Some(download) = opening.get(blob)
            && download.has_changed().is_ok()
        {
            return download.clone();
        }
        let (tx, rx) = watch::channel(Download::Running);
        opening.insert(*blob, rx.clone());
        let (core, blob) = (self.clone(), *blob);
        tokio::spawn(async move {
            let fetched = match community {
                Some(community) => core.open_community_file(&community, &blob).await,
                None => core.ensure_blob(&blob, BlobClass::Cache, declared).await,
            };
            core.lock_opening().remove(&blob);
            tx.send_replace(match fetched {
                Ok(_) => {
                    core.db.touch_blob(&blob).ok();
                    Download::Done
                }
                Err(e) => {
                    debug!(blob = %blob.fmt_short(), "couldn't fetch media a device opened: {e:#}");
                    Download::Failed(format!("{e:#}"))
                }
            });
        });
        rx
    }

    fn lock_pairings(&self) -> std::sync::MutexGuard<'_, Vec<PendingPairing>> {
        self.pairings.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_opening(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<BlobHash, watch::Receiver<Download>>> {
        self.opening.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The node's own relays and their token, for a phone to use as its own
/// (ADR 0044): only with a token, as without one the phone reaches the
/// node's relays like any other. A fallback other than n0's isn't passed on.
fn phone_relays(net: &crate::config::NetworkConfig) -> Option<PairingRelays> {
    let (RelayChoice::Custom(urls), Some(token)) = (&net.relay, &net.relay_token) else {
        return None;
    };
    Some(PairingRelays {
        urls: urls.clone(),
        token: token.clone(),
        fallback: net.relay_fallback == RelayChoice::Default,
    })
}

/// The addresses that go in a pairing ticket: the relay, plus addresses on
/// private networks, so a phone at home can connect directly even without
/// internet. Public addresses are left out to keep the QR code small; the
/// phone learns them through the relay. Without relays, everything is kept.
fn pairing_addr(addr: EndpointAddr, relays: bool) -> EndpointAddr {
    if !relays {
        return addr;
    }
    let keep = |a: &TransportAddr| match a {
        TransportAddr::Relay(_) => true,
        TransportAddr::Ip(ip) => match ip.ip() {
            IpAddr::V4(v4) => v4.is_private(),
            IpAddr::V6(v6) => v6.is_unique_local(),
        },
        _ => false,
    };
    EndpointAddr::from_parts(addr.id, addr.addrs.into_iter().filter(keep))
}

#[cfg(test)]
mod tests {
    use osp_proto::rpc::{Upload, UploadId};

    use super::*;

    #[test]
    fn pairing_tickets_keep_relay_and_private_addresses() {
        let id = iroh::SecretKey::generate().public();
        let addr = EndpointAddr::new(id)
            .with_relay_url("https://relay.example.org./".parse().unwrap())
            .with_ip_addr("172.16.5.20:4433".parse().unwrap())
            .with_ip_addr("203.0.113.9:4433".parse().unwrap())
            .with_ip_addr("[fd00::20]:4433".parse().unwrap())
            .with_ip_addr("[2001:db8::20]:4433".parse().unwrap());
        let kept = pairing_addr(addr.clone(), true);
        let ips: Vec<String> = kept.ip_addrs().map(|a| a.to_string()).collect();
        assert_eq!(ips, ["172.16.5.20:4433", "[fd00::20]:4433"]);
        assert_eq!(kept.relay_urls().count(), 1);
        assert_eq!(pairing_addr(addr.clone(), false), addr);
    }

    #[test]
    fn largest_requests_fit_their_limits() {
        // Control characters are escaped as \u00XX: six bytes each.
        let content = "\u{1}".repeat(osp_proto::types::MAX_CONTENT_BYTES);
        let uploads: Vec<Upload> = (0..osp_proto::types::MAX_ATTACHMENTS)
            .map(|_| Upload {
                name: "\u{1}".repeat(255),
                size: u64::MAX,
            })
            .collect();
        let upload = UploadId::from_bytes([0xff; 32]);
        let post = ClientRequest::Post {
            content: content.clone(),
            attachments: Vec::new(),
            uploads: uploads.clone(),
            upload: Some(upload),
        };
        // `PostIn` and `ResumeUpload` carry less than this one does.
        let communities = vec![
            osp_proto::CommunityId::from_bytes([0xff; 32]);
            osp_proto::rpc::MAX_POST_COMMUNITIES
        ];
        let resume = ClientRequest::ResumePostIn {
            communities,
            upload,
            content,
            uploads,
            again: true,
        };
        for req in [post, resume] {
            let len = serde_json::to_vec(&req).unwrap().len();
            assert!(len <= MAX_REQUEST_LEN as usize, "{req:?} is {len} bytes");
        }

        let pair = ClientRequest::Pair {
            secret: "f".repeat(32),
            name: "\u{1}".repeat(MAX_DEVICE_NAME * 4),
        };
        let len = serde_json::to_vec(&pair).unwrap().len();
        assert!(len <= MAX_PAIR_REQUEST_LEN as usize, "pair is {len} bytes");
    }
}
