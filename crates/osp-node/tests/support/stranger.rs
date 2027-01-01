//! An endpoint of nobody's that asks a node about a community directly, as
//! any endpoint on the network can.

use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr, endpoint::presets};
use osp_node::simnet::{self, Link, SimNet};
use osp_proto::{
    SecretKey,
    community::{COMMUNITY_ALPN, CommunityRequest, CommunityResponse},
    framing::{read_frame, write_frame},
};

/// A stranger's question to `peer`'s media endpoint from the endpoint
/// with `key`, on a connection of its own.
pub async fn ask(
    net: &SimNet,
    key: &SecretKey,
    peer: EndpointId,
    req: &CommunityRequest,
) -> CommunityResponse {
    let endpoint = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .add_custom_transport(net.link(Link::default()).transport(key.public()))
        .secret_key(key.clone())
        .bind()
        .await
        .unwrap();
    let addr = EndpointAddr::from_parts(peer, [TransportAddr::Custom(simnet::addr(peer))]);
    let conn = endpoint.connect(addr, COMMUNITY_ALPN).await.unwrap();
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    write_frame(&mut send, req).await.unwrap();
    send.finish().unwrap();
    let answer = read_frame(&mut recv).await.unwrap();
    conn.close(0u32.into(), b"done");
    answer
}
