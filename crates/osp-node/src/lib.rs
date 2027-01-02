//! Open Social P2P home node.
//!
//! A home node is a person's agent on the network (ADR 0001): it holds their
//! identity, publishes their posts, follows other people, gathers and
//! prefetches content for their phone, and optionally hosts copies of posts
//! they reshare. [`Node`] is the entry point.

mod activity;
mod admission;
pub mod backup;
mod busy;
mod carrier;
mod client;
mod cluster;
pub mod community;
mod community_announce;
mod community_answers;
mod community_asking;
mod community_authors;
mod community_budget;
pub mod community_checks;
mod community_copies;
mod community_diag;
mod community_distribution;
mod community_file_wait;
mod community_fill;
mod community_lacked;
mod community_leads;
mod community_lists;
mod community_opened;
mod community_placements;
mod community_posting;
pub mod community_reading;
mod community_replies;
mod community_room_again;
mod community_sponsorship;
mod community_talk;
mod community_told;
mod community_traffic;
pub mod community_visit;
mod community_vouching;
mod community_work;
mod community_writer;
pub mod config;
mod connected;
mod control;
mod db;
mod directory;
mod endpoints;
mod events;
mod groups;
mod health;
mod hide_list;
mod home;
mod hops;
mod host_circuit;
mod hosting;
mod introductions;
mod keys;
mod likes;
mod machine;
pub mod media;
mod meet;
mod network;
mod node;
mod opened;
mod peers;
mod picks;
mod places;
mod profiles;
mod relays;
mod replies;
mod replying;
#[cfg(feature = "sim")]
pub mod simnet;
mod sky;
mod social;
mod standing_events;
mod store;
mod strangers;
mod sync;
mod threads;
mod tor;
mod trust;
mod universe;
mod uploads;
mod viewing;
mod vouches;
mod work_offers;
mod world;

/// This build's version: the release's tag when the release job sets
/// `OSP_RELEASE` (such as v0.1.0-alpha.3), or else the crate's version.
pub const VERSION: &str = match option_env!("OSP_RELEASE") {
    Some(tag) => tag,
    None => env!("CARGO_PKG_VERSION"),
};

#[cfg(feature = "sim")]
pub use admission::Meeting;
pub use config::{
    CarrierConfig, Config, DirectRule, IntroductionsConfig, KnownDirectory, RelayChoice,
    SeedCarrier,
};
pub use db::BlobClass;
#[cfg(feature = "sim")]
pub use db::discussion_gone::{Gone as DiscussionGone, Why as GoneWhy};
/// Each cut a trim of the kept evidence makes, for the measured run.
#[cfg(feature = "sim")]
pub use db::evidence::audit as evidence_audit;
pub use db::membership_outbox::{Delivery, Leaving};
#[cfg(feature = "sim")]
pub use db::statements::StatementCost;
#[cfg(feature = "sim")]
pub use db::stored_records::StoredRecords;
pub use endpoints::PeerEndpoints;
/// Measures of the emerging groups pass, for the measured run (ADR 0046 §3.4).
#[cfg(feature = "sim")]
pub use groups::probe as groups_probe;
pub use home::Home;
pub use meet::{Acquaintance, IntroductionCounts, MeetingTimes, Stage};
#[cfg(feature = "sim")]
pub use node::ServeOnlyTo;
#[cfg(feature = "sim")]
pub use node::{FalseClaims, SimSettings, WorkerAnswer, WorkerQuestion};
pub use node::{Node, Restored};
pub use trust::plain;
pub use vouches::Gathered;
