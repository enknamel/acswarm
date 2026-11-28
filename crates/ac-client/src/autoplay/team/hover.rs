//! A squad out of reach while its escort clears its errand (docs/squad-design.md section 11): at
//! a pickup or hand-in outdoors with creatures about, the escort says the errand he clears; each
//! member near it flies straight up above it, past every creature's awareness, and hovers there,
//! then flies down to it once he says it clear.

use std::time::Instant;

use glam::Vec3;

use super::escort::{EscortJob, JobPlace, JobStage};
use super::view::Mate;
use crate::autoplay::Doing;
use crate::body::server_walk::reached;
use crate::{Client, Goal};

/// Metres above the errand a member hovers: past the widest creature awareness, 75 m
/// (`VisualAwarenessRange_Highest`, Monster_Awareness.cs:382), which ACE measures in 3D (:288).
pub(crate) const HOVER_ABOVE: f32 = 80.0;
/// Metres (flat) from the errand being cleared within which a member takes to the air.
pub(crate) const HOVER_NEAR: f32 = 100.0;
/// Metres (flat) of one leg of a straight flight: well inside the region held round the body.
const FLY_LEG: f32 = 100.0;
/// Metres (3D) from the errand he clears past which he flies back to it before fighting on.
pub(crate) const CLEAR_RADIUS: f32 = 40.0;

/// Whether `o` would aggro a member flying down onto the errand `at` from [`HOVER_ABOVE`]: a
/// creature that scans for players (no `passive` tolerance, Monster_Awareness.cs:330-337) within
/// its visual awareness, in 3D (:288), of the way down. The errand is clear once none would.
pub(crate) fn is_aggro_on_descent(o: &ac_world::WorldObject, at: Vec3) -> bool {
    use ac_world::object_desc_flags as flag;
    let monster = o.item_type & ac_world::item_type::CREATURE != 0
        && o.object_desc_flags & flag::ATTACKABLE != 0
        && o.object_desc_flags & flag::PLAYER == 0
        && !o.is_player
        && o.pet_owner == 0
        && o.alive_or_unknown();
    let starts = ac_world::elements::creature_by_id(o.weenie_class_id).is_none_or(|k| !k.passive());
    let sees = ac_world::awareness::sees_within(o.weenie_class_id);
    let way = |p: Vec3| Vec3::new(at.x, at.y, p.z.clamp(at.z, at.z + HOVER_ABOVE));
    monster && starts && o.world_pos().is_some_and(|p| p.distance(way(p)) <= sees)
}

/// Whether creature `o` is on `guid`: the server walked it at, or turned it to face, that one
/// (on ACE only a monster after its target does either, Monster_Navigation.cs:89).
pub(crate) fn is_on(o: &ac_world::WorldObject, guid: Option<u32>) -> bool {
    guid.is_some() && (o.walked_at == guid || o.turned_to == guid)
}

impl Client {
    /// The errand this escort clears for his squad: a job's pickup or hand-in outdoors that
    /// something idle would aggro a member coming down onto (`is_aggro_on_descent`); one already
    /// on him does not count (the user's choice). `None` once clear.
    pub(crate) fn errand_to_clear(&self) -> Option<JobPlace> {
        let e = (self.errand_ahead()).filter(|e| e.hunt.is_empty() && e.cell & 0xFFFF < 0x100)?;
        let me = self.world.player_guid;
        let idle = |o: &&ac_world::WorldObject| !is_on(o, me);
        let foe = (self.world.objects.values())
            .filter(idle)
            .any(|o| is_aggro_on_descent(o, e.at));
        foe.then_some(e)
    }

    /// The one member he lets down to the errand he stands on, clear: the first by name within
    /// [`HOVER_NEAR`] whose errand it still is; the rest wait above it meanwhile (the user's rule).
    pub(crate) fn member_let_down(&self) -> Option<String> {
        let e = (self.job_errand()).filter(|e| e.hunt.is_empty() && e.cell & 0xFFFF < 0x100)?;
        let me = self.my_position()?;
        if self.errand_to_clear().is_some() || me.distance(e.at) > CLEAR_RADIUS || self.noclip() {
            return None;
        }
        let same = |x: &JobPlace| x.cell == e.cell && reached(x.at, e.at, crate::travel::ARRIVE);
        let near = |m: &Mate| m.world.truncate().distance(e.at.truncate()) <= HOVER_NEAR;
        (self.squad().into_iter())
            .find(|m| m.health > 0.0 && near(m) && m.squad.errand.as_ref().is_some_and(same))
            .map(|m| m.name.clone())
    }

    /// Whether this member may go down to its errand: the one its escort `leader` lets down, or
    /// any while he names none.
    pub(crate) fn is_let_down(&self, leader: &Mate) -> bool {
        let named = leader.squad.let_down.as_deref();
        named.is_none_or(|n| n == self.world.stats.name)
    }

    /// Whether this character's journeys are flown high (`is_walk_flown_high`): an escort on a
    /// job's way, or a member of his squad (the user: fly above ground for safety on a route).
    pub(crate) fn is_job_flown_high(&self) -> bool {
        let together = |j: &EscortJob| j.stage.is_together();
        self.escort_job().is_some() || self.escorted_job().is_some_and(together)
    }

    /// Whether he is off the errand he clears: more than [`CLEAR_RADIUS`] from it, or flying back to
    /// it; he flies there before he fights on (a fall off its roof walked him round the hill).
    pub(crate) fn is_off_errand_cleared(&self) -> bool {
        let (Some(e), Some(me)) = (self.errand_to_clear(), self.my_position()) else {
            return false;
        };
        me.distance(e.at) > CLEAR_RADIUS || self.noclip()
    }

    /// Fly straight to the errand he clears, `e`; on it, the flying ends and the fight row has him.
    /// True while flying there; false on it, or with flying refused (then it is walked).
    pub(crate) fn fly_to_errand(&mut self, e: &JobPlace, now: Instant) -> bool {
        let Some(me) = self.my_position() else {
            return false;
        };
        // Let go over the spot itself: 3 m off can be over a lower ledge (the Tamian tower test).
        if reached(me, e.at, ac_nav::steering::ARRIVE) {
            self.set_noclip(false);
            return false;
        }
        if !self.set_noclip(true) {
            return false;
        }
        // High over the way, out of every creature's awareness, then straight down onto it.
        let up = e.at + Vec3::Z * HOVER_ABOVE;
        let flat = me.truncate().distance(e.at.truncate());
        let to = if flat <= crate::plan::ESCORT_BEHIND {
            e.at
        } else if me.z < up.z - 1.0 {
            Vec3::new(me.x, me.y, up.z)
        } else {
            up
        };
        self.fly_leg(to, now);
        self.autoplay.say(Doing::Traveling, "flying to the errand");
        true
    }

    /// The errand this member waits above, out of reach: the one its escort clears
    /// (`SquadWord::clearing`) once near it, else on Work its own outdoors till he stands at it
    /// clear and lets this one down (`is_let_down`).
    fn errand_to_wait_above(&self, leader: &Mate, me: Vec3) -> Option<JobPlace> {
        if let Some(e) = leader.squad.clearing.clone() {
            let near = me.truncate().distance(e.at.truncate()) <= HOVER_NEAR;
            return (near || self.autoplay.hover.is_some()).then_some(e);
        }
        let working = (leader.squad.job.as_ref()).is_some_and(|j| j.stage == JobStage::Work);
        let e = self
            .errand()
            .filter(|e| e.hunt.is_empty() && e.cell & 0xFFFF < 0x100)?;
        let his = reached(leader.world, e.at, crate::plan::ESCORT_BEHIND);
        (working && !(his && self.is_let_down(leader))).then_some(e)
    }

    /// Go to the errand it waits for (`errand_to_wait_above`) by the planner's route, then hover
    /// above it; once he has it clear, fly down to it. True while it does any of these.
    pub(crate) fn hover_for_escort(&mut self, leader: &Mate, now: Instant) -> bool {
        let Some(me) = self.my_position() else {
            return false;
        };
        let Some(e) = self.errand_to_wait_above(leader, me) else {
            // Cleared: down to the errand flying, never dropped from the height. Cleared only by
            // him there: gone from it, he sees nothing about it (flown to him, `fly_over_to_escort`).
            let Some(e) = self.autoplay.hover.clone() else {
                return false;
            };
            let left = leader.world.truncate().distance(e.at.truncate()) > CLEAR_RADIUS;
            if left || reached(me, e.at, crate::travel::ARRIVE) || !self.flies_freely() {
                self.autoplay.hover = None;
                return false;
            }
            self.fly_leg(e.at, now);
            self.autoplay
                .say(Doing::Following, "coming down to the errand");
            return true;
        };
        // Far off it, the planner's route there, its walks flown high (`is_walk_flown_high`).
        let far = me.truncate().distance(e.at.truncate()) > HOVER_NEAR;
        if far && self.autoplay.hover.is_none() {
            if !self.journey_to(e.place(), crate::travel::ARRIVE) {
                return false;
            }
            let line = format!("going to the errand ahead of {}", leader.name);
            self.autoplay.say(Doing::Following, line);
            return true;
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
        self.fly_leg(to, now);
        let line = format!(
            "hovering out of reach till {} clears the errand",
            leader.name
        );
        self.autoplay.say(Doing::Following, line);
        true
    }

    /// To the gathering by the planner's route and wait there for him; else overland on a job, fly
    /// after the escort `leader` past every creature's awareness ([`HOVER_ABOVE`]), landing beside
    /// him once he stands and fights nothing, or at the `mouth` of a hop he took. True while going.
    pub(crate) fn fly_over_to_escort(
        &mut self,
        leader: &Mate,
        mouth: Option<Vec3>,
        now: Instant,
    ) -> bool {
        let Some(me) = self.my_position() else {
            return false;
        };
        // Far from where the squad gathers, the planner's route there, flown high on its walks.
        if let Some(JobStage::Gather { cell, at }) = leader.squad.job.as_ref().map(|j| &j.stage) {
            let spot = ac_world::Place {
                cell: *cell,
                at: *at,
            };
            if self.go_to_spot(spot, now) {
                let line = format!("going to the gathering with {}", leader.name);
                self.autoplay.say(Doing::Following, line);
                return true;
            }
            // There, it waits for him to come: after him it would take his road (a dungeon's portal).
            if reached(me, *at, crate::travel::ARRIVE) {
                self.stop_going(Some(self.step_owner()), "at the gathering");
                let line = format!("waiting at the gathering for {}", leader.name);
                self.autoplay.say(Doing::Following, line);
                return true;
            }
        }
        let mine = self.player.as_ref().map_or(0, |p| p.cell);
        let outdoors = |cell: u32| cell != 0 && cell & 0xFFFF < 0x100;
        let hopping = leader.live.as_ref().is_some_and(|l| l.hopping);
        let overland = leader.squad.job.is_some() && outdoors(mine) && outdoors(leader.cell);
        if !overland || hopping {
            return false;
        }
        let (goal, lands) = match mouth {
            Some(m) => (m, true),
            None => (leader.world, !leader.on_its_way && leader.target.is_none()),
        };
        let flat = me.truncate().distance(goal.truncate());
        let flying = self.flies_freely();
        if lands && flat <= crate::plan::ESCORT_BEHIND {
            // Beside him or the hop: on its feet, following as ever; still up, down there flying.
            if !flying {
                return false;
            }
            if reached(me, goal, crate::travel::ARRIVE) {
                self.set_noclip(false);
                return false;
            }
            self.fly_leg(goal, now);
            let line = format!("coming down after {}", leader.name);
            self.autoplay.say(Doing::Following, line);
            return true;
        }
        if !self.set_noclip(true) {
            return false;
        }
        if let Some(t) = self.autoplay.lead_track.as_mut() {
            t.gap = None;
        }
        let up = goal + Vec3::Z * HOVER_ABOVE;
        // Straight up first: across at his height it would pass what stands about the way.
        let to = if me.z < up.z - 1.0 && flat > crate::plan::ESCORT_BEHIND {
            Vec3::new(me.x, me.y, up.z)
        } else {
            up
        };
        self.fly_leg(to, now);
        let line = format!("flying out of reach after {}", leader.name);
        self.autoplay.say(Doing::Following, line);
        true
    }

    /// To `spot` exactly, at whatever height its stage put it: the planner's route, then from above
    /// or below it flown straight on (a walk ends level with it, `reached` asks the height too).
    /// False there, or with no way.
    pub(crate) fn go_to_spot(&mut self, spot: ac_world::Place, now: Instant) -> bool {
        let Some(me) = self.my_position() else {
            return false;
        };
        if reached(me, spot.at, crate::travel::ARRIVE) {
            return false;
        }
        if me.truncate().distance(spot.at.truncate()) > crate::travel::ARRIVE {
            return self.journey_to(spot, crate::travel::ARRIVE);
        }
        if !self.set_noclip(true) {
            return false;
        }
        self.fly_leg(spot.at, now);
        true
    }

    /// Fly straight at `to`, a leg of at most [`FLY_LEG`] at a time: a goal past the region was
    /// handed to the journey planner, which went by a portal no flyer takes from the sky.
    fn fly_leg(&mut self, to: Vec3, now: Instant) {
        let Some(me) = self.my_position() else {
            return;
        };
        if self.traveling() {
            self.cancel_travel();
        }
        let d = (to - me).truncate();
        let aim = match d.length() {
            far if far > FLY_LEG => (me.truncate() + d / far * FLY_LEG).extend(to.z),
            _ => to,
        };
        let owner = self.step_owner();
        let _ = self.go(owner, self.hover_goal(aim), now);
    }

    /// A flight's goal at `at` (world), in the cell under it, flown onto as steering arrives: nothing
    /// is in a flight's way, and one ending short lands on what is under it, not on `at`.
    fn hover_goal(&self, at: Vec3) -> Goal {
        Goal::At {
            place: self.place_at(at),
            within: ac_nav::steering::ARRIVE,
        }
    }
}

#[cfg(test)]
mod tests;
