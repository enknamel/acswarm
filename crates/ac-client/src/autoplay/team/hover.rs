//! A squad out of reach while its escort clears its errand (docs/squad-design.md section 11): at
//! a pickup or hand-in outdoors with creatures about, the escort says the errand he clears; each
//! member near it flies straight up above it, past every creature's awareness, and hovers there,
//! then flies down to it once he says it clear.

use std::time::Instant;

use glam::Vec3;

use super::escort::JobPlace;
use super::view::Mate;
use crate::autoplay::Doing;
use crate::body::server_walk::reached;
use crate::{Client, Goal};

/// Metres above the errand a member hovers: past the widest creature awareness, 75 m
/// (`VisualAwarenessRange_Highest`, Monster_Awareness.cs:382), which ACE measures in 3D (:288).
pub(crate) const HOVER_ABOVE: f32 = 80.0;
/// Metres (flat) from the errand being cleared within which a member takes to the air.
pub(crate) const HOVER_NEAR: f32 = 100.0;
/// Metres (3D) from the errand a creature the escort would fight keeps it uncleared: twice ACE's
/// default awareness (18 m, Monster_Awareness.cs:377), and some.
pub(crate) const CLEAR_RADIUS: f32 = 40.0;

impl Client {
    /// The errand this escort clears for his squad: a job's pickup or hand-in outdoors with a
    /// creature he would fight within [`CLEAR_RADIUS`] of it; `None` once there is none.
    pub(crate) fn errand_to_clear(&self) -> Option<JobPlace> {
        let e = (self.job_errand()).filter(|e| e.hunt.is_empty() && e.cell & 0xFFFF < 0x100)?;
        let cfg = &self.autoplay.config.fight;
        let foe = self.world.objects.values().any(|o| {
            o.world_pos()
                .is_some_and(|at| at.distance(e.at) <= CLEAR_RADIUS)
                && self.would_fight(o, cfg, false, self.frame_at)
        });
        foe.then_some(e)
    }

    /// Near the errand its escort clears (`SquadWord::clearing`), fly straight up above it and
    /// hover; once clear, fly down to it. True while it does either.
    pub(crate) fn hover_for_escort(&mut self, leader: &Mate, now: Instant) -> bool {
        let Some(me) = self.my_position() else {
            return false;
        };
        let owner = self.step_owner();
        let Some(e) = leader.squad.clearing.clone() else {
            // Cleared: down to the errand flying, never dropped from the height.
            let Some(e) = self.autoplay.hover.clone() else {
                return false;
            };
            if reached(me, e.at, crate::travel::ARRIVE) || !self.flies_freely() {
                self.autoplay.hover = None;
                return false;
            }
            let _ = self.go(owner, self.hover_goal(e.at), now);
            self.autoplay
                .say(Doing::Following, "coming down to the errand");
            return true;
        };
        let near = me.truncate().distance(e.at.truncate()) <= HOVER_NEAR;
        if !near && self.autoplay.hover.is_none() {
            return false;
        }
        if !self.set_noclip(true) {
            return false;
        }
        self.autoplay.hover = Some(e.clone());
        let up = e.at + Vec3::Z * HOVER_ABOVE;
        // Straight up first: across at the errand's height it would pass what stands about it.
        let to = if me.z < up.z - 1.0 {
            Vec3::new(me.x, me.y, up.z)
        } else {
            up
        };
        let _ = self.go(owner, self.hover_goal(to), now);
        let line = format!("hovering out of reach while {} clears the way", leader.name);
        self.autoplay.say(Doing::Following, line);
        true
    }

    /// A flight's goal at `at` (world), in the cell under it.
    fn hover_goal(&self, at: Vec3) -> Goal {
        Goal::At {
            place: self.place_at(at),
            within: crate::travel::ARRIVE,
        }
    }
}

#[cfg(test)]
mod tests;
