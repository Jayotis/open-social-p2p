//! The owner's membership vouchers (ADR 0048 §5.2, part 5.2c): once a day,
//! at the node's hour, its node signs those due (`db::community_vouching`),
//! with the owner's identity, as Doc 35's decision 22 says. No person
//! approves each one; an owner can turn vouching off for a community.

use anyhow::{Result, ensure};
use osp_proto::{
    community::{CommunityBody, CommunityId},
    rpc::SubscriptionState,
    standing::{MembershipVoucher, POLICY},
};
use tracing::{debug, info};

use crate::node::Core;

impl Core {
    /// The owner turns vouching in `community` on or off: on unless they've
    /// turned it off. Off, their node signs no more there, and the vouchers
    /// it signed stand until they run out.
    pub(crate) fn set_community_vouching(&self, community: &CommunityId, on: bool) -> Result<()> {
        ensure!(
            self.db.set_vouching(community, on)?,
            "not subscribed to that community"
        );
        info!(
            community = %community.fmt_short(),
            "vouching turned {}",
            if on { "on" } else { "off" }
        );
        Ok(())
    }

    /// Signs the vouchers due, if the node's hour has come today and it
    /// hasn't vouched yet. Returns how many it signed.
    pub(crate) fn vouch_if_due(&self, now: i64) -> Result<usize> {
        if !self.db.take_vouching_turn(now)? {
            return Ok(0);
        }
        self.vouch(now)
    }

    /// Signs the vouchers due at `now` in each active subscription with
    /// vouching on and caught up. Each goes through the checking path like
    /// any record and is walked with the rest. Returns how many it signed.
    pub(crate) fn vouch(&self, now: i64) -> Result<usize> {
        let owner = self.signer.identity();
        let mut signed = 0;
        for sub in self.db.subscriptions()? {
            let c = sub.community;
            // Not while it's still learning the owner's own chain (5.3c).
            if sub.state != SubscriptionState::Active
                || !sub.vouching
                || self.db.catching_up(&c)?
                || !self.db.membership_settled(&c)?
            {
                continue;
            }
            let Some(vouching) = self.db.vouchers_due(&c, &owner, now)? else {
                continue;
            };
            for due in vouching.due {
                let body = CommunityBody::MembershipVoucher(MembershipVoucher {
                    subject: due.subject,
                    renews: due.renews,
                    issuer_basis: vouching.basis.clone(),
                    policy: POLICY,
                });
                match self.sign_community(&c, body) {
                    Ok(id) => {
                        signed += 1;
                        // The signed record itself, so the harness reads
                        // issuer, subject, date and basis from it, not
                        // from this node's account of it.
                        if self.db.standing_log().on()
                            && let Ok(Some(obj)) = self.db.community_record(&id)
                        {
                            self.db.standing_log().evidence(&obj);
                        }
                        self.db.standing_log().push(|| {
                            crate::standing_events::StandingEvent::VoucherSigned {
                                community: c,
                                id,
                                subject: due.subject,
                                renews: due.renews,
                                issuer_basis: vouching.basis.clone(),
                                at_ms: now,
                            }
                        });
                    }
                    Err(e) => debug!(
                        community = %c.fmt_short(),
                        subject = %due.subject.fmt_short(),
                        "a voucher wasn't stored: {e:#}"
                    ),
                }
            }
        }
        if signed > 0 {
            info!(signed, "signed membership vouchers");
        }
        Ok(signed)
    }
}
