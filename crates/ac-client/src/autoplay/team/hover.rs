//! A squad out of reach while its escort clears its errand (docs/squad-design.md section 11): at
//! a pickup or hand-in outdoors with creatures about, the escort says the errand he clears; each
//! member near it flies straight up above it, past every creature's awareness, and hovers there,
//! then flies down to it once he says it clear.

use std::time::Instant;

use ac_scene::nav::EdgeKind;
use glam::Vec3;

use super::assign::Assignment;
use super::escort::{EscortJob, JobPlace};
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
/// Metres (3D) from the errand within which he fights what is after him or the squad there.
pub(crate) const CLEAR_RADIUS: f32 = 40.0;
/// Metres (3D) from the errand he clears that he stands within, a dodge's step about it: he fights
/// from the note itself, what he cannot hit from there left alone (the user, 2026-11-29).
pub(crate) const ON_ERRAND: f32 = 5.0;

/// Whether `o` would aggro a member flying down onto the errand `at` from [`HOVER_ABOVE`]: a
/// creature that scans for players (no `passive` tolerance, Monster_Awareness.cs:330-337) within
/// its visual awareness, in 3D (:288), of the way down. The errand is clear once none would.
pub(crate) fn is_aggro_on_descent(o: &ac_world::WorldObject, at: Vec3) -> bool {
    let starts = ac_world::elements::creature_by_id(o.weenie_class_id).is_none_or(|k| !k.passive());
    let sees = ac_world::awareness::sees_within(o.weenie_class_id);
    let way = |p: Vec3| Vec3::new(at.x, at.y, p.z.clamp(at.z, at.z + HOVER_ABOVE));
    is_monster(o) && starts && o.world_pos().is_some_and(|p| p.distance(way(p)) <= sees)
}

/// Whether `o` is a live monster: an attackable creature that is no player and no pet.
fn is_monster(o: &ac_world::WorldObject) -> bool {
    use ac_world::object_desc_flags as flag;
    o.item_type & ac_world::item_type::CREATURE != 0
        && o.object_desc_flags & flag::ATTACKABLE != 0
        && o.object_desc_flags & flag::PLAYER == 0
        && !o.is_player
        && o.pet_owner == 0
        && o.alive_or_unknown()
}

/// Whether errands `a` and `b` are one place: a member's own is the one its escort leads to.
pub(super) fn is_same_errand(a: &JobPlace, b: &JobPlace) -> bool {
    a.cell == b.cell && reached(a.at, b.at, crate::travel::ARRIVE)
}

/// Whether creature `o` is on `guid`: the server has it after that one now (`pursuing`), not one
/// it has since let go home or to rest (on ACE only a monster after its target walks or turns at it).
pub(crate) fn is_on(o: &ac_world::WorldObject, guid: Option<u32>) -> bool {
    guid.is_some() && o.pursuing == guid
}

impl Client {
    /// The errand this escort clears for his squad: a job's pickup or hand-in outdoors while a
    /// monster he can hit back from it hits him or is on a member; idle ones about it, and ones he
    /// left alone (`is_left_alone`), do not count: safe enough, they respawn too fast (the user).
    pub(crate) fn errand_to_clear(&self) -> Option<JobPlace> {
        let e = (self.errand_ahead()).filter(|e| e.is_pickup_outdoors())?;
        let ours: Vec<u32> = (self.world.player_guid.into_iter())
            .chain(self.squad().into_iter().map(|m| m.guid))
            .collect();
        // On him it counts only while it hits him (the user, 2026-12-02: after him from 15 m, never
        // landing a blow, is clear enough); on a member, the moment it is after it.
        let me = self.world.player_guid;
        let fights = |o: &ac_world::WorldObject| match is_on(o, me) {
            true => self.hit_lately_by(&o.name),
            false => ours.iter().any(|g| is_on(o, Some(*g))),
        };
        let hit_back = |o: &ac_world::WorldObject| !self.is_left_alone(o, self.frame_at);
        let foe = (self.world.objects.values()).any(|o| is_monster(o) && fights(o) && hit_back(o));
        foe.then_some(e)
    }

    /// The one member he lets down to the errand he stands on, clear: the first by name within
    /// [`HOVER_NEAR`] whose errand it still is; the rest wait above it meanwhile (the user's rule).
    /// One sent down stays sent till it has done it: run in, then out (the user, 2026-12-01).
    pub(crate) fn member_let_down(&self) -> Option<String> {
        let e = (self.job_errand()).filter(|e| e.is_pickup_outdoors())?;
        let me = self.my_position()?;
        // Landed, but at one hung in the air, where there is no landing (Squad D's, 80 m up).
        let landed = !self.noclip() || self.is_errand_hung(e.at);
        if me.distance(self.errand_spot(e.at)) > ON_ERRAND || !landed {
            return None;
        }
        let near = |m: &Mate| m.world.truncate().distance(e.at.truncate()) <= HOVER_NEAR;
        let same = |x: &JobPlace| is_same_errand(x, &e);
        let due =
            |m: &&Mate| m.health > 0.0 && near(m) && m.squad.errand.as_ref().is_some_and(same);
        let squad = self.squad();
        let running = self.autoplay.running_in.as_deref();
        if let Some(m) = squad
            .iter()
            .find(|m| Some(m.name.as_str()) == running && due(m))
        {
            return Some(m.name.clone());
        }
        if self.errand_to_clear().is_some() {
            return None;
        }
        squad.into_iter().find(due).map(|m| m.name.clone())
    }

    /// Whether this character's journeys are flown high (`is_walk_flown_high`): an escort on a
    /// job's way, or a member of his squad (the user: fly above ground for safety on a route),
    /// on a job or sent to hide in the dungeon he hunts.
    pub(crate) fn is_job_flown_high(&self) -> bool {
        let together = |j: &EscortJob| j.stage.is_together();
        self.escort_job().is_some()
            || self.escorted_job().is_some_and(together)
            || self.squad_hideout().is_some()
    }

    /// Where the squad gathers for his gathering at `at` (cell `cell`): [`HOVER_ABOVE`] over it
    /// outdoors with a creature about that would aggro one there (`is_aggro_on_descent`), flying
    /// allowed (the user's choice, 2026-11-28); else `at`. He stands at `at` itself.
    pub(crate) fn gathering_aloft(&self, cell: u32, at: Vec3) -> Vec3 {
        let flown = self.movement_rules.limits().noclip && cell & 0xFFFF < 0x100;
        let foe = || (self.world.objects.values()).any(|o| is_aggro_on_descent(o, at));
        match flown && foe() {
            true => at + Vec3::Z * HOVER_ABOVE,
            false => at,
        }
    }

    /// The errand he stands on for his squad (`errand_held_to`) when he is off it: more than
    /// [`ON_ERRAND`] from it, or flying; he goes back onto it by the planner's route first.
    pub(crate) fn errand_off(&self) -> Option<JobPlace> {
        let e = (self.job_errand()).filter(|e| e.is_pickup_outdoors())?;
        let me = self.my_position()?;
        (me.distance(self.errand_spot(e.at)) > ON_ERRAND || self.noclip()).then_some(e)
    }

    /// Its assignment's errand from its escort `leader` done: to it and up out of reach above it
    /// (`Hover`), lower to be protected (`Protect`), or down to it once he sends it (`Errand`).
    /// True while it does either; false on any other assignment, its hover put down.
    pub(crate) fn hover_for_escort(&mut self, leader: &Mate, now: Instant) -> bool {
        let Some(me) = self.my_position() else {
            return false;
        };
        let (e, above) = match self.assignment() {
            Some(Assignment::Hover { errand }) => (errand, HOVER_ABOVE),
            Some(Assignment::Protect { errand, above }) => (errand, above),
            Some(Assignment::Errand { errand }) => {
                // Sent down: from above it, down flying, never dropped from the height.
                if self.autoplay.hover.is_none() || reached(me, errand.at, crate::travel::ARRIVE) {
                    self.autoplay.hover = None;
                    return false;
                }
                if !self.flies_freely() {
                    self.autoplay.hover = None;
                    return false;
                }
                self.fly_leg(errand.at, now);
                self.autoplay
                    .say(Doing::Following, "coming down to the errand");
                return true;
            }
            // Held while he comes back from his death, it hovers on where it does (12.4).
            Some(Assignment::Hold) => return false,
            _ => {
                self.autoplay.hover = None;
                return false;
            }
        };
        // A hover is over the errand it was begun for: his next one is gone to by his route
        // (a_member_hovering_over_one_errand_takes_his_route_to_the_next_never_flies_straight).
        if (self.autoplay.hover.as_ref()).is_some_and(|h| !is_same_errand(h, &e)) {
            self.autoplay.hover = None;
        }
        // Far off it, his route there, the party's one journey (`join_escort_route`); his heard
        // only on the board, the planner's route of its own, its walks flown high.
        let far = me.truncate().distance(e.at.truncate()) > HOVER_NEAR;
        if far && self.autoplay.hover.is_none() && leader.live.is_some() {
            return false;
        }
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
        let up = e.at + Vec3::Z * above;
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

    /// To the gathering, then overland after the escort `leader`: his route if played here
    /// (`join_escort_route`); else flown after above every creature's awareness ([`HOVER_ABOVE`]),
    /// landing only at the `mouth` of a hop he took. True while going.
    pub(crate) fn fly_over_to_escort(
        &mut self,
        leader: &Mate,
        mouth: Option<Vec3>,
        now: Instant,
    ) -> bool {
        let Some(me) = self.my_position() else {
            return false;
        };
        // Far from where it is assigned to gather, the planner's route there, flown high on its walks.
        if let Some(Assignment::Gather { cell, at }) = self.assignment() {
            let spot = ac_world::Place { cell, at };
            if self.go_to_spot(spot, now) {
                let line = format!("going to the gathering with {}", leader.name);
                self.autoplay.say(Doing::Following, line);
                return true;
            }
            // There, it waits for him to come: after him it would take his road (a dungeon's portal).
            if reached(me, at, crate::travel::ARRIVE) {
                self.stop_going(Some(self.step_owner()), "at the gathering");
                let line = format!("waiting at the gathering for {}", leader.name);
                self.autoplay.say(Doing::Following, line);
                return true;
            }
        }
        // His summoned portal is its hop from over him (`walk_track`): taken at once by all of
        // them, not hovered through till he is gone (the user, 2026-12-24).
        let summons = |s: &ac_world::trip::Step| {
            matches!(s, ac_world::trip::Step::Recall { spell, .. }
                if ac_world::recalls::summoned(*spell).is_some())
        };
        let his = leader.live.as_ref().and_then(|l| l.hop.as_ref());
        let over = me.truncate().distance(leader.world.truncate()) <= crate::travel::SUMMON_BESIDE;
        if his.is_some_and(summons) && over {
            return false;
        }
        let mine = self.player.as_ref().map_or(0, |p| p.cell);
        let outdoors = |cell: u32| cell != 0 && cell & 0xFFFF < 0x100;
        let hopping = leader.live.as_ref().is_some_and(|l| l.hopping);
        let overland = leader.squad.job.is_some() && outdoors(mine) && outdoors(leader.cell);
        if !overland || hopping {
            return false;
        }
        if leader.live.is_some() {
            return self.join_escort_route(leader, mouth, now);
        }
        // Down only at the mouth of his hop, never beside him (the user, 2026-12-02).
        let (goal, lands) = match mouth {
            Some(m) => (m, true),
            None => (leader.world, false),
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

    /// Onto the route of its escort `leader` played here, the party's one journey: closed on him in
    /// the air while he flies, over him out of reach while he stands, down only at the `mouth`.
    fn join_escort_route(&mut self, leader: &Mate, mouth: Option<Vec3>, now: Instant) -> bool {
        let Some(me) = self.my_position() else {
            return false;
        };
        if !self.flies_freely() {
            return false;
        }
        // Off his trip (recalled by hand, say), the follow's route or a planned journey takes it
        // back, never a straight flight across the land (the user, 2026-12-02).
        let near = mouth
            .unwrap_or(leader.world)
            .truncate()
            .distance(me.truncate());
        if near > HOVER_NEAR {
            return false;
        }
        let course = leader.live.as_ref().and_then(|l| l.course.as_ref());
        let his_leg = course.and_then(|c| c.waypoints.get(c.next));
        let flown = mouth.is_none() && his_leg.is_some_and(|w| w.kind == EdgeKind::Fly);
        let keep = self.autoplay.config.team.follow_distance.max(1.5);
        let by_him = me.distance(leader.world) <= crate::autoplay::follow_break(keep);
        if flown && by_him {
            // Flown with him: the flight is his route's from here (`steering.flying`).
            self.steering.flying = true;
            return false;
        }
        let aloft = leader.live.as_ref().is_some_and(|l| l.aloft);
        let goal = match mouth {
            Some(m) => m,
            None if flown || aloft => leader.world,
            // He stands on the ground: over him, out of reach; down only at a hop's mouth, or sent
            // to its own errand once clear, one at a time (the user, 2026-12-02).
            None => leader.world + Vec3::Z * HOVER_ABOVE,
        };
        let over_him = mouth.is_none() && !flown && !aloft;
        if !over_him && reached(me, goal, crate::travel::ARRIVE) {
            if mouth.is_some() {
                self.set_noclip(false);
            }
            return false;
        }
        // Straight up first: across at his height it would pass what stands about him.
        let to = match over_him && me.z < goal.z - 1.0 {
            true => Vec3::new(me.x, me.y, goal.z),
            false => goal,
        };
        self.fly_leg(to, now);
        let line = match (mouth, over_him) {
            (Some(_), _) => format!("coming down to the hop after {}", leader.name),
            (None, true) => format!("hovering out of reach over {}", leader.name),
            (None, false) => format!("flying to {} on his route", leader.name),
        };
        self.autoplay.say(Doing::Following, line);
        true
    }

    /// To `spot` exactly, at whatever height its stage put it: the planner's route, and only to a
    /// spot in the air, from above or below it, flown straight on (`reached` asks the height too).
    /// False there, or with no way.
    pub(crate) fn go_to_spot(&mut self, spot: ac_world::Place, now: Instant) -> bool {
        let Some(me) = self.my_position() else {
            return false;
        };
        if reached(me, spot.at, crate::travel::ARRIVE) {
            return false;
        }
        // A floor under it is the planner's: straight up from beneath met the floor above it
        // (an_escort_inside_the_tower_under_the_note_gets_back_onto_it).
        let far = me.truncate().distance(spot.at.truncate()) > crate::travel::ARRIVE;
        if far || self.is_floor_at(spot.at) {
            return self.journey_to(spot, crate::travel::ARRIVE);
        }
        if !self.set_noclip(true) {
            return false;
        }
        self.fly_leg(spot.at, now);
        true
    }

    /// Still flying at a spot his route reached (within [`crate::travel::ARRIVE`]): over a floor within
    /// [`ON_ERRAND`] under him the flight ends, flown down onto it; else onto the spot first, 3 m off
    /// past its edge (an_escort_flown_down_onto_the_tamian_notes_tower_stays_on_its_top).
    pub(crate) fn settle_on_spot(&mut self, at: Vec3, now: Instant) {
        let Some(me) = self.my_position() else {
            return;
        };
        if !self.noclip() || !self.is_floor_at(at) {
            return;
        }
        if self.floor_under(me, ON_ERRAND).is_some() {
            self.set_noclip(false);
        } else {
            self.fly_leg(at, now);
        }
    }

    /// Where he stands for the errand at `at`: on the floor under it within [`ON_ERRAND`], a body
    /// left by one dead aloft hanging over its floor; else `at`.
    pub(crate) fn errand_stood_on(&mut self, at: Vec3) -> Vec3 {
        let floor = self.floor_under(at, ON_ERRAND);
        let spot = floor.map_or(at, |z| at.with_z(z));
        self.autoplay.errand_floor = Some((at, spot, floor.is_some()));
        spot
    }

    /// The spot he stands at for the errand at `at`, as `errand_stood_on` last found it; else `at`.
    pub(crate) fn errand_spot(&self, at: Vec3) -> Vec3 {
        (self.autoplay.errand_floor)
            .filter(|(raw, ..)| *raw == at)
            .map_or(at, |(_, spot, _)| spot)
    }

    /// Whether the errand at `at` hangs in the air, no floor found under it to stand on
    /// (`errand_stood_on`): a body left by one dead hovering high. He is at it flying.
    fn is_errand_hung(&self, at: Vec3) -> bool {
        (self.autoplay.errand_floor).is_some_and(|(raw, _, floored)| raw == at && !floored)
    }

    /// Whether a floor lies at `at`, within a floor's height of it: a spot stood on, not flown to.
    fn is_floor_at(&mut self, at: Vec3) -> bool {
        self.floor_under(at, crate::body::movement::SAME_FLOOR)
            .is_some()
    }

    /// The height of the floor at `at`, from a floor's height over it down to `below` metres under it.
    fn floor_under(&mut self, at: Vec3, below: f32) -> Option<f32> {
        let assets = self.assets.clone();
        let pl = self.player.as_mut()?;
        let near = crate::body::movement::SAME_FLOOR;
        // From its own height too: looked at from above, bare terrain only a step down is found;
        // and the terrain itself, met from higher (C's body 4.9 m over it by a portal, live).
        let looked = [at.z, at.z + near].map(|z| pl.ground_height(&assets, at.x, at.y, z));
        (looked.into_iter().chain([pl.terrain_height(at.x, at.y)]))
            .flatten()
            .filter(|z| (at.z - below..=at.z + near).contains(z))
            .reduce(f32::max)
    }

    /// Fly straight at `to`, a leg of at most [`FLY_LEG`] at a time: a goal past the region was
    /// handed to the journey planner, which went by a portal no flyer takes from the sky.
    pub(super) fn fly_leg(&mut self, to: Vec3, now: Instant) {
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
