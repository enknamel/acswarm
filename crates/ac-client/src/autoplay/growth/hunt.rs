use std::time::{Duration, Instant};

use glam::Vec2;

use super::quest_bonus::{ground_bonus, quest_pay};
use super::road::{on_the_way, OnTheWay, RETRY_AFTER, WALK_ON_EVERY};
use super::{about, Growth};
use crate::autoplay::{Doing, CORPSE_LIFE};
use crate::did::Did;
use crate::trip_planner::{TripAsk, Working};
use crate::Client;
use ac_world::object_desc_flags;
use ac_world::trip::Trip;
use ac_world::Place;

/// Standing this close to a ground's middle counts as being there.
pub(super) const GROUND_REACH: f32 = 30.0;

/// A pursued creature's room is walked into, to within this (metres): from 30 m short, behind the
/// Catacombs of Ithaenc's door frames, the Putrid Moarsman was never seen.
pub(super) const ROOM_REACH: f32 = 4.0;
/// Within this (metres, 3D) of a pursued creature's spawn room, it counts as gone round.
pub(super) const ROOM_HELD: f32 = 2.0 * ROOM_REACH;

/// A ground the character has just left is not gone back to for this
/// long; one it could not reach, the same.
pub(super) const SKIP_GROUND_FOR: Duration = Duration::from_secs(20 * 60);

/// At a ground with nothing in sight, the character walks this far to
/// look, this many times, before it moves on: the spawns of a block
/// are spread over it and the fight rules only look a short way.
const ROAM: f32 = 70.0;

const ROAMS: u32 = 3;

/// A visit to a portal flag's NPC that did not earn it is not made again for this long.
pub(super) const UNLOCK_RETRY: Duration = Duration::from_secs(30 * 60);

/// The best-paying grounds a journey is planned to, best first, before giving up: planning is a
/// search over every portal.
const CANDIDATES: usize = 6;

/// The longest a character inside a hunting area stands on a quiet spot
/// before walking to another part of it, seconds.
///
/// Short, because moving on inside an area costs only the walk: the
/// area is still the ground, the way is already known, and the fights
/// are wherever the character is not. Nine characters given a
/// 197 x 192 m field worked a 40 x 32 m corner of it for ten minutes,
/// keeping one spawn point busy, because the wait was the minute a
/// character picking a whole new ground is given.
const PATROL_AFTER: f32 = 10.0;

/// How long a spot with nothing on it is given before the character looks elsewhere, seconds.
/// Looking about an area or a ground costs only the walk ([`PATROL_AFTER`]); the setting is for leaving.
fn quiet_before_move(cfg: &Growth, looking_about: bool) -> f32 {
    if looking_about {
        cfg.idle_before_move.min(PATROL_AFTER)
    } else {
        cfg.idle_before_move
    }
}

impl Client {
    /// Walk to the roam's or patrol's point (`growth::State.looking_to`) by the slot: true while
    /// on the way; let go once there or refused. Past the region the journey is about the ground.
    fn look_about(&mut self) -> bool {
        let Some((goal, status)) = self.autoplay.growth.looking_to.clone() else {
            return false;
        };
        match self.go_to_point(self.step_owner(), goal, crate::travel::ARRIVE) {
            Did::Done => {}
            Did::Blocked(why) => {
                tracing::info!("growth: no way to look about at {goal:?}: {}", why.what);
            }
            _ => {
                if self.traveling() {
                    self.mark_ground_walk();
                }
                self.autoplay.say(Doing::Traveling, status);
                return true;
            }
        }
        self.autoplay.growth.looking_to = None;
        false
    }

    // ---- hunting grounds ------------------------------------------

    /// The hunting ground this character is on or heading for.
    pub fn hunting_ground(&self) -> Option<(u32, Vec2, String)> {
        let st = &self.autoplay.growth;
        st.bound.clone().or_else(|| {
            let lb = st.hunting_at?;
            let g = ac_world::hunting::all()
                .iter()
                .find(|g| g.landblock == lb)?;
            Some((lb, g.at, g.name.clone()))
        })
    }

    /// The ground the party is on, for a character that does not choose
    /// its own.
    ///
    /// A party that walks out of town each picking the nearest ground
    /// to whichever shop it finished at ends up in four different
    /// places. The leader's ground is the party's, so everyone comes
    /// back to the same one.
    fn party_ground(&self) -> Option<(u32, Vec2, String)> {
        let team = &self.autoplay.config.team;
        if !team.enabled || team.lead {
            return None;
        }
        self.autoplay
            .team
            .leader_mate()
            .and_then(|m| m.ground.clone())
    }

    /// Keep the two clocks that are read off the ground rather than off
    /// what the character is doing: how long this spot has been quiet,
    /// and when each body lying on it first came into sight.
    ///
    /// The quiet clock starts when there is nothing here the character
    /// would fight and stops the moment something is (see
    /// [`Client::a_fight_in_sight`]). It reads the world rather than
    /// the status line: read off the status line it measured how busy
    /// the character was instead of how quiet the ground was, so
    /// re-asking a corpse that would not open counted as having
    /// something to do and put the clock back to nothing, and nine
    /// characters queueing at one body restarted it every couple of
    /// seconds and it never reached its minute once in ten.
    ///
    /// Both clocks are wound here, before anything can claim the tick,
    /// for the same reason: the steps that read them are not reached on
    /// every tick, and a clock only wound where it is read stands still
    /// exactly when it is most needed. The hunting step is the last goal
    /// in the table, so a character with a body to open never reaches
    /// it. Worse, the bodies used to be noted inside the looting: a
    /// character the claim tie-break told to stand off scores that body
    /// nothing, so its loot goal is never run, so it never notes the
    /// body, so the body stays for ever "newly fallen" and the tie-break
    /// governs for the whole five minutes it lies there. One mate that
    /// could not loot -- a full pack, no profile, looting turned off --
    /// then locked every body within twenty metres of it away from the
    /// other eight for good.
    pub(crate) fn autoplay_watch_the_ground(&mut self, now: Instant) {
        let quiet = !self.a_fight_in_sight(now);
        let fresh: Vec<u32> = self
            .world
            .objects
            .values()
            .filter(|o| o.object_desc_flags & object_desc_flags::CORPSE != 0)
            .map(|o| o.guid)
            .filter(|g| self.autoplay.corpse_seen.since(g).is_none())
            .collect();
        let st = &mut self.autoplay;
        for g in fresh {
            st.corpse_seen.mark(g, now);
        }
        // Forgotten once emptied, so the list stays the size of what is
        // on the ground.
        let looted = &st.looted;
        st.corpse_seen.expire(now, CORPSE_LIFE * 2);
        st.corpse_seen.retain(|g| !looted.contains(g));
        let st = &mut st.growth;
        if quiet {
            st.quiet_since.get_or_insert(now);
        } else {
            st.quiet_since = None;
        }
    }

    /// Go somewhere with monsters when there have been none for a
    /// while. True while it is on the way.
    pub(super) fn grow_hunt(&mut self, now: Instant, cfg: &Growth) -> bool {
        let Some((me, cell)) = self.player.as_ref().map(|p| (p.world_position(), p.cell)) else {
            return false;
        };
        let me = Vec2::new(me.x, me.y);
        let here = cell >> 16;
        // A pursued hunt elsewhere, known only once this ground's journey set off (a quest taken
        // up that tick), takes the journey over now rather than at its next portal.
        if let Some((lb, ..)) = self.autoplay.growth.bound {
            if self.is_pursued_hunt() && self.pursued_place(lb).is_none() {
                self.autoplay.growth.drop_ground_walk();
            }
        }
        // The pursued creature's body before any walk on (test: a_sought_kill_s_body_is_stood_by).
        if let Some(claimed) = self.stand_by_sought_body(now) {
            return claimed;
        }
        // A hunt's creature met on the road to its next ground: grow_pursuit is not asked while
        // the walk runs (a_rare_spawn_seen_on_the_way_between_grounds_is_gone_to).
        if self.autoplay.growth.bound.is_some() {
            if let Some(claimed) = self.chase_sought_on_road(now) {
                return claimed;
            }
        }
        // On the way: keep going, and notice arriving.
        if let Some((lb, at, name)) = self.autoplay.growth.bound.clone() {
            // A pursued quest's ground may be a dungeon no `hunting::Ground` names.
            let place = self
                .pursued_place(lb)
                .unwrap_or_else(|| ground_place(lb, at));
            let ground = crate::Goal::At {
                place,
                within: self.ground_reach(lb),
            };
            if self.is_errand_journey(ground) {
                // Through portals the metres are to a dungeon's cells, which lie nowhere near it.
                let how_far = match self.travel_progress() {
                    Some((step, steps)) if steps > 1 => format!("step {} of {steps}", step + 1),
                    _ => about(at.distance(me)),
                };
                self.autoplay.say(
                    Doing::Traveling,
                    format!("going to hunt {name} ({how_far})"),
                );
                return true;
            }
            // A corpse or a fight on the road ends the walk without it
            // having got anywhere. That is a walk to take up again once the
            // character is free, as the run takes up its walk to the
            // counter, and not one that could not get there: read that way,
            // every body looted on the road put the ground on the skip list
            // and sent the character off to another. A journey refused is
            // not broken off: the ground is skipped at once.
            //
            // Busy is a target still alive. `attack_target` can go on naming
            // a creature for a moment after it dies (see
            // `steps::worth_fighting`), and a body is no reason to wait.
            let away = at.distance(me);
            // Another row's journey elsewhere is no walk to the ground: this one is walked on.
            // A recall still going up carries the body off whatever became of the journey.
            let hopping = self.autoplay.is_hopping(now);
            // A plan still out is no ground out of reach: asked again each tick, so its answer,
            // in between ticks, is taken at once (a_ground_whose_plan_comes_in_between_ticks_is_walked_to).
            let planning = self.is_planning_journey(ground);
            let broken_off = self.journey_broken_off() || self.traveling() || hopping || planning;
            // A pursued creature's room in a dungeon is reached at the room, not the way in; a
            // journey there that ended in its dungeon is there, wherever explore has walked since.
            let spawn_room = self.pursued_place(lb).filter(|p| p.is_indoors());
            let there = match ac_world::hunting::at(lb).filter(|g| g.is_dungeon()) {
                _ if spawn_room.is_some() => {
                    here == lb && self.underground() && (away <= GROUND_REACH || !broken_off)
                }
                Some(_) => here == lb && self.underground(),
                None => here == lb || away <= GROUND_REACH,
            };
            let busy = [self.attack_target, self.autoplay.casting_at()]
                .into_iter()
                .flatten()
                .any(|g| {
                    self.world
                        .objects
                        .get(&g)
                        .is_some_and(|o| o.alive_or_unknown())
                });
            let lately = self
                .autoplay
                .growth
                .bound_walked_on
                .is_some_and(|t| now.duration_since(t) < WALK_ON_EVERY);
            match on_the_way(there, broken_off, busy || hopping, lately && !planning) {
                OnTheWay::Wait => return true,
                OnTheWay::WalkOn => {
                    if self.grow_travel(place, self.ground_reach(lb)) {
                        self.autoplay.growth.bound_walked_on = Some(now);
                        self.autoplay.note(
                            format!("on the way to the {name} ground again ({away:.0} m)"),
                            now,
                        );
                        return true;
                    }
                }
                OnTheWay::There | OnTheWay::Short => {}
            }
            let st = &mut self.autoplay.growth;
            st.bound = None;
            if there {
                st.hunting_at = Some(lb);
                st.quiet_since = None;
                st.roams = 0;
                self.autoplay
                    .note(format!("at the hunting ground: {name}"), now);
            } else {
                st.skip.mark(lb, now);
                self.autoplay
                    .note(format!("could not reach the {name} ground; another"), now);
            }
            return false;
        }
        // Its own visit (a Warden for a portal flag) is its errand: ticked here, its journey walks.
        if self.is_own_visit() {
            self.tick_visit(now);
            if let Some(to) = self.visiting().map(str::to_string) {
                self.autoplay
                    .say(Doing::Traveling, format!("to the {to} for a portal"));
                return true;
            }
        }
        // A pursued quest's flag or hunt comes before any ground, a named one too.
        if let Some(acted) = self.grow_pursuit(now) {
            return acted;
        }
        let level = self.world.stats.level;
        if level <= 0 {
            return false;
        }
        // How long this spot has had nothing on it is kept by the
        // housekeeping, off the world (see
        // `Client::autoplay_watch_the_ground`). It used to be read off
        // the status line here, and so could never reach its hour: a
        // corpse asked about again counted as having something to do and
        // put the clock back to nothing, so nine characters queueing at
        // one body restarted it every couple of seconds and never once
        // walked the two hundred metres they had been given.
        let Some(since) = self.autoplay.growth.quiet_since else {
            return false;
        };
        // A patrol of an area since swapped for another is let go: keep to the area would pull
        // the walk back each tick (test: a_patrol_of_an_area_swapped_out_is_let_go).
        if let Some((goal, _)) = self.autoplay.growth.looking_to {
            let corners = self.hunting_area().and_then(crate::hunt::corners);
            if corners.is_some_and(|c| !crate::hunt::inside(goal, &c)) {
                self.autoplay.growth.looking_to = None;
            }
        }
        // A roam or patrol under way is asked for each tick until it arrives or is refused.
        if self.autoplay.growth.looking_to.is_some() {
            if self.followed_leader().is_none() && self.look_about() {
                return true;
            }
            self.autoplay.growth.looking_to = None;
        }
        // A walk of its own already under way is the looking about: it is not cut short to start
        // another. Another row's is that row's.
        if self.traveling() {
            if self.is_own_journey() {
                self.autoplay.say(
                    Doing::Traveling,
                    "nothing in sight; looking about the ground",
                );
                return true;
            }
            return false;
        }
        let area = self.hunting_area().cloned();
        // The ground stood on by the arrival's own test: its walk ends within the 2D
        // GROUND_REACH, which may lie over a landblock's edge.
        let hunting = (self.autoplay.growth.hunting_at)
            .and_then(|h| ac_world::hunting::at(h).map(|g| (h, g.place())));
        let here = hunting
            .and_then(|g| self.ground_stood_on(&[g], here))
            .unwrap_or(here);
        let tactic = ac_world::hunting::tactic_for(cfg.tactic, ac_world::hunting::at(here));
        use ac_world::hunting::Tactic;
        // Patrol and Camp keep walking the ground; only Sweep gives up on it.
        let roams_allowed = if matches!(tactic, Tactic::Patrol | Tactic::Camp) {
            u32::MAX
        } else {
            ROAMS
        };
        let on_ground = self.autoplay.growth.hunting_at == Some(here);
        let roams_left = on_ground && self.autoplay.growth.roams < roams_allowed;
        // A camp is held for the quiet minute while standing where the creatures come: outdoors.
        // A ground's spot is the average of its spawn points and can fall inside a building, where
        // nothing comes; held there, a character stood 134 s doing nothing (scenario idle1).
        let indoors = cell & 0xFFFF >= 0x100;
        let camping = tactic == Tactic::Camp && on_ground && !indoors;
        // Off any ground (in town after a run, say) nothing spawns to wait for: one is chosen at once
        // (a_character_off_any_ground_goes_to_one_at_once), where four waited 40-47 s in shops.
        let wait = if on_ground || area.is_some() {
            quiet_before_move(cfg, area.is_some() || (roams_left && !camping))
        } else {
            0.0
        };
        if now.saturating_duration_since(since).as_secs_f32() < wait {
            if camping && self.autoplay.doing == Doing::Idle {
                self.autoplay
                    .say(Doing::Idle, "holding the spot; they come to us");
            }
            return false;
        }
        if self.autoplay.growth.next_hunt.is_some_and(|t| now < t) {
            return false;
        }
        // In a party only the leader goes looking. The others keep to it
        // (see `Client::autoplay_follow`), and nine characters each
        // picking their own corner scatter the party across the ground
        // instead of moving it.
        let goes_looking = self.followed_leader().is_none();
        // A leader moves the party, not itself: it waits for a follower
        // still fighting or left behind before it goes anywhere (see
        // `Client::waits_for_stragglers`).
        if goes_looking && self.waits_for_stragglers(now) {
            return false;
        }
        // A hunting area is where the hunting is: no other ground is gone
        // to. An outline is walked about, corner by corner, well inside
        // it; a dungeon is the explorer's to walk.
        if let Some(area) = area {
            if !goes_looking {
                return false;
            }
            let Some(corners) = crate::hunt::corners(&area) else {
                return false;
            };
            if corners.len() < crate::hunt::LEAST_CORNERS {
                return false;
            }
            let n = self.autoplay.growth.roams;
            self.autoplay.growth.roams = n.wrapping_add(1);
            self.autoplay.growth.quiet_since = Some(now);
            let goal = crate::hunt::patrol_point(&corners, n);
            let status = format!("nothing in sight; looking about {}", area.name);
            self.autoplay.growth.looking_to = Some((goal, status));
            return self.look_about();
        }
        // With nothing in sight a ground is looked about: a camp once its quiet minute says nothing
        // is coming after all (a_camp_nothing_comes_to_is_looked_about), a patrol always, a thin
        // ground a few times before it is left.
        // Underground the explorer walks the rooms (`autoplay_explore`); a roam aims at the surface.
        if goes_looking && roams_left && !(indoors && self.underground()) {
            let n = self.autoplay.growth.roams % ROAMS;
            let angle = (n as f32 + 0.5) * std::f32::consts::TAU / ROAMS as f32;
            let origin = ac_world::landblock_origin(cell);
            let goal = (me + Vec2::new(angle.cos(), angle.sin()) * ROAM).clamp(
                Vec2::new(origin.x + 10.0, origin.y + 10.0),
                Vec2::new(origin.x + 182.0, origin.y + 182.0),
            );
            self.autoplay.growth.roams += 1;
            self.autoplay.growth.quiet_since = Some(now);
            // From inside a building a journey, whose first stretch walks out of the door.
            let set_off = if indoors {
                self.grow_travel(Place::on_map(goal), crate::travel::ARRIVE) && {
                    self.mark_ground_walk();
                    true
                }
            } else {
                let status = "nothing in sight; looking about the ground".to_string();
                self.autoplay.growth.looking_to = Some((goal, status));
                self.look_about()
            };
            if set_off {
                self.autoplay.say(
                    Doing::Traveling,
                    "nothing in sight; looking about the ground",
                );
                return true;
            }
        }
        // On a pursued quest's ground: it is hunted until the quest has what it asks.
        if self.pursued_place(here).is_some() {
            return false;
        }
        let st = &mut self.autoplay.growth;
        st.skip.expire(now, SKIP_GROUND_FOR);
        let mut skip: Vec<u32> = st.skip.iter().map(|(g, _)| *g).collect();
        skip.push(cell >> 16);
        if let Some(h) = st.hunting_at {
            skip.push(h);
        }
        // A ground the player named is where the party hunts. Not the
        // nearest one that suits its level: a place is hunted for its
        // loot, its money, its trophies, and none of that is the level
        // table's business. A mate that does not follow takes its
        // leader's ground the same way, and a follower goes with the
        // leader, so naming one on the leader moves everybody.
        let pinned = (cfg.hunt_at != 0)
            .then(|| ac_world::hunting::at(cfg.hunt_at))
            .flatten()
            .map(|g| (g.landblock, g.at, g.name.clone()));
        let named = pinned.is_some();
        if let Some((lb, at, name)) = pinned.or_else(|| self.party_ground()) {
            if self.autoplay.growth.hunting_at != Some(lb) {
                if self.grow_travel(ground_place(lb, at), GROUND_REACH) {
                    let st = &mut self.autoplay.growth;
                    st.bound = Some((lb, at, name.clone()));
                    st.quiet_since = None;
                    self.autoplay
                        .say(Doing::Traveling, format!("on the way to {name}"));
                    return true;
                }
                if named {
                    // Asked for somewhere it cannot plan a way to. Say
                    // so and try again later; picking somewhere else
                    // would be answering a question nobody asked.
                    self.autoplay.note(
                        format!("cannot find a way to {name} from here; will try again"),
                        now,
                    );
                    self.autoplay.growth.quiet_since = Some(now);
                    self.autoplay.growth.next_hunt = Some(now + RETRY_AFTER);
                    return false;
                }
            } else if named {
                // Standing on the named ground: this is where we hunt,
                // and nothing below gets to move us on.
                self.autoplay.growth.hunting_at = Some(lb);
            }
        }
        if named {
            // The player named this ground. Whatever the tactic makes
            // of a quiet spell, it does not get to go somewhere else.
            return false;
        }
        // Everything below picks a ground of its own, which is the
        // leader's to do. A follower has just skipped the roam for the
        // same reason, and falling through to here from that made the
        // scattering the roam's guard was added to stop: the follower
        // left for a landblock of its own the first time its ground went
        // quiet, instead of staying with the party.
        if !goes_looking {
            return false;
        }
        // A Warden visit under way is the ground's own first step: let it walk.
        if self.visiting().is_some() {
            return true;
        }
        // The player's hunting area stands while a pursued quest sets it aside: the quest's grounds are
        // its own journeys' to reach, and the level table picks no other
        // (a_hunting_area_is_never_left_for_a_better_ground_while_a_quest_is_pursued).
        if self.autoplay.config.fight.area.is_some() {
            return false;
        }
        let Ok(best) = self.best_ground(level as u32, &skip, now) else {
            // Stood still meanwhile: the journeys are planned off the frame (`trip_planner`).
            let why = "working out a way to a hunting ground";
            self.autoplay.say(Doing::Traveling, why);
            return true;
        };
        let Some((g, earn)) = best else {
            let tier = self.proven_tier() + 1;
            self.autoplay.note(
                format!("no hunting ground it can kill in, up to loot tier {tier}"),
                now,
            );
            // Searched again on the clock every failed search keeps, not every idle tick.
            self.autoplay.growth.quiet_since = Some(now);
            self.autoplay.growth.next_hunt = Some(now + RETRY_AFTER);
            return false;
        };
        let (lb, at, name) = (g.landblock, g.at, g.name.clone());
        let (glo, ghi, place) = (g.min_level, g.max_level, g.place());
        // The only way there runs through a portal behind a flag a Warden gives: earn it first.
        if let Some(u) = earn {
            self.autoplay.growth.unlock_tried.mark(u.flag.clone(), now);
            if self.visit_unlock(u) {
                self.autoplay.say(
                    Doing::Traveling,
                    format!("to the {} for the portal on the way to {name}", u.npc),
                );
                return true;
            }
            self.autoplay.growth.skip.mark(lb, now);
            self.autoplay.growth.next_hunt = Some(now + RETRY_AFTER);
            self.autoplay
                .note(format!("no way to the {} for {name}'s portal", u.npc), now);
            return false;
        }
        if self.grow_travel(place, GROUND_REACH) {
            let st = &mut self.autoplay.growth;
            st.bound = Some((lb, at, name.clone()));
            st.quiet_since = None;
            if let Some(h) = st.hunting_at.take() {
                st.skip.mark(h, now);
            }
            self.autoplay.say(
                Doing::Traveling,
                format!(
                    "nothing about; going to hunt {name} (levels {glo}-{ghi}, {})",
                    about(at.distance(me))
                ),
            );
            true
        } else {
            let st = &mut self.autoplay.growth;
            st.skip.mark(lb, now);
            st.quiet_since = None;
            st.next_hunt = Some(now + RETRY_AFTER);
            self.autoplay
                .note(format!("no way to the {name} ground from here"), now);
            false
        }
    }
}

impl Client {
    /// The best-paying ground a journey reaches, quests' XP added: a journey is short and a stay
    /// long, so the time there buys nothing (a_better_ground_further_off_is_chosen). No level
    /// decides it: survived is up to a loot tier past the highest killed (`proven_tier`), and a
    /// caster's pay is XP per cast by its own fastest kill there (a_mage_hunts_where_it_kills_fastest).
    fn best_ground(
        &mut self,
        level: u32,
        skip: &[u32],
        now: Instant,
    ) -> Result<Option<GroundWay>, Working> {
        let to_next = self
            .assets
            .xp_table()
            .ok()
            .and_then(|t| t.xp_to_next_level(level))
            .unwrap_or(0);
        let pay = quest_pay(&self.quest_board, &self.quest_wants_left(), level, to_next);
        let survived = self.proven_tier() + 1;
        let fight = crate::autoplay::Fight {
            pick_weapon: false,
            ..self.autoplay.config.fight.clone()
        };
        let caster = !self.hits_with_weapons();
        let ready: Vec<u32> = if caster {
            self.ready_spells(&fight)
                .into_iter()
                .map(|(id, _)| id)
                .collect()
        } else {
            Vec::new()
        };
        let wands = self.wands_to_hand(&fight);
        let worth = |g: &ac_world::hunting::Ground| {
            if g.tier().is_none_or(|t| t > survived) {
                return 0.0;
            }
            let xp = g.kill_xp() as f32 + ground_bonus(&pay, g);
            if !caster {
                return g.worth_with(ground_bonus(&pay, g));
            }
            ac_world::elements::creature(&g.name)
                .and_then(|c| self.casts_on_kind(c, &ready, &wands))
                .filter(|casts| casts.is_finite() && *casts > 0.0)
                .map_or(0.0, |casts| xp / casts * g.busy())
        };
        // Worked out once a ground, before the search asks the journey planner of the best few.
        let worths: std::collections::HashMap<u32, f32> = ac_world::hunting::all()
            .iter()
            .map(|g| (g.landblock, worth(g)))
            .collect();
        let worth =
            |g: &ac_world::hunting::Ground| worths.get(&g.landblock).copied().unwrap_or(0.0);
        let ranked = ac_world::hunting::ranked_with(level, skip, worth);
        self.autoplay.growth.unlock_tried.expire(now, UNLOCK_RETRY);
        // In rank order: a better ground still planned is waited for, not passed for a worse one.
        for g in ranked.into_iter().take(CANDIDATES) {
            let way = self.journey_way(g.place())?;
            let bonus = ground_bonus(&pay, g);
            tracing::debug!(
                "ground: {} {:#06x} worth {:.0} (quests {bonus:.0} XP a kill), journey {:?} s",
                g.name,
                g.landblock,
                worth(g),
                way.map(|w| w.0)
            );
            if let Some((_, earn)) = way {
                return Ok(Some((g, earn)));
            }
        }
        Ok(None)
    }

    /// How a journey from here to `goal` would go, planned as `set_off` plans it but not set off
    /// on: its seconds, and the unlock to earn first when the only way runs through a portal
    /// behind a flag that a Warden gives at this level (`ac_world::unlocks`).
    fn journey_way(&mut self, goal: Place) -> Result<Option<JourneyWay>, Working> {
        let held = self.travel.quests_done.clone();
        if let Some(t) = self.journey_plan(goal, &held)? {
            return Ok(Some((t.seconds, None)));
        }
        let level = self.world.stats.level.max(0) as u32;
        let tried = &self.autoplay.growth.unlock_tried;
        let earn: Vec<&'static ac_world::unlocks::Unlock> =
            ac_world::unlocks::earnable(level, &held)
                .into_iter()
                .filter(|u| tried.since(&u.flag).is_none())
                .collect();
        if earn.is_empty() {
            return Ok(None);
        }
        let with: Vec<String> = held
            .into_iter()
            .chain(earn.iter().map(|u| u.flag.clone()))
            .collect();
        let Some(t) = self.journey_plan(goal, &with)? else {
            return Ok(None);
        };
        // The first portal on the way whose flag is not held; a second one is earned on the next pick.
        let u = t.steps.iter().find_map(|s| match s {
            ac_world::trip::Step::Portal { mouth, .. } => {
                ac_world::portals::near(mouth.at.truncate(), 3.0)
                    .into_iter()
                    .find_map(|p| {
                        earn.iter()
                            .find(|u| u.flag.eq_ignore_ascii_case(&p.quest))
                            .copied()
                    })
            }
            _ => None,
        });
        Ok(u.map(|u| (t.seconds, Some(u))))
    }

    /// A journey from here to `goal` with the quest flags `quests`, planned but not set off on.
    pub(super) fn journey_plan(
        &mut self,
        goal: Place,
        quests: &[String],
    ) -> Result<Option<Trip>, Working> {
        self.journey_plan_with(goal, quests, None)
    }

    /// [`Self::journey_plan`], a portal asking a flag not held taken at `flag_seconds` more.
    pub(super) fn journey_plan_with(
        &mut self,
        goal: Place,
        quests: &[String],
        flag_seconds: Option<f32>,
    ) -> Result<Option<Trip>, Working> {
        self.tell_building_cells();
        let underground = self.underground();
        let goal = self.planning_place(goal);
        self.plan_from_here(goal, quests, flag_seconds, underground)
    }

    /// [`Self::journey_plan_with`] to the planning place `goal`, the buildings told and whether
    /// the body is `underground` read: what a reading of the client plans (`pursuit::fastest`).
    pub(crate) fn plan_from_here(
        &self,
        goal: Place,
        quests: &[String],
        flag_seconds: Option<f32>,
        underground: bool,
    ) -> Result<Option<Trip>, Working> {
        let Some(pl) = self.player.as_ref() else {
            return Ok(None);
        };
        let (me, cell) = (pl.world_position(), pl.cell);
        let prefs = ac_world::trip::Prefs {
            flag_seconds,
            ..self.travel_prefs().in_dungeon(underground)
        };
        let cell = crate::travel::planning_cell(cell, me, underground);
        let level = self.world.stats.level.max(1) as u32;
        let gems = self.carried_gems();
        let recalls = if prefs.use_recalls {
            self.castable_recalls()
        } else {
            Vec::new()
        };
        let far = ac_world::trip::Prefs::far();
        let from = ac_world::Place { at: me, cell };
        let mut ways = self.standing_ways();
        // As if open, a portal only an event puts out: what to start first (`event_way`).
        if flag_seconds.is_some() {
            let shut = ac_world::portals::event_portals()
                .iter()
                .filter(|e| !ways.portals.iter().any(|p| p.to_cell == e.way.to_cell));
            ways.portals
                .extend(shut.map(|e| e.way.clone()).collect::<Vec<_>>());
        }
        let far = ac_world::trip::Prefs {
            walk_reach: far.walk_reach,
            portal_reach: far.portal_reach,
            ..prefs
        };
        // No way on foot: a body that may fly flies it (`travel::flown`), over any cliff.
        let mut tried = vec![prefs, far];
        if self.movement_rules.limits().noclip {
            tried.push(far.flown());
        }
        let ask = TripAsk {
            recalls: &recalls,
            gems: &gems,
            ways: &ways,
            ..TripAsk::bare(from, goal, level, quests, &tried)
        };
        self.trip_planner.ask(&ask)
    }
}

/// A journey's seconds and the unlock to earn first ([`Client::journey_way`]).
type JourneyWay = (f32, Option<&'static ac_world::unlocks::Unlock>);
/// A ground and the unlock to earn on the way ([`Client::best_ground`]).
type GroundWay = (
    &'static ac_world::hunting::Ground,
    Option<&'static ac_world::unlocks::Unlock>,
);

/// Where a journey to the ground of `lb` (its spawns' middle at `at`) ends (`Ground::place`).
pub(super) fn ground_place(lb: u32, at: Vec2) -> Place {
    ac_world::hunting::at(lb).map_or(Place::on_map(at), |g| g.place())
}

#[cfg(test)]
mod tests;
