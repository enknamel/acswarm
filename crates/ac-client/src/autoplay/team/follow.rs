use std::time::{Duration, Instant};

use std::collections::VecDeque;

use ac_nav::routing::Waypoint;
use ac_scene::nav::EdgeKind;
use ac_world::trip::{Gem, Recall, Step};
use ac_world::Place;

use super::view::{Live, Mate};
use crate::autoplay::{Doing, Release, Role};
use crate::body::server_walk::reached;
use crate::did::Did;
use crate::{Client, Owner};

/// A leader further off than twice the following distance (and at least
/// this) is followed before anything else, a fight included; nearer,
/// the fight comes first. Following is the follower's job.
const FOLLOW_BREAK: f32 = 10.0;

/// A leader this far from the journey's goal has moved on (metres): the journey is planned again.
const FOLLOW_TRIP_MOVED: f32 = 30.0;

/// Metres apart two landings may be and count as one: two attunements at a lifestone each stand
/// within its use radius (12 m, `recalls::NEXT_TO`) of it.
const SAME_LANDING: f32 = 24.0;

/// Whether hops landing at `a` and `b` land alike: one landblock, [`SAME_LANDING`] apart at most.
fn lands_alike(a: Place, b: Place) -> bool {
    a.cell >> 16 == b.cell >> 16 && a.at.distance(b.at) <= SAME_LANDING
}

/// How far from its leader a follower keeping `keep` metres may stray
/// before following comes before everything else.
pub fn follow_break(keep: f32) -> f32 {
    (2.0 * keep).max(FOLLOW_BREAK)
}

/// A leader's route as his follower walks it (docs/movement-plan.md, a follower walks its leader's
/// route): his courses joined where he left each, cut at the hops (portals, recalls, gems) he took.
#[derive(Debug)]
pub(crate) struct LeadTrack {
    /// Whose route it is.
    guid: u32,
    /// Its stretches, the first the one walked; each but the last ends at a hop he took.
    stretches: VecDeque<Stretch>,
    /// His course last seen: when planned, where its waypoints begin in the last stretch, and
    /// the one he walked at.
    his: Option<(Instant, usize, usize)>,
    /// Where he stood last tick, the hop he was on, and his last teleport.
    last_at: Place,
    hop: Option<Step>,
    teleported_at: Option<Instant>,
    /// Bumped when the stretches change: the walk along the first is taken up afresh.
    version: u64,
    /// The version the walk in the slot was taken up at, and where in the first stretch it began.
    walked: Option<(u64, usize)>,
    /// Where in the first stretch the follower walks at.
    mine: usize,
    /// The follower's own last teleport when it took up the first stretch: a new one is its portal.
    my_teleport: Option<Instant>,
    /// The first stretch's hop set off for, its journey under way.
    pub(crate) hopping: bool,
    /// Its own recall or gem set off with his, beside him: it lands before he does, and his
    /// stretch to there is dropped once he lands too.
    ahead: bool,
    /// How far behind him along his route the follower is this tick ([`LeadTrack::behind`]);
    /// `None` while it is not on his route.
    pub(crate) gap: Option<f32>,
}

/// One stretch of a leader's route, and the hop he took at its end.
#[derive(Debug)]
struct Stretch {
    points: Vec<Waypoint>,
    hop: Option<Step>,
}

/// A route point at `at`, walked into by `kind`.
fn point(at: Place, kind: EdgeKind) -> Waypoint {
    Waypoint {
        place: at,
        kind,
        floor: None,
    }
}

impl LeadTrack {
    /// A track of `leader`'s, begun with what he does this tick.
    fn of(leader: &Mate, live: &Live) -> Self {
        let here = Place {
            at: leader.world,
            cell: leader.cell,
        };
        LeadTrack {
            guid: leader.guid,
            stretches: VecDeque::from([Stretch {
                points: Vec::new(),
                hop: None,
            }]),
            his: None,
            last_at: here,
            hop: None,
            teleported_at: live.teleported_at,
            version: 1,
            walked: None,
            mine: 0,
            my_teleport: None,
            hopping: false,
            ahead: false,
            gap: None,
        }
    }

    /// Take in what `leader` does this tick: a portal gone through, a course planned afresh or
    /// put down, the waypoint he walks at.
    fn see(&mut self, leader: &Mate, live: &Live) {
        let here = Place {
            at: leader.world,
            cell: leader.cell,
        };
        if live.teleported_at != self.teleported_at && self.hop.is_none() {
            // Carried off by no hop of his journey (a death, a recall by hand): his way before it
            // leads nowhere now, and the track begins again where he landed.
            *self = LeadTrack {
                my_teleport: self.my_teleport,
                version: self.version + 1,
                ..LeadTrack::of(leader, live)
            };
        }
        if live.teleported_at != self.teleported_at {
            self.teleported_at = live.teleported_at;
            if let Some(step) = self.hop.take() {
                // Through his hop: the stretch ends where he last stood, then for a portal in its
                // mouth, which carries off whoever walks into it (`Portal.cs:103`).
                let last_at = self.last_at;
                self.cut(last_at, false);
                if let Some(last) = self.stretches.back_mut() {
                    if let Step::Portal { mouth, .. } = &step {
                        last.points.push(point(*mouth, EdgeKind::Walk));
                    }
                    last.hop = Some(step);
                }
                self.stretches.push_back(Stretch {
                    points: vec![point(here, EdgeKind::Walk)],
                    hop: None,
                });
                if std::mem::take(&mut self.ahead) {
                    // Already through on its own beside him: his way on starts where he lands.
                    self.stretches.pop_front();
                    (self.walked, self.mine) = (None, 0);
                }
                self.his = None;
                self.version += 1;
            }
        }
        match (&live.course, self.his) {
            (Some(c), Some((planned, base, _))) if c.planned == planned => {
                self.his = Some((planned, base, c.next));
            }
            (None, None) => {
                // Moved with no course (a server walk, a sidestep): where he stood is on it.
                let last = self.stretches.back().and_then(|s| s.points.last());
                if last.is_none_or(|w| w.place.at.distance(here.at) > ac_nav::steering::ARRIVE) {
                    self.cut(here, live.aloft);
                    self.version += 1;
                }
            }
            (Some(c), _) => {
                // Planned afresh: what he walked of the old course stands, to where he planned
                // the new one from, and the new one goes on from there.
                self.cut(
                    Place {
                        at: c.start,
                        cell: here.cell,
                    },
                    live.aloft,
                );
                if let Some(last) = self.stretches.back_mut() {
                    let base = last.points.len();
                    last.points.extend(c.waypoints.iter().copied());
                    self.his = Some((c.planned, base, c.next));
                }
                self.version += 1;
            }
            (None, Some(_)) => {
                // Put down: what he walked of it stands, to where he stopped.
                self.cut(here, live.aloft);
                self.version += 1;
            }
        }
        self.last_at = here;
        self.hop = live.hop.clone();
        // His recall or gem put down unlanded: the one it took with him leads nowhere of his.
        self.ahead &= self.hop.is_some();
    }

    /// End the last stretch where he walked to, at `at`: his course's waypoints ahead go, the spot
    /// he stands on mid-leg its last point, flown to when he is `aloft` (never walked off it).
    fn cut(&mut self, at: Place, aloft: bool) {
        let his = self.his.take();
        let Some(last) = self.stretches.back_mut() else {
            return;
        };
        let mut kind = EdgeKind::Walk;
        if let Some((_, base, next)) = his {
            let walked = (base + next).min(last.points.len());
            kind = last.points.get(walked).map_or(kind, |w| w.kind);
            last.points.truncate(walked);
        }
        if aloft {
            kind = EdgeKind::Fly;
        }
        last.points.push(point(at, kind));
    }

    /// Where he took the first hop still ahead of the follower: its stretch's end.
    pub(crate) fn hop_mouth(&self) -> Option<glam::Vec3> {
        let first = self
            .stretches
            .front()
            .filter(|_| self.stretches.len() > 1)?;
        first.points.last().map(|p| p.place.at)
    }

    /// How far (metres, along his route) the follower at `me`, walking at point `mine` of the
    /// first stretch, is behind the leader at `him`: a portal he took on the way counts nothing.
    pub(crate) fn behind(&self, me: glam::Vec3, him: glam::Vec3) -> f32 {
        self.along(me, him, false)
    }

    /// [`behind`](Self::behind) on the flat: a climb or descent on his route is no way off him to
    /// follow (flown straight up, he is still beside it).
    pub(crate) fn behind_flat(&self, me: glam::Vec3, him: glam::Vec3) -> f32 {
        self.along(me, him, true)
    }

    /// The distance along his route from `me` to `him`, on the `flat` or in 3D.
    fn along(&self, me: glam::Vec3, him: glam::Vec3, flat: bool) -> f32 {
        let apart = |a: glam::Vec3, b: glam::Vec3| match flat {
            true => a.truncate().distance(b.truncate()),
            false => a.distance(b),
        };
        let last = self.stretches.len().saturating_sub(1);
        let mut from = me;
        let mut total = 0.0;
        for (i, s) in self.stretches.iter().enumerate() {
            let first = if i == 0 { self.mine } else { 0 };
            let upto = match i == last {
                true => self
                    .his
                    .map_or(s.points.len(), |(_, base, next)| base + next),
                false => s.points.len(),
            };
            if i > 0 {
                // Out of the portal's exit, the walk goes on from there.
                from = s.points.first().map_or(from, |w| w.place.at);
            }
            for w in s
                .points
                .get(first..upto.min(s.points.len()))
                .unwrap_or_default()
            {
                total += apart(from, w.place.at);
                from = w.place.at;
            }
        }
        total + apart(from, him)
    }
}

/// The STEPS rows that follow a leader, whose walks are following's (`Owner::Step`).
pub(crate) const FOLLOW_ROWS: [&str; 2] = ["catch up", "follow"];

impl Client {
    /// The mate this character takes its lead from: the team is on, this
    /// character is not the one leading, and that mate asked to lead
    /// (`Team::lead`). Only the asking makes a leader to take from: a
    /// roster whose leader is no more than the first name in it is a
    /// party of equals, and nobody goes anywhere for it.
    pub(crate) fn team_leader(&self) -> Option<&Mate> {
        let team = &self.autoplay.config.team;
        if !team.enabled || team.lead || self.autoplay.team.leader {
            return None;
        }
        self.autoplay.team.leader_mate().filter(|m| m.leads)
    }

    /// The leader this character follows, when it follows one.
    pub(crate) fn followed_leader(&self) -> Option<&Mate> {
        if !self.autoplay.config.team.follow {
            return None;
        }
        self.team_leader()
    }

    /// Whether the leader says where this character goes: followed, and not on a town run of its
    /// own, which following waits out. Its own walks step aside; the area limits only its fights.
    pub(crate) fn is_led(&self) -> bool {
        self.followed_leader().is_some()
            && !self.autoplay.growth.town_run_under_way()
            && !self.is_released()
    }

    /// Off his route for an order of its own (a hover, an errand, a hold, the stone): its track of
    /// him goes, so the next walk after him joins his route from where both then stand, never from
    /// a point of it kept from before (it then read as far behind and planned trips of its own).
    fn leave_his_route(&mut self) {
        self.autoplay.lead_track = None;
    }

    /// His order changed (`Assignment::is_same_order`): the walk and journey following set going
    /// for the old one end this tick, before a recall of it is cast.
    fn take_new_order(&mut self, assigned: &Option<super::assign::Assignment>) {
        let same = match (&self.autoplay.assigned_last, assigned) {
            (Some(a), Some(b)) => a.is_same_order(b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.autoplay.assigned_last = assigned.clone();
        // Lost and the wait before a next plan were the old order's: said on, he fetched it from
        // a hover, and the new order's first journey waited the old one's ten seconds.
        self.autoplay.lost_leader = false;
        self.autoplay.next_follow_plan = None;
        if self.journey_row().is_some_and(|r| FOLLOW_ROWS.contains(&r)) {
            self.cancel_travel();
        }
        self.stop_going(Some(self.step_owner()), "the escort's order changed");
    }

    /// Keep up with the leader: fly when it flies, walk straight after
    /// it while it is near, plan a journey after it when it has gone
    /// through a portal. With `urgent`, only a leader that has got well
    /// away counts (it is fetched before a fight); otherwise any leader
    /// further than the following distance. True while on the way.
    pub(crate) fn autoplay_follow(&mut self, now: Instant, urgent: bool) -> bool {
        let team = self.autoplay.config.team.clone();
        if !team.enabled || !team.follow || team.lead || self.autoplay.team.leader {
            return false;
        }
        // A run under way that its duty lets act leaves it out (`decide::allowed`).
        let Some(leader) = self
            .autoplay
            .team
            .leader_mate()
            .filter(|m| m.leads)
            .cloned()
        else {
            return false;
        };
        let Some(me) = self.my_position() else {
            return false;
        };
        let keep = team.follow_distance.max(1.5);
        // A parked or halted escort's squad stands at its lifestone; one let go to its own errand
        // does it (docs/squad-design.md section 10).
        if leader.role == Role::Escort {
            // On a job it does what he assigns it (`assign`); none heard yet, it holds where it is.
            let assigned = self.assignment();
            self.take_new_order(&assigned);
            if leader.squad.job.is_some() && assigned.is_none() {
                self.leave_his_route();
                self.stop_going(Some(self.step_owner()), "no word from the escort");
                let line = format!("holding for word from {}", leader.name);
                self.autoplay.say(Doing::Following, line);
                return true;
            }
            // Out of reach above the errand he clears, then down to it (docs/squad-design.md 11).
            if self.hover_for_escort(&leader, now) {
                self.leave_his_route();
                return true;
            }
            // Dead on a job, he comes back to the squad: it holds where it is (squad-design 12.4).
            if assigned == Some(super::assign::Assignment::Hold) {
                self.leave_his_route();
                self.stop_going(Some(self.step_owner()), "the escort comes back");
                let line = format!("holding while {} comes back", leader.name);
                self.autoplay.say(Doing::Following, line);
                return true;
            }
            // Parked while he hunts a dungeon alone, it hides past its bounds (squad-design 13).
            if self.hide_for_escort(&leader, now) {
                self.leave_his_route();
                return true;
            }
            if self.squad_stand().is_some() {
                self.leave_his_route();
                return self.stand_for_escort(now);
            }
            if self.is_released() {
                self.leave_his_route();
                return false;
            }
        }
        // A squad holds at the last cleared spot while its escort clears ahead (rule 6,
        // docs/squad-design.md section 9): it fights nothing, and is not led into the fight.
        if leader.role == Role::Escort && leader.squad.fighting {
            self.leave_his_route();
            self.stop_going(Some(self.step_owner()), "the escort clears ahead");
            let holding = format!("holding while {} clears ahead", leader.name);
            self.autoplay.say(Doing::Following, holding);
            return true;
        }
        // Into an arena and through its rooms the way the leader went: a teleport and portals.
        if let Some(on) = self.follow_arena(&leader, now) {
            if on {
                self.autoplay
                    .say(Doing::Following, format!("following {}", leader.name));
            }
            return on;
        }
        // Overland on a job the squad flies after its escort, out of every creature's reach: to the
        // mouth of a hop he took, landing there to take it after him.
        if leader.role == Role::Escort {
            if let Some(live) = &leader.live {
                self.see_lead(&leader, live);
            }
            let track = (self.autoplay.lead_track.as_ref()).filter(|t| t.guid == leader.guid);
            let mouth = track.and_then(|t| t.hop_mouth());
            if self.fly_over_to_escort(&leader, mouth, now) {
                return true;
            }
        }
        let flat = self
            .offset_of(&leader)
            .unwrap_or_default()
            .truncate()
            .length();
        // Walking his route, how far behind him is measured along it, a portal counting nothing.
        if let Some(live) = &leader.live {
            self.see_lead(&leader, live);
        }
        let track = (self.autoplay.lead_track.as_ref()).filter(|t| t.guid == leader.guid);
        let flat = match (&leader.live, track) {
            // Landed before him by its own recall: where he lands is where it waits.
            (Some(_), Some(t)) if t.ahead => 0.0,
            // Along his route on the flat: his takeoff's climb is no way off him
            // (a_squad_and_its_escort_take_his_portal_to_an_errand_flying_high_over_its_walks).
            (Some(_), Some(t)) => t.behind_flat(me, leader.world),
            _ => flat,
        };
        let far = flat > follow_break(keep);
        if urgent && !far {
            return false;
        }
        // Following's journey is walked for whichever of its rows runs now.
        if self.is_follow_journey() {
            self.keep_journey();
        }
        // A leader played here is followed along his own route, never chased; once on it, kept to
        // however far behind, never put down mid-flight (a_squad_and_its_escort_take_his_portal_*).
        let on_his_route = self.going.as_ref().is_some_and(|g| g.led);
        if leader.live.is_some() && (!far || on_his_route) {
            // His route says where it flies (its flown legs); already up, the flight is the
            // route's from here, flown down off them as any flight let go (`Player::set_noclip`).
            if self.flies_freely() {
                self.steering.flying = true;
            }
            return self.follow_route(&leader, keep, now);
        }
        // Chased, it flies when the leader flies and lands when it lands: never under one in the
        // air on his route's flown leg (a_member_chasing_its_leader_up_on_his_route_keeps_flying).
        if leader.flying && !self.flies_freely() {
            self.set_noclip(true);
        } else if !leader.aloft && self.flies_freely() {
            self.set_noclip(false);
        }
        if let Some(t) = self.autoplay.lead_track.as_mut() {
            t.gap = None;
        }
        // Beside it on its floor; a leader on the floor above is walked up to, not stood under.
        if reached(me, leader.world, keep) {
            self.stop_at_leader();
            return false;
        }
        if far {
            // Whatever we were fighting is not worth losing the leader.
            self.let_go(Release::Targets);
        }
        let goal = glam::Vec2::new(leader.world.x, leader.world.y);
        let mut refused = None;
        // A leader the region holds is walked (or flown) to; past it (a portal taken) a journey.
        let place = match leader.cell {
            0 => self.place_at(leader.world),
            cell => ac_world::Place {
                at: leader.world,
                cell,
            },
        };
        let held = self.is_in_region(place);
        if held {
            // A journey after it planned for a refused walk is kept while it is bound for it.
            let on_the_way = self.is_follow_journey()
                && self
                    .autoplay
                    .follow_trip
                    .is_some_and(|g| g.distance(goal) <= FOLLOW_TRIP_MOVED);
            if !on_the_way {
                if self.autoplay.follow_trip.take().is_some() && self.traveling() {
                    self.cancel_travel();
                }
                match self.go(self.step_owner(), self.mate_goal(&leader, keep), now) {
                    Did::Done => {
                        self.stop_at_leader();
                        return false;
                    }
                    // Flown, a walk goes straight there whatever the planner says.
                    Did::Blocked(why) if !self.flies_freely() => refused = Some(why.what),
                    _ => {
                        // Past the region the slot set off on a journey: following's, for a stop.
                        if self.traveling() {
                            self.autoplay.follow_trip = self.travel_goal_xy();
                        }
                    }
                }
            }
        }
        if refused.is_some() || !held {
            // Out of sight (through a portal, say), or no walk there: a journey, planned again once
            // it has moved on. Not while it stands where a journey cannot end -- inside the Town
            // Network hub, or a dungeon -- in another landblock: it will come out.
            let indoors = leader.cell & 0xFFFF >= 0x100;
            let my_block = self.player.as_ref().map(|p| p.landblock());
            if indoors && my_block != Some(leader.cell & 0xFFFF_0000) {
                let after = &leader.name;
                if leader.role == Role::Escort && self.is_left_behind(leader.cell, me) {
                    if self.is_follow_journey() {
                        self.cancel_travel();
                    }
                    self.stop_going(Some(self.step_owner()), "left behind by the escort");
                    let line = format!("holding for {after} to come back and lead it in");
                    self.autoplay.say(Doing::Following, line);
                    return true;
                }
                if leader.role == Role::Escort && self.follow_into(leader.cell, after, me, now) {
                    return true;
                }
                self.stop_going(Some(self.step_owner()), "the leader is indoors elsewhere");
                self.autoplay
                    .say(Doing::Following, "waiting for the leader to come out");
                return false;
            }
            let stale = self
                .autoplay
                .follow_trip
                .is_none_or(|g| g.distance(goal) > FOLLOW_TRIP_MOVED);
            let due = self.autoplay.next_follow_plan.is_none_or(|t| now >= t);
            if (stale || !self.traveling()) && due {
                self.stop_going(Some(self.step_owner()), "a journey after the leader");
                // On the leader's way, whatever the leader is on (see
                // `Client::on_its_way`): not a road of its own.
                let planned = self.travel_about(crate::Goal::At {
                    place,
                    within: keep,
                });
                // Recorded by what is under way, not by the answer: a journey can start and still
                // answer no, and a plan that failed leaves the one before it running.
                if self.traveling() && self.travel_goal_xy() == Some(goal) {
                    self.autoplay.follow_trip = Some(goal);
                } else if !self.is_follow_journey() {
                    self.autoplay.follow_trip = None;
                }
                let wait = if planned { 3 } else { 10 };
                self.autoplay.next_follow_plan = Some(now + Duration::from_secs(wait));
            }
            if let Some(why) = refused.filter(|_| !self.traveling()) {
                self.autoplay
                    .note(format!("no way to {} ({why})", leader.name), now);
                // Said on the board: an escort comes back for it.
                self.autoplay.lost_leader = true;
                return false;
            }
        }
        self.autoplay.lost_leader = false;
        self.autoplay
            .say(Doing::Following, format!("following {}", leader.name));
        true
    }

    /// Walk `leader`'s route behind him, `keep` metres back along it, and take his portals where he
    /// took them (docs/movement-plan.md, a follower walks its leader's route). True while on it.
    fn follow_route(&mut self, leader: &Mate, keep: f32, now: Instant) -> bool {
        let owner = self.step_owner();
        let Some(mut track) = self.autoplay.lead_track.take() else {
            return false;
        };
        let on = self.walk_track(&mut track, leader, keep, owner, now);
        self.autoplay.lead_track = Some(track);
        if on {
            self.autoplay.lost_leader = false;
            let following = format!("following {}", leader.name);
            self.autoplay.say(Doing::Following, following);
        }
        on
    }

    /// The walk along `track`'s first stretch, or the hop at its end; false standing beside him.
    fn walk_track(
        &mut self,
        track: &mut LeadTrack,
        leader: &Mate,
        keep: f32,
        owner: Owner,
        now: Instant,
    ) -> bool {
        let Some(me) = self.my_position() else {
            return false;
        };
        if track.hopping {
            self.keep_journey();
            return true;
        }
        if track.ahead {
            // Through on its own beside him, before him: where it landed it waits for him.
            self.stop_going(Some(owner), "landed ahead of him");
            track.gap = Some(0.0);
            return true;
        }
        // His recall or gem begun beside him: its own, begun with his, lands with him.
        let cast = (track.hop.as_ref()).filter(|s| !matches!(s, Step::Portal { .. }));
        let beside = track.behind(me, leader.world) <= follow_break(keep);
        // His summoned portal is its hop from over him too, hovering out of reach.
        let summons = |s: &&Step| matches!(s, Step::Recall { spell, .. } if ac_world::recalls::summoned(*spell).is_some());
        let over = cast.is_some_and(|s| summons(&s))
            && track.behind_flat(me, leader.world) <= crate::travel::SUMMON_BESIDE;
        if let Some(own) = cast.filter(|_| (beside || over) && track.stretches.len() == 1) {
            if let Some(own) = self.own_hop(own) {
                self.take_hop(owner, own);
                (track.hopping, track.ahead) = (true, true);
                return true;
            }
        }
        let Some(first) = track.stretches.front() else {
            return false;
        };
        let end = first.points.last().map(|w| w.place);
        if let (Some(step), Some(end)) = (first.hop.as_ref(), end) {
            if reached(me, end.at, ac_nav::steering::ARRIVE) {
                // Where he went: his portal, taken as he took it, or its own recall or gem.
                let Some(own) = self.own_hop(step) else {
                    return false;
                };
                self.take_hop(owner, own);
                track.hopping = true;
                return true;
            }
        }
        let behind = track.behind(me, leader.world);
        track.gap = Some(behind);
        let walking = live_course(leader);
        if behind <= keep && !walking {
            // Beside him where he stands: other rows may act.
            return false;
        }
        let fresh = track.walked.map(|(v, _)| v) != Some(track.version) || !self.keep_along(owner);
        if fresh {
            let pts = &track.stretches[0].points;
            let mut from = track.mine.min(pts.len().saturating_sub(1));
            // Up already, or beside the foot of his flown climb, his flown leg is taken from where
            // it is: a step to his spot first would hold its takeoff a second (`TAKEOFF_STILL`).
            let climbs = pts.get(from + 1).is_some_and(|w| w.kind == EdgeKind::Fly);
            let foot = pts[from].place.at;
            let beside = foot.truncate().distance(me.truncate()) <= keep;
            if climbs && pts[from].kind != EdgeKind::Fly && (beside || self.noclip()) {
                from += 1;
            }
            self.go_along(owner, &pts[from..], now);
            track.walked = Some((track.version, from));
            track.my_teleport = self.teleported_at;
        }
        if let (Some((_, from)), Some(c)) = (track.walked, self.steering.route.as_ref()) {
            track.mine = from + c.next;
        }
        let gap = track.behind(me, leader.world);
        track.gap = Some(gap);
        self.steering.room = Some(gap - keep);
        true
    }

    /// Whether the way into the dungeon of `cell` lies more than a landblock from it outdoors: he
    /// went in by a hop it did not take, and it is never sent after him alone (the user,
    /// 2026-12-24: not unbuffed from the lifestone, four portals off). It holds till he is back.
    fn is_left_behind(&self, cell: u32, me: glam::Vec3) -> bool {
        let Some(door) = crate::hunt::entrance(cell, me.truncate()) else {
            return false;
        };
        let block = |cell: u32| ((cell >> 24) as i32, (cell >> 16 & 0xFF) as i32);
        let mine = self.player.as_ref().map_or(0, |p| p.cell);
        let (a, b) = (block(mine), block(door.from_cell));
        mine & 0xFFFF < 0x100 && ((a.0 - b.0).abs() > 1 || (a.1 - b.1).abs() > 1)
    }

    /// Set off for `owner` on `step`, its own hop after its leader's.
    fn take_hop(&mut self, owner: Owner, step: Step) {
        let exit = step.end();
        let trip = ac_world::trip::Trip {
            steps: vec![step],
            seconds: 0.0,
        };
        let goal = crate::Goal::At {
            place: exit,
            within: crate::travel::ARRIVE,
        };
        self.stop_going(Some(owner), "his hop");
        self.start_trip(owner, trip, goal);
        self.autoplay.follow_trip = Some(exit.at.truncate());
    }

    /// Its own way to take `his` hop after its leader: his portal as it is, else a recall or gem
    /// of its own landing where his does; `None` with none.
    pub(crate) fn own_hop(&self, his: &Step) -> Option<Step> {
        let exit = his.end();
        match his {
            // His summoned portal stands for all of them: the step as it is, his portal used.
            Step::Recall { spell, .. } if ac_world::recalls::summoned(*spell).is_some() => {
                Some(his.clone())
            }
            Step::Recall { .. } => (self.castable_recalls().into_iter())
                .find(|r| lands_alike(r.exit, exit))
                .map(|r| Step::Recall {
                    spell: r.spell,
                    name: r.name,
                    exit: r.exit,
                }),
            Step::Gem { .. } => (self.carried_gems().into_iter())
                .find(|g| lands_alike(g.exit, exit))
                .map(|g| Step::Gem {
                    guid: g.guid,
                    name: g.name,
                    exit: g.exit,
                    summons: g.summons,
                }),
            _ => Some(his.clone()),
        }
    }

    /// Of `recalls` and `gems`, those every one of its party (`party_mates`) can take after it, one
    /// of its own landing alike; one heard only on the board has none. All, travelling alone.
    pub(crate) fn followable_hops(
        &self,
        recalls: Vec<Recall>,
        gems: Vec<Gem>,
    ) -> (Vec<Recall>, Vec<Gem>) {
        let followers = self.party_mates();
        if followers.is_empty() {
            return (recalls, gems);
        }
        let can = |exit: Place| {
            followers.iter().all(|m| {
                m.live.as_ref().is_some_and(|l| {
                    let mut own =
                        (l.recalls.iter().map(|r| r.exit)).chain(l.gems.iter().map(|g| g.exit));
                    own.any(|e| lands_alike(e, exit))
                })
            })
        };
        // A summoned portal takes whoever its own rules do, as it would where it stands.
        let party = self.party_means();
        let opens = |r: &Recall| {
            ac_world::recalls::summoned(r.spell).is_some()
                && (ac_world::portals::all().iter())
                    .filter(|p| {
                        lands_alike(
                            Place {
                                at: p.to,
                                cell: p.to_cell,
                            },
                            r.exit,
                        )
                    })
                    .all(|p| p.usable_by(party.low, &party.quests) && p.admits(party.who))
        };
        let recalls = (recalls.into_iter())
            .filter(|r| opens(r) || can(r.exit))
            .collect();
        (recalls, gems.into_iter().filter(|g| can(g.exit)).collect())
    }

    /// Take in what `leader`, played here, does this tick on the route it follows him by, and
    /// where on it the follower walks at, from the walk in the slot along it.
    fn see_lead(&mut self, leader: &Mate, live: &Live) {
        let track = (self.autoplay.lead_track.take()).filter(|t| t.guid == leader.guid);
        let mut track = track.unwrap_or_else(|| LeadTrack {
            my_teleport: self.teleported_at,
            ..LeadTrack::of(leader, live)
        });
        track.see(leader, live);
        // Carried off by the portal at the first stretch's end (taken, or walked into): the next
        // stretch is walked from its exit.
        let through = track.my_teleport != self.teleported_at;
        if track.hopping && !self.traveling() && !through {
            // Its own hop came to nothing: nothing of its is ahead of him.
            track.ahead = false;
        }
        if through || (track.hopping && !self.traveling()) {
            if track.stretches.len() > 1 {
                track.stretches.pop_front();
            }
            // Through more of his hops than it saw (its own planner's way out of a dungeon): on to
            // the stretch begun where it landed, never one in a space it has left.
            let mine = self.player.as_ref().map_or(0, |p| p.cell >> 16);
            let starts_here =
                |s: &Stretch| (s.points.first()).is_some_and(|w| w.place.cell >> 16 == mine);
            if (track.stretches.iter().skip(1)).any(starts_here) {
                while !starts_here(&track.stretches[0]) {
                    track.stretches.pop_front();
                }
            }
            track.hopping = false;
            track.walked = None;
            track.mine = 0;
            track.my_teleport = self.teleported_at;
            track.version += 1;
        }
        // Standing already where his last hop landed, sent there by its own order (the gathering's
        // /lifestone before his recall to it): his way before that hop is none of its.
        let landed = (track.stretches.back())
            .and_then(|s| s.points.first())
            .map(|w| w.place);
        let there = self.my_position().zip(landed).is_some_and(|(me, at)| {
            let mine = self.player.as_ref().map_or(0, |p| p.cell >> 16);
            let flat = me.truncate().distance(at.at.truncate());
            at.cell >> 16 == mine && flat <= crate::travel::SUMMON_BESIDE
        });
        if there && track.stretches.len() > 1 && !track.hopping {
            let last = track.stretches.len() - 1;
            track.stretches.drain(..last);
            (track.walked, track.mine) = (None, 0);
            track.version += 1;
        }
        let led = self.going.as_ref().is_some_and(|g| g.led);
        if let (Some((_, from)), Some(c)) = (track.walked, self.steering.route.as_ref()) {
            if led {
                track.mine = from + c.next;
            }
        }
        self.autoplay.lead_track = Some(track);
    }

    /// After the escort named `after` into the dungeon of `cell`, where he stands or hunts, through
    /// the portal nearest (`hunt::entrance`), the visit planning the way there whole as
    /// keep_to_area's does. False with no way in.
    pub(super) fn follow_into(
        &mut self,
        cell: u32,
        after: &str,
        me: glam::Vec3,
        now: Instant,
    ) -> bool {
        if self.visiting().is_some() {
            if self.is_own_visit() {
                self.tick_visit(now);
            }
            return true;
        }
        // The mouth in the open, else the portal on from the dungeon it stands in
        // (a_squad_left_in_the_town_network_takes_its_portal_after_its_escort).
        let inside = self.player.as_ref().map(|p| p.landblock());
        let on = |b| crate::hunt::door_between(b, cell, me.truncate());
        let Some(portal) = crate::hunt::entrance(cell, me.truncate()).or_else(|| on(inside?))
        else {
            return false;
        };
        if !self.visit_portal(portal) {
            let why = format!("no way to {} after {after}", portal.name);
            self.autoplay.note(why, now);
            return false;
        }
        let into = format!("into {} after {after}", portal.name);
        self.autoplay.say(Doing::Following, into);
        true
    }

    /// Standing beside the leader: following's walk and its journey after it end.
    fn stop_at_leader(&mut self) {
        self.autoplay.lost_leader = false;
        self.stop_going(Some(self.step_owner()), "beside the leader");
        if self.autoplay.follow_trip.take().is_some() && self.traveling() {
            self.cancel_travel();
            self.stop_stretch("beside the leader");
        }
    }

    /// Let go of following's walk (its rows' own, `FOLLOW_ROWS`) and the journey it planned while
    /// still following's; what others planted stays.
    pub fn stop_following(&mut self) {
        let mut let_go = false;
        let owner = self.going.as_ref().map(|g| g.owner);
        if let Some(o) = owner.filter(|o| FOLLOW_ROWS.iter().any(|r| *o == Owner::Step(r))) {
            self.stop_going(Some(o), "no leader followed");
            let_go = true;
        }
        // The trip alone: a visit riding on it is its own, and plans
        // again once the trip is gone.
        // Its stretch too, which the body's frame would walk once more before seeing no journey.
        if self.is_follow_journey() {
            self.end_trip();
            self.stop_stretch("no leader followed");
            let_go = true;
        }
        // A goal with no journey under way is what a failed replan leaves between ticks
        // (`cancel_travel_keeping_refusals`); whoever wants it plans again, but a death keeps it.
        if !self.traveling() && self.travel_goal_xy().is_some() {
            self.end_trip();
            let_go = true;
        }
        self.autoplay.follow_trip = None;
        self.autoplay.next_follow_plan = None;
        self.autoplay.lead_track = None;
        if let_go {
            tracing::info!("follow: no leader followed now; letting go of the way after it");
        }
    }

    /// Whether the journey under way is the one following planned: bound for `Autoplay.follow_trip`
    /// exactly, since the planner keeps the goal it was given.
    pub(crate) fn is_follow_journey(&self) -> bool {
        self.traveling()
            && self.autoplay.follow_trip.is_some()
            && self.travel_goal_xy() == self.autoplay.follow_trip
    }

    /// How close two characters must stand to hand something over.
    pub(super) const REACH: f32 = 5.0;
}

/// Whether `leader` walks a course of his own this tick.
fn live_course(leader: &Mate) -> bool {
    leader.live.as_ref().is_some_and(|l| l.course.is_some())
}

#[cfg(test)]
mod tests;
