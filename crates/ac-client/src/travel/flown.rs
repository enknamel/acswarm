//! A journey flown as the last resort, when the body may fly and no way is left on foot: planned
//! with only the sea parting land (`Prefs::flies`), flown to its next hop over what the walk graph
//! cannot cross (Ithaenc's ruins, a cliff), then walked, and any later step with no way on foot
//! flown too (the Coral Tunnels' 3.3 m ledge); within the dungeon stood in, clipped through
//! whatever wall or shaft the graph has no way past (the Catacombs of Ithaenc's key room).

use std::time::Instant;

use glam::Vec3;

use ac_world::trip::Step;

use crate::did::Did;
use crate::{Client, Goal, Owner};

/// Metres (3D) under which a job's walk is walked, not flown high (the user's choice, 2026-11-28).
pub(crate) const SHORT_LEG: f32 = 20.0;

impl Client {
    /// [`set_off`](Self::set_off), and with no way on foot to a [flight goal](Self::is_flight_goal),
    /// flown there; refused, kept refused for `owner` and answered so till the body moves.
    pub(super) fn set_off_or_fly(&mut self, owner: Owner, goal: Goal, now: Instant) -> Did {
        let ends = self.my_position().zip(goal.place().map(|p| p.at));
        if let Some(why) = ends.and_then(|e| self.kept_refusal(owner, goal, e, true)) {
            return Did::blocked(why);
        }
        if let Some(held) = self.held_for_buffs(now) {
            return held;
        }
        let mut did = self.set_off(owner, goal, now);
        if matches!(did, Did::Blocked(_)) && self.is_flight_goal(goal) {
            did = self.fly_journey(owner, goal, now);
        }
        if let (Did::Blocked(why), Some((me, there))) = (&did, ends) {
            self.refuse(owner, goal, me, there, &why.what);
        }
        did
    }

    /// Whether `goal` lies in the dungeon the body stands in.
    pub(super) fn is_in_this_dungeon(&mut self, goal: Goal) -> bool {
        let here = self.player.as_ref().map_or(0, |pl| pl.cell >> 16);
        let there = goal
            .place()
            .filter(|p| p.is_indoors())
            .map(|p| p.cell >> 16);
        there == Some(here) && self.underground()
    }

    /// Whether a journey to `goal` with no way on foot is flown: to a place in the dungeon stood in,
    /// or past the region round the body, which only the terrain's route reaches (Corcima's ward);
    /// on the surface within it, no way stands (a creature out at sea).
    pub(crate) fn is_flight_goal(&mut self, goal: Goal) -> bool {
        let far = goal.place().is_some_and(|p| !self.is_in_region(p));
        far || self.is_in_this_dungeon(goal)
    }

    /// Whether the journey's walk under way is flown high out of every creature's reach: the body
    /// may fly (every one of its party always may), on a job or a walk back to its area, and it
    /// stands outdoors, as the walk's end does (a portal's mouth, an NPC, the goal). The trip stays
    /// the planner's (the user's rule).
    pub(crate) fn is_walk_flown_high(&self) -> bool {
        let outdoors = |cell: u32| cell != 0 && cell & 0xFFFF < 0x100;
        let mine = self.player.as_ref().map_or(0, |p| p.cell);
        let end = (self.travel_step()).and_then(Step::walk_end);
        // One shorter than `SHORT_LEG` from where the step began is walked (the user's choice).
        let from = self.travel.state.from;
        let long = end.is_some_and(|e| from.is_none_or(|f| f.distance(e.at) >= SHORT_LEG));
        // The walk back to the hunting area too (the user, 2026-12-17): 2.8 km of Tusker Island
        // on foot met every pack on it.
        let to_area = self.journey_row() == Some("keep to the area");
        self.movement_rules.limits().noclip
            && (self.is_job_flown_high() || to_area)
            && outdoors(mine)
            && end.is_some_and(|e| outdoors(e.cell))
            && long
    }

    /// Whether the journey under way flies its stretch: flown with no way on foot, or high.
    pub(crate) fn is_journey_flying(&self) -> bool {
        self.is_journey_flown() || self.is_walk_flown_high()
    }

    /// The height (world z) a walk from `from` to `to` is flown high at: [`HOVER_ABOVE`] over the
    /// highest ground under the straight line, sampled at the world grid's spacing.
    ///
    /// [`HOVER_ABOVE`]: crate::autoplay::HOVER_ABOVE
    pub(crate) fn cruise_height(&mut self, from: Vec3, to: Vec3) -> f32 {
        let above = crate::autoplay::HOVER_ABOVE;
        let ends = from.z.max(to.z);
        let Some((grid, _)) = self.travel_terrain() else {
            return ends + above;
        };
        let (a, b) = (from.truncate(), to.truncate());
        let n = (a.distance(b) / ac_scene::worldgrid::SPACING)
            .ceil()
            .max(1.0) as usize;
        let ground = (0..=n)
            .map(|i| grid.height_at(a.lerp(b, i as f32 / n as f32)))
            .fold(f32::MIN, f32::max);
        ground.max(to.z) + above
    }

    /// Whether the step under way is a portal whose mouth stands in the dungeon the body stands in.
    fn is_dungeon_portal_step(&mut self) -> bool {
        let Some(Step::Portal { mouth, .. }) = self.travel_step().cloned() else {
            return false;
        };
        let here = self.player.as_ref().map_or(0, |pl| pl.cell >> 16);
        mouth.is_indoors() && mouth.cell >> 16 == here && self.underground()
    }

    /// As after a journey to `goal` flown to its hop and carried through it, still its goal.
    #[cfg(test)]
    pub(crate) fn flown_to_a_hop(&mut self, goal: Goal) {
        self.travel.fly_to = goal.place().map(|p| p.at.truncate());
        self.travel.goal = Some(goal);
        self.travel.hopped = true;
    }

    /// Whether the journey takes a portal, recall or gem: places the trip planner joined.
    pub(crate) fn is_hopping(&self) -> bool {
        let trip = self.travel.trip.as_ref();
        trip.is_some_and(|t| t.steps.iter().any(|s| !matches!(s, Step::Walk(_))))
    }

    /// Whether the journey under way flies its stretches to its destination: till its first hop,
    /// the flight set off afresh (`hopped` cleared).
    pub(crate) fn is_journey_flown(&self) -> bool {
        let to = self.travel_goal_xy();
        let before_hop = !self.travel.hopped
            && self
                .travel
                .fly_to
                .is_some_and(|f| to.is_some_and(|g| g.distance(f) <= 1.0));
        self.movement_rules.limits().noclip && (before_hop || self.travel.state.flown)
    }

    /// The step under way has no way on foot (`why`): flown when the journey was flown already,
    /// its last resort, though a hop is behind it (the Coral Tunnels' ledge past the portal in),
    /// or when it is to a portal in the dungeon stood in (0x018F's shaft); `false` leaves it to be
    /// refused.
    pub(super) fn fly_step(&mut self, why: &str) -> bool {
        let to = self.travel_goal_xy();
        let flown = self
            .travel
            .fly_to
            .is_some_and(|f| to.is_some_and(|g| g.distance(f) <= 1.0));
        let flies = flown || self.is_dungeon_portal_step();
        if !self.movement_rules.limits().noclip || !flies || self.travel.state.flown {
            return false;
        }
        tracing::info!("travel: step {}: {why}; flown", self.travel.step);
        self.travel.state.flown = true;
        self.forget_foot_refusals();
        true
    }

    /// A stretch of the step's overland corridor with no way on foot (`why`): the step flown
    /// straight to its end, not the corridor planned round the gap (3.5 km round a mountain to
    /// the Halls of Metos portal: a_corridor_stretch_with_no_way_on_foot_is_flown). `false` when
    /// the body may not fly or the step is flown already.
    pub(super) fn fly_stretch(&mut self, why: &str) -> bool {
        if !self.movement_rules.limits().noclip || self.travel.state.flown {
            return false;
        }
        tracing::info!(
            "travel: step {}: {why}; the stretch is flown",
            self.travel.step
        );
        self.travel.state.flown = true;
        self.forget_foot_refusals();
        true
    }

    /// The walk refused on foot is flown now: its refusal no longer stands, as `fly_journey`'s
    /// (Kivik Lir's Odd Looking Vine; Hizk Ri's Guardian past the Pillar, refused 19 ms on).
    fn forget_foot_refusals(&mut self) {
        if let Some(owner) = self.travel.owner {
            self.forget_refusals(owner);
            if !matches!(owner, Owner::Step(_)) {
                self.forget_refusals(Owner::Journey);
            }
        }
    }

    /// A walk step, or the walk to an NPC that opens the way, with no way on foot (`why`), not to
    /// an end no floor holds: the journey flown from here, as nothing is out of a flight's reach
    /// and every other route ends in the same walk (Ayan Baqur's Empty Mug; Kivik Lir's Odd
    /// Looking Vine: an_npc_way_with_no_walk_to_it_is_flown). `false` when it may not be flown.
    pub(super) fn fly_walk(&mut self, why: &str) -> bool {
        match self.travel_step().cloned() {
            Some(Step::Walk(to)) if !self.is_refused_off_floor(to.at) => {}
            Some(Step::Npc { .. }) => {}
            _ => return false,
        }
        let (Some(owner), Some(goal)) = (self.travel.owner, self.travel.goal) else {
            return false;
        };
        tracing::info!(
            "travel: step {}: {why}; the journey is flown",
            self.travel.step
        );
        let now = self.frame_at;
        !matches!(self.fly_journey(owner, goal, now), Did::Blocked(_))
    }

    /// The journey to `goal` set off flown, `owner`'s refusals forgotten; blocked when
    /// the party may not fly or the trip planner still has no way. One flown already that stalled
    /// is planned again from here by the planner, on foot first, never kept refused (Blargerton
    /// stood at the Master Mage's for good on one stalled takeoff:
    /// a_stalled_flight_is_planned_again_from_here_never_refused).
    pub(crate) fn fly_journey(&mut self, owner: Owner, goal: Goal, now: Instant) -> Did {
        let Some(to) = goal.place().map(|p| p.at.truncate()) else {
            return Did::blocked("no place to fly to");
        };
        if !self.movement_rules.limits().noclip {
            return Did::blocked("no way left, and no flying it");
        }
        if self.is_journey_flown() {
            tracing::info!("travel: the flight stalled; planned again from here");
            self.cancel_travel();
            self.travel.state.flown = false;
            self.travel.fly_to = None;
            self.forget_refusals(owner);
            let did = self.set_off(owner, goal, now);
            if !matches!(did, Did::Blocked(_)) {
                return did;
            }
        }
        tracing::info!("travel: no way left on foot; the journey is flown");
        // One under way stands till its flight is planned (`plan_again`): cancelled first, its
        // row read no journey as no way (an_npc_step_flown_keeps_its_journey_while_planned).
        let under_way =
            self.traveling() && !self.travel.state.flown && self.travel.goal == Some(goal);
        if !under_way {
            self.cancel_travel();
        }
        self.travel.fly_to = Some(to);
        self.travel.hopped = false;
        // The walks refused on foot are flown now: theirs and the journey's refusals no longer
        // stand; another owner's still do. A journey of no row walks as `Owner::Journey`.
        self.forget_refusals(owner);
        if !matches!(owner, Owner::Step(_)) {
            self.forget_refusals(Owner::Journey);
        }
        if under_way {
            self.travel.refused.clear();
            self.travel.refused_walks.clear();
            self.travel.refused_npcs.clear();
            self.travel.replan_due = true;
            return Did::Acting;
        }
        self.set_off(owner, goal, now)
    }
}
