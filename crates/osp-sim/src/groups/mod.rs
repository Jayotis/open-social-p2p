//! The measured run of emerging groups (ADR 0046 §3.4), as
//! `docs/testing/p12-discovery.md` sets it out: real observer nodes read
//! made-up directories on the simulated network while the test clock moves
//! by days, and the groups each one finds are checked against the plan's
//! marks. `osp-groups` runs it.

pub mod cases;
pub mod cost;
pub mod follow;
pub mod made;
pub mod observe;
