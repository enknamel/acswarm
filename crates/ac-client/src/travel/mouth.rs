//! The portal step at its mouth: waited in, jumped into, stepped out of and come into again, and
//! stepped back from when the server turns the journey away as teleported too recently; one that
//! ignores collisions is used instead.

use std::time::{Duration, Instant};

use ac_world::{item_type, object, Place};
use glam::Vec2;

use super::{PORTAL_COOLDOWN, PORTAL_GIVE_UP, PORTAL_STEP_BACK, TELEPORTED_TOO_RECENTLY};
use crate::Client;

/// How near (m) a portal stands to a step's mouth to be the step's: the table's place is ACE's.
const MOUTH_MATCH: f32 = 3.0;
/// Not taken this long at the mouth, the jumps tried, it is stepped out of and come into again.
const STEP_OUT_AFTER: Duration = Duration::from_secs(8);

impl Client {
    /// A portal turned the journey away as teleported too recently: step back off its mouth, to
    /// where the walk in last stood, and walk in again once the server's wait is over, the
    /// give-up clock started afresh.
    pub(crate) fn portal_too_soon(&mut self, code: u32, now: Instant) {
        if code != TELEPORTED_TOO_RECENTLY || self.travel_portal().is_none() {
            return;
        }
        let Some((me, forward)) = self
            .player
            .as_ref()
            .map(|pl| (pl.world_position(), pl.forward().truncate()))
        else {
            return;
        };
        let trail = &self.travel.state.trail;
        let walked = trail
            .iter()
            .rev()
            .find(|p| p.at.distance(me) >= PORTAL_STEP_BACK);
        let back = match walked
            .or(trail.first())
            .filter(|p| p.at.distance(me) >= 1.0)
        {
            Some(p) => *p,
            None => {
                let spot = me.truncate() - forward.normalize_or(Vec2::Y) * PORTAL_STEP_BACK;
                let assets = self.assets.clone();
                let floor = self
                    .player
                    .as_mut()
                    .and_then(|pl| pl.ground_height(&assets, spot.x, spot.y, me.z));
                self.place_at(floor.map_or(me, |z| spot.extend(z)))
            }
        };
        tracing::info!("travel: teleported too recently; stepping back to try again");
        self.travel.state.too_soon = Some((now + PORTAL_COOLDOWN, back));
        self.travel.state.portal_since = None;
        self.walk_afresh();
    }

    /// Drop the stretch's walk and the steering's memory of it: the step back and the walk in
    /// again are walks of their own, no stall or refusal of one counted against the other.
    pub(super) fn walk_afresh(&mut self) {
        if self.going.as_ref().is_some_and(|g| g.journey) {
            self.going = None;
        }
        self.steering.reset();
    }

    /// Standing at the portal's mouth and still here: jump into it after a while, and after
    /// [`PORTAL_GIVE_UP`] leave it out. False once it is left out.
    pub(super) fn wait_at_mouth(&mut self, now: Instant) -> bool {
        let since = *self.travel.state.portal_since.get_or_insert(now);
        if now.duration_since(since) > PORTAL_GIVE_UP {
            if let Some((name, mouth)) = self.travel_portal() {
                let level = self.world.stats.level.max(1) as u32;
                let why = ac_world::portals::near(mouth, 3.0)
                    .first()
                    .and_then(|p| p.refusal(level))
                    .unwrap_or_else(|| "would not take us".into());
                tracing::warn!("travel: the portal {name:?} {why}; going another way");
                self.travel.refused.push(mouth);
            }
            self.travel.replan_due = true;
            return false;
        }
        // Walked into, it would never fire: used, as the player double-clicks it.
        if let Some(portal) = self.use_only_portal() {
            let due = self.travel.state.last_hop;
            if due.is_none_or(|t| now.duration_since(t) > Duration::from_secs(2))
                && !self.hands_busy(now)
            {
                self.travel.state.last_hop = Some(now);
                tracing::info!("travel: using the portal, which walking into does not take");
                self.session
                    .send_action(ac_net::messages::action::USE, &portal.to_le_bytes());
                self.hop_sent(now, crate::autoplay::cast::HOP_LANDS);
            }
            return true;
        }
        // Still here after the jumps: a portal fires only on a move into it (ACE
        // `PhysicsObj.cs:4357`), not on one stood or bobbing in it; stepped out of once, come in again.
        if now.duration_since(since) > STEP_OUT_AFTER && !self.travel.state.stepped_out {
            if let Some(out) = self.out_of_mouth() {
                tracing::info!(
                    "travel: the portal has not taken us; stepping out to come in again"
                );
                self.travel.state.stepped_out = true;
                self.travel.state.too_soon = Some((now + PORTAL_COOLDOWN, out));
                self.travel.state.portal_since = None;
                self.walk_afresh();
                return true;
            }
        }
        // A few portals sit above the ground and have to be jumped into; try that while we wait.
        let hop_due = self
            .travel
            .state
            .last_hop
            .is_none_or(|t| now.duration_since(t) > Duration::from_secs(2));
        if now.duration_since(since) > Duration::from_secs(3) && hop_due {
            self.travel.state.last_hop = Some(now);
            tracing::info!("travel: jumping into the portal");
            self.jump(1.0);
        }
        true
    }

    /// The portal standing at the step's mouth when it ignores collisions, so only a use takes it.
    fn use_only_portal(&self) -> Option<u32> {
        let (_, mouth) = self.travel_portal()?;
        let ignores = |o: &&ac_world::WorldObject| {
            o.item_type & item_type::PORTAL != 0
                && o.physics_state & object::PHYSICS_STATE_IGNORE_COLLISIONS != 0
        };
        let near = |o: &&ac_world::WorldObject| {
            o.world_pos()
                .is_some_and(|p| p.truncate().distance(mouth) <= MOUTH_MATCH)
        };
        self.world
            .objects
            .values()
            .filter(ignores)
            .find(near)
            .map(|o| o.guid)
    }

    /// [`PORTAL_STEP_BACK`] out of the portal step's mouth, on the side the body stands: at the
    /// mouth's height while the journey is flown, so the way back in is level; else on the floor.
    fn out_of_mouth(&mut self) -> Option<Place> {
        let mouth = self.travel_step()?.walk_end()?.at;
        let pl = self.player.as_ref()?;
        let (me, forward) = (pl.world_position(), pl.forward().truncate());
        let away = (me - mouth)
            .truncate()
            .normalize_or(-forward.normalize_or(Vec2::Y));
        let spot = mouth.truncate() + away * PORTAL_STEP_BACK;
        let z = if self.is_journey_flying() {
            mouth.z
        } else {
            let assets = self.assets.clone();
            let pl = self.player.as_mut()?;
            pl.ground_height(&assets, spot.x, spot.y, mouth.z)
                .unwrap_or(me.z)
        };
        Some(self.place_at(spot.extend(z)))
    }
}
