//! Quests kept ([`crate::autoplay::Quests::keep_pursuing`]), a debug mode: a pursuit is never passed over for
//! long; stuck, it is waited on where the body stands (`autoplay_grow`); its creature is fought on
//! however long nothing lands (`is_kept_quarry`).

use std::time::Duration;

use super::{PursuitStep, PURSUIT_RETRY};
use crate::Client;

/// Kept pursuits ([`crate::autoplay::Quests::keep_pursuing`]) try what was passed over again this soon (guess).
pub const KEEP_RETRY: Duration = Duration::from_secs(30);

impl Client {
    /// How long what a pursuit passed over stays out: [`KEEP_RETRY`] with quests kept.
    pub(crate) fn pursuit_retry(&self) -> Duration {
        if self.autoplay.config.quests.keep_pursuing {
            KEEP_RETRY
        } else {
            PURSUIT_RETRY
        }
    }

    /// Whether `guid` is a creature a kept pursuit hunts: no fight gives it up for taking no damage.
    pub(crate) fn is_kept_quarry(&self, guid: u32) -> bool {
        self.autoplay.config.quests.keep_pursuing
            && self
                .world
                .objects
                .get(&guid)
                .is_some_and(|o| self.is_sought(o.weenie_class_id))
    }

    /// With quests kept and no pursuit able to go on: the stuck one's title and why, waited on.
    pub(crate) fn kept_waiting(&self) -> Option<String> {
        if !self.autoplay.config.quests.keep_pursuing || self.is_pursuing() {
            return None;
        }
        let held = &self.autoplay.growth.pursuit_held;
        self.pursuit
            .iter()
            .find_map(|l| match (&l.step, held.get(&l.id)) {
                (_, Some((why, _))) | (PursuitStep::Stuck { why }, None) => {
                    Some(format!("{}: {why}", l.title))
                }
                _ => None,
            })
    }
}
