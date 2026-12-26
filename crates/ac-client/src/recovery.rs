//! Coming back from a death (at the lifestone, buffs purged, vitae, gear on the corpse): first
//! after "survive", it waits out the respawn, rebuffs, walks to the corpse, empties it, rewields
//! and hands back. [`Recovery`] decides from a [`View`], one [`Action`] a tick, no client state.
//! Given up: a corpse with no way to it, or one that killed again; never for the time taken. Every
//! body is kept ([`Body`], saved) and gone back for in turn till it rots; too many deaths log off.

use std::time::{Duration, Instant};

use glam::{Vec2, Vec3};

use crate::autoplay::{Doing, Release, CORPSE_REACH, LOOT_TIMEOUT};
use crate::body::server_walk::reached;
use crate::did::Did;
use crate::{Client, Goal};
use ac_world::Place;
use serde::{Deserialize, Serialize};

mod bodies;

/// A lifestone further than this from the death spot means the
/// teleport has happened.
const TELEPORTED: f32 = 30.0;
/// Alive again for this long counts as landed even without a move: a
/// lifestone can stand within sight of where the character died.
const ALIVE_SETTLE: Duration = Duration::from_secs(8);
/// Time given the sheet, the purge and the vitae to arrive after landing.
const LANDED_SETTLE: Duration = Duration::from_secs(3);
/// Buffing before the walk back is given at most this long.
const REBUFF_CAP: Duration = Duration::from_secs(120);
/// Standing this near the death spot counts as arrived.
const NEAR: f32 = 12.0;
/// A corpse within this can be opened (the server walks us the rest).
const OPEN_RANGE: f32 = 20.0;
/// The corpse is asked to open at most this often.
const OPEN_EVERY: Duration = Duration::from_secs(4);
/// Standing at the death spot without the corpse in sight for this long
/// means it is gone.
const CORPSE_WAIT: Duration = Duration::from_secs(15);
/// A corpse that was in view and has vanished since is gone for good
/// (ACE destroys an emptied player corpse on the spot): this is all
/// the grace it gets.
const CORPSE_GONE: Duration = Duration::from_secs(3);
/// The hands are given this long to take the gear back up.
const REWIELD_CAP: Duration = Duration::from_secs(20);
/// One wield order at a time, this far apart.
const WIELD_EVERY: Duration = Duration::from_millis(1000);
/// The server's word that nothing was dropped counts for a death within
/// this long of it.
const RETAINED_FOR: Duration = Duration::from_secs(30);
/// Our corpses within this of a body's spot, metres on the flat, are that spot's (deaths pile up).
const ONE_SPOT: f32 = 30.0;

/// A body of ours left in the world, gone back for until emptied, given up or rotted.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Body {
    /// Where it fell, world metres.
    pub at: [f32; 3],
    /// The cell it fell in.
    pub cell: u32,
    /// Unix seconds it rots: max(1 h, level x 5 min) after the death (`Corpse.cs:110`).
    pub rots: u64,
}

impl Body {
    pub fn place(&self) -> Place {
        Place {
            at: Vec3::from(self.at),
            cell: self.cell,
        }
    }

    /// Whether it lies at `spot`: the same landblock, within [`ONE_SPOT`] on the flat.
    fn is_at(&self, spot: Place) -> bool {
        let p = self.place();
        p.cell >> 16 == spot.cell >> 16 && p.at.truncate().distance(spot.at.truncate()) <= ONE_SPOT
    }
}

/// Where the recovery has got to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Alive and not recovering: the other rules run.
    #[default]
    None,
    /// Health is at zero; waiting for the lifestone.
    Dead,
    /// Alive again, letting the respawn settle.
    Landed,
    /// Putting the buffs back before setting off.
    Rebuff,
    /// On the way back to the death spot.
    Returning,
    /// At the spot, opening and emptying the corpse.
    Looting,
    /// Taking the gear up again.
    Rewielding,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Phase::None => "alive",
            Phase::Dead => "dead",
            Phase::Landed => "back at the lifestone",
            Phase::Rebuff => "putting the buffs back",
            Phase::Returning => "going back for the corpse",
            Phase::Looting => "emptying the corpse",
            Phase::Rewielding => "taking the gear up again",
        }
    }
}

/// What the world looks like this tick, as far as the recovery cares.
#[derive(Clone, Debug)]
pub struct View {
    pub now: Instant,
    /// Health at zero, with a character sheet to say so.
    pub dead: bool,
    /// Where the character stands, in its cell and on its floor: a corpse is gone back for there.
    pub place: Place,
    /// Our own corpse in view: its guid and how far off it is.
    pub corpse: Option<(u32, f32)>,
    /// A journey is under way.
    pub traveling: bool,
    /// The slot follows the recovery's own walk (`Client::go`): it is asked for again each tick.
    pub walking: bool,
    /// Unix seconds now, for the bodies' rot.
    pub wall: u64,
    /// Seconds a body of ours lasts before ACE rots it.
    pub rot_secs: u64,
    /// A buff is down that could go up here: nobody sets off without it.
    pub unbuffed: bool,
    /// Log off at this many deaths within this long; `None` for no limit.
    pub death_limit: Option<(u32, Duration)>,
    /// The container open right now, if any.
    pub open: Option<u32>,
    /// The loot rules have our corpse in hand, opening or emptying it.
    pub emptying: bool,
    /// Our corpse has been emptied.
    pub emptied: bool,
    /// Of the items that were wielded at death, the ones now carried in
    /// a pack rather than wielded.
    pub carried: Vec<u32>,
    /// Everything wielded right now, for remembering at death.
    pub wielded: Vec<u32>,
    /// Where a journey was bound, for picking it up again.
    pub trip: Option<Goal>,
    /// What we were fighting, by name.
    pub fighting: Option<String>,
    /// Whether the corpse is to be gone back for at all.
    pub recover: bool,
    /// An escort has yet to make the body safe (`Client::is_corpse_run_held`): none is set off for,
    /// and a way back under way is put down, the body kept for later.
    pub held: bool,
    /// The body its escort let it down for (`Client::body_let_down_for`): that one is gone for.
    pub sent_to: Option<Place>,
}

/// The one thing to do this tick.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Not recovering: the rest of the rules run.
    Nothing,
    /// Hold the other rules and wait.
    Wait,
    /// Run the buff rule (the driver reports back when nothing is due).
    Buff,
    /// Plan and start a journey to the place of the death.
    Travel(Place),
    /// Open this corpse.
    Open(u32),
    /// Empty this corpse of everything on it, by the loot rules' paced run, which closes it.
    Empty(u32),
    /// Wield this item.
    Wield(u32),
    /// Done: hand back to the rules, resuming this journey if any.
    Finish { trip: Option<Goal> },
    /// Too many deaths in too short a time: log the character off where it landed.
    LogOff { deaths: u32 },
}

/// The recovery in progress.
#[derive(Clone, Debug)]
pub struct Recovery {
    pub phase: Phase,
    /// When the phase began.
    pub since: Instant,
    /// The place of the death, cell and floor: where the body last stood alive, else
    /// [`View::place`].
    pub death: Option<Place>,
    /// Where the body last stood alive, every frame (`tick_player`): the death may be seen only
    /// once the server has moved it to the lifestone (a_death_seen_at_the_lifestone_keeps_where_it_fell).
    pub alive_at: Option<Place>,
    /// The corpse being gone back for, once seen.
    pub corpse: Option<u32>,
    /// What was in the hands at death.
    pub wielded: Vec<u32>,
    /// Where the journey was bound at death.
    pub trip: Option<Goal>,
    /// What killed us, by name (what we were fighting).
    pub killer: Option<String>,
    /// Deaths since the recovery began, this one included.
    pub deaths: u32,
    /// Alive again since (while `Dead`).
    alive_since: Option<Instant>,
    /// The buff rule found nothing more to cast.
    buffs_done: bool,
    /// When the corpse was last asked to open.
    last_open: Option<Instant>,
    /// When a wield order last went out.
    last_wield: Option<Instant>,
    /// Corpse abandoned: the walk back finishes without it.
    abandoned: bool,
    /// When the server said nothing was dropped (see [`Recovery::heard`]).
    retained_at: Option<Instant>,
    /// Every body of ours still to go back for, oldest first.
    pub bodies: Vec<Body>,
    /// The bodies changed since last written out.
    pub bodies_changed: bool,
    /// When each recent death fell, for the death limit.
    deaths_at: Vec<Instant>,
}

impl Default for Recovery {
    fn default() -> Self {
        Recovery {
            phase: Phase::None,
            since: Instant::now(),
            death: None,
            alive_at: None,
            corpse: None,
            wielded: Vec::new(),
            trip: None,
            killer: None,
            deaths: 0,
            alive_since: None,
            buffs_done: false,
            last_open: None,
            last_wield: None,
            abandoned: false,
            retained_at: None,
            bodies: Vec::new(),
            bodies_changed: false,
            deaths_at: Vec::new(),
        }
    }
}

impl Recovery {
    /// Whether a recovery is under way.
    pub fn active(&self) -> bool {
        self.phase != Phase::None
    }

    fn go(&mut self, phase: Phase, now: Instant) {
        if self.phase != phase {
            tracing::info!("recovery: {}", phase.label());
        }
        self.phase = phase;
        self.since = now;
    }

    /// The driver found nothing more worth buffing (or could not).
    pub fn buffs_done(&mut self) {
        self.buffs_done = true;
    }

    /// The driver could plan no way to the spot, or to the corpse.
    pub fn no_way(&mut self) {
        self.abandoned = true;
    }

    /// The driver sent the open, at `now`: the next waits `OPEN_EVERY`.
    pub fn open_sent(&mut self, now: Instant) {
        self.last_open = Some(now);
    }

    /// A line from the server. "You have retained all your items. You do
    /// not need to recover your corpse!" means just that: nothing lies on
    /// the corpse, so there is nothing to buff up for or walk back to. A
    /// character that kept everything used to stand at its lifestone
    /// putting buffs back for two minutes, then set off for a corpse with
    /// nothing on it.
    pub fn heard(&mut self, text: &str, now: Instant) {
        if text.contains("You do not need to recover your corpse") {
            self.retained_at = Some(now);
        }
    }

    fn retained(&self, now: Instant) -> bool {
        self.retained_at
            .is_some_and(|t| now.duration_since(t) < RETAINED_FOR)
    }

    /// Note a death: where, with what in hand, bound where, fighting
    /// what. A death in the middle of a recovery keeps the first
    /// corpse's place only when the new one fell on the same spot,
    /// which is the usual case; either way the count goes up.
    fn note_death(&mut self, v: &View) {
        let again = self.active();
        self.deaths = if again { self.deaths + 1 } else { 1 };
        // The first corpse's gear is on the first corpse; the second
        // death dropped what was left. Both lie at the death spot, so
        // the spot is the newer one, and the hands are remembered
        // across both.
        self.death = Some(self.alive_at.unwrap_or(v.place));
        for g in &v.wielded {
            if !self.wielded.contains(g) {
                self.wielded.push(*g);
            }
        }
        if !again {
            self.wielded = v.wielded.clone();
            self.trip = v.trip;
            self.abandoned = false;
        }
        if v.fighting.is_some() {
            self.killer = v.fighting.clone();
        }
        // The server's word comes just after the death it is about; one
        // from before this death was about an earlier one.
        if self
            .retained_at
            .is_some_and(|t| v.now.duration_since(t) > Duration::from_secs(5))
        {
            self.retained_at = None;
        }
        self.corpse = None;
        self.alive_since = None;
        self.buffs_done = false;
        self.last_open = None;
        self.bodies.push(Body {
            at: v.place.at.into(),
            cell: v.place.cell,
            rots: v.wall + v.rot_secs,
        });
        self.bodies_changed = true;
        self.deaths_at.push(v.now);
        self.go(Phase::Dead, v.now);
    }

    /// Deaths within the limit's window that reach its count, if a limit is set.
    fn is_over_death_limit(&mut self, v: &View) -> Option<u32> {
        let (most, within) = v.death_limit?;
        self.deaths_at
            .retain(|t| v.now.duration_since(*t) <= within);
        let n = self.deaths_at.len() as u32;
        (most > 0 && n >= most).then_some(n)
    }

    /// Let go of the bodies at the spot gone back for: emptied, gone, or out of reach.
    fn forget_bodies_here(&mut self) {
        let Some(spot) = self.death else {
            return;
        };
        let before = self.bodies.len();
        self.bodies.retain(|b| !b.is_at(spot));
        if self.bodies.len() != before {
            self.bodies_changed = true;
        }
    }

    /// The next body to go back for once alive and not recovering: the one its escort let it down
    /// for, else the nearest not rotted.
    fn next_body(&mut self, v: &View) -> Option<Place> {
        let before = self.bodies.len();
        self.bodies.retain(|b| b.rots > v.wall);
        if self.bodies.len() != before {
            self.bodies_changed = true;
        }
        // Another taken, its errand would be no longer the one he let it down for, and it is held.
        let sent = |to: Place| self.bodies.iter().find(|b| b.is_at(to)).map(Body::place);
        if let Some(body) = v.sent_to.and_then(sent) {
            return Some(body);
        }
        self.nearest_body(v.place, v.wall)
    }

    /// The body not rotted nearest `here`, one on its landblock first: the next gone for, and an
    /// escorted member's errand, so the squad does every body at one spot before the next.
    pub(crate) fn nearest_body(&self, here: Place, wall: u64) -> Option<Place> {
        let out = || self.bodies.iter().filter(|b| b.rots > wall);
        let nearest = out().map(Body::place).min_by(|a, b| {
            let d = |p: &Place| {
                let other = u32::from(p.cell >> 16 != here.cell >> 16);
                (other, p.at.truncate().distance(here.at.truncate()))
            };
            let (ka, kb) = (d(a), d(b));
            ka.0.cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
        })?;
        // The oldest at that spot, on the flat: of two at one spot the same one however it
        // moves (two a pace apart, one 80 m over the other, were named in turn as it flew).
        out().find(|b| b.is_at(nearest)).map(Body::place)
    }

    /// Whether bodies at `a` and `b` lie at one spot ([`Body::is_at`]): gone down to together.
    pub(crate) fn is_one_spot(a: Place, b: Place) -> bool {
        a.cell >> 16 == b.cell >> 16 && a.at.truncate().distance(b.at.truncate()) <= ONE_SPOT
    }

    /// Done with this spot, its bodies let go of when `here_done`; the rest are kept for later.
    fn finish_spot(&mut self, now: Instant, here_done: bool) -> Action {
        if here_done {
            self.forget_bodies_here();
        }
        let trip = self.trip.take();
        let bodies = std::mem::take(&mut self.bodies);
        let deaths_at = std::mem::take(&mut self.deaths_at);
        let changed = self.bodies_changed;
        *self = Recovery::default();
        self.bodies = bodies;
        self.deaths_at = deaths_at;
        self.bodies_changed = changed;
        self.since = now;
        tracing::info!("recovery: done ({} body(ies) still out)", self.bodies.len());
        Action::Finish { trip }
    }

    fn finish(&mut self, now: Instant) -> Action {
        self.finish_spot(now, true)
    }

    /// Decide what to do this tick.
    pub fn step(&mut self, v: &View) -> Action {
        let now = v.now;
        // A death is noticed in any phase.
        if v.dead && self.phase != Phase::Dead {
            self.note_death(v);
            return Action::Wait;
        }
        if matches!(self.phase, Phase::Landed | Phase::Rebuff | Phase::Returning)
            && self.retained(now)
        {
            tracing::info!("recovery: nothing was dropped; no corpse to go back for");
            // ACE leaves no corpse for a death that dropped nothing (Player_Death.cs:409).
            self.bodies.pop();
            self.bodies_changed = true;
            return self.finish_spot(now, false);
        }
        match self.phase {
            Phase::None => {
                if v.dead || !v.recover || v.held {
                    return Action::Nothing;
                }
                let Some(body) = self.next_body(v) else {
                    return Action::Nothing;
                };
                tracing::info!("recovery: a body still out at {body:?}; going back for it");
                self.death = Some(body);
                self.trip = v.trip;
                self.wielded.clear();
                self.abandoned = false;
                self.buffs_done = false;
                self.go(Phase::Rebuff, now);
                Action::Buff
            }
            Phase::Dead => {
                if v.dead {
                    self.alive_since = None;
                    return Action::Wait;
                }
                let alive = *self.alive_since.get_or_insert(now);
                let moved = self.death.is_some_and(|d| {
                    d.at.truncate().distance(v.place.at.truncate()) > TELEPORTED
                        || d.cell >> 16 != v.place.cell >> 16
                });
                if moved || now.duration_since(alive) >= ALIVE_SETTLE {
                    self.go(Phase::Landed, now);
                }
                Action::Wait
            }
            Phase::Landed => {
                if now.duration_since(self.since) < LANDED_SETTLE {
                    return Action::Wait;
                }
                if let Some(deaths) = self.is_over_death_limit(v) {
                    return Action::LogOff { deaths };
                }
                if !v.recover || v.held {
                    return self.finish_spot(now, false);
                }
                if self.abandoned || self.death.is_none() {
                    return self.finish(now);
                }
                self.buffs_done = false;
                self.go(Phase::Rebuff, now);
                Action::Buff
            }
            Phase::Rebuff | Phase::Returning if v.held => {
                tracing::info!("recovery: held for the escort to make the body safe");
                self.finish_spot(now, false)
            }
            Phase::Rebuff => {
                // Never off with a buff down that could go up, the player's rule; the long cap is
                // for one that never takes (never_left_with_a_buff_down).
                let capped = now.duration_since(self.since) >= REBUFF_CAP;
                let buffed = !v.unbuffed || now.duration_since(self.since) >= REBUFF_CAP * 3;
                if (self.buffs_done || capped) && buffed {
                    self.go(Phase::Returning, now);
                    return self.step_returning(v);
                }
                Action::Buff
            }
            Phase::Returning => self.step_returning(v),
            Phase::Looting => self.step_looting(v),
            Phase::Rewielding => self.step_rewielding(v),
        }
    }

    fn step_returning(&mut self, v: &View) -> Action {
        let now = v.now;
        let Some(death) = self.death else {
            return self.finish(now);
        };
        if self.abandoned {
            return self.finish(now);
        }
        if let Some((guid, d)) = v.corpse {
            if d <= OPEN_RANGE {
                self.corpse = Some(guid);
                self.go(Phase::Looting, now);
                return self.step_looting(v);
            }
        }
        if v.traveling {
            return Action::Wait;
        }
        // A corpse in sight but out of reach is walked to, though its spot is near on the
        // flat: it lies on another floor (`a_corpse_on_another_floor_is_walked_to`).
        if v.corpse.is_none() && reached(v.place.at, death.at, NEAR) {
            self.go(Phase::Looting, now);
            return self.step_looting(v);
        }
        // Asked for again each tick, a journey put down for its row included: a walk ends when its
        // step stops asking, and the slot's GIVE_UP_AFTER is the one give-up: no clock leaves a corpse.
        Action::Travel(death)
    }

    fn step_looting(&mut self, v: &View) -> Action {
        let now = v.now;
        if self.abandoned {
            tracing::info!("recovery: no way to the corpse, carrying on without it");
            self.go(Phase::Rewielding, now);
            return self.step_rewielding(v);
        }
        let Some((guid, d)) = v.corpse else {
            // Not in sight: give it a moment to appear, then take it
            // as gone (decayed, or already emptied). One that was seen
            // and has gone since was taken away by the server (an
            // empty corpse is destroyed the moment it is opened), and
            // is not waited for.
            let wait = if self.corpse.is_some() {
                CORPSE_GONE
            } else {
                CORPSE_WAIT
            };
            if now.duration_since(self.since) > wait {
                tracing::info!("recovery: no corpse at the spot, carrying on without it");
                self.go(Phase::Rewielding, now);
                return self.step_rewielding(v);
            }
            return Action::Wait;
        };
        self.corpse = Some(guid);
        if v.emptied {
            self.go(Phase::Rewielding, now);
            return self.step_rewielding(v);
        }
        if v.open == Some(guid) || v.emptying {
            return Action::Empty(guid);
        }
        if d > OPEN_RANGE {
            // Seen from further off than it can be opened: walk over.
            self.go(Phase::Returning, now);
            return self.step_returning(v);
        }
        // The walk up to it is asked for again while it goes; the open itself waits its turn.
        if v.walking {
            return Action::Open(guid);
        }
        if self
            .last_open
            .is_none_or(|t| now.duration_since(t) >= OPEN_EVERY)
        {
            self.last_open = Some(now);
            return Action::Open(guid);
        }
        if now.duration_since(self.since) > CORPSE_WAIT * 2 {
            tracing::info!("recovery: the corpse would not open, carrying on without it");
            self.go(Phase::Rewielding, now);
            return self.step_rewielding(v);
        }
        Action::Wait
    }

    fn step_rewielding(&mut self, v: &View) -> Action {
        let now = v.now;
        if now.duration_since(self.since) > REWIELD_CAP {
            return self.finish(now);
        }
        let Some(&g) = v.carried.iter().find(|g| self.wielded.contains(g)) else {
            // Nothing left to take up. Anything still carried was never
            // ours to wield; anything not carried is on a corpse that
            // was not emptied, and is not coming back.
            return self.finish(now);
        };
        if self
            .last_wield
            .is_some_and(|t| now.duration_since(t) < WIELD_EVERY)
        {
            return Action::Wait;
        }
        self.last_wield = Some(now);
        Action::Wield(g)
    }
}

/// The portal into the dungeon a body lies in, when the character stands outside that dungeon:
/// none for a body on the surface or in the dungeon it is in, which the walk itself reaches.
fn way_into(death: Place, cell: u32, at: Vec3) -> Option<&'static ac_world::portals::Portal> {
    let indoors = death.cell & 0xFFFF >= 0x0100;
    if !indoors || death.cell >> 16 == cell >> 16 {
        return None;
    }
    crate::hunt::entrance(death.cell, at.truncate())
}

impl Client {
    /// Health at zero with a sheet to say so: the server has us dead
    /// and refuses everything until we stand at the lifestone.
    pub fn is_dead(&self) -> bool {
        let stats = &self.world.stats;
        !stats.name.is_empty() && stats.vital_max(0) > 0 && stats.vitals[0].current == 0
    }

    /// The vitae penalty as a fraction: 0.05 after one death.
    pub fn vitae_penalty(&self) -> f32 {
        (1.0 - self.world.stats.vitae()).max(0.0)
    }

    /// Whether the vitae is high enough that its killer should wait (see `Survive::vitae_wait`).
    pub fn vitae_cautious(&self) -> bool {
        let cfg = &self.autoplay.config.survive;
        cfg.vitae_wait && self.vitae_penalty() >= cfg.vitae_above
    }

    /// A creature to leave alone while the vitae is high: the one that killed us. A character at
    /// three quarters strength does not go straight back into the fight it just lost.
    pub fn shy_of(&self, o: &ac_world::WorldObject) -> bool {
        if !self.vitae_cautious() {
            return false;
        }
        let killer = self.autoplay.recovery.killer.as_deref();
        killer.is_some_and(|k| k.eq_ignore_ascii_case(&o.name))
    }

    /// Our own corpse in view, nearest the death spot and within [`ONE_SPOT`] of it, not yet emptied:
    /// its guid and how far off it is from where we stand, height and all (a floor below is not beside us).
    fn own_corpse(&self, me: Vec3, spot: Option<Vec2>) -> Option<(u32, f32)> {
        let name = self.world.stats.name.to_lowercase();
        if name.is_empty() {
            return None;
        }
        let want = format!("corpse of {name}");
        self.world
            .objects
            .values()
            .filter(|o| o.object_desc_flags & ac_world::object_desc_flags::CORPSE != 0)
            .filter(|o| o.name.to_lowercase() == want)
            .filter(|o| !self.autoplay.looted.contains(&o.guid))
            .filter_map(|o| {
                let p = o.world_pos()?;
                let xy = Vec2::new(p.x, p.y);
                let from_spot = spot.map_or(0.0, |s| s.distance(xy));
                (from_spot <= ONE_SPOT).then_some((from_spot, o.guid, p.distance(me)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, g, d)| (g, d))
    }

    fn recovery_view(&self, now: Instant) -> Option<View> {
        let pl = self.player.as_ref()?;
        let p = pl.world_position();
        let rec = &self.autoplay.recovery;
        let carried: Vec<u32> = rec
            .wielded
            .iter()
            .copied()
            .filter(|g| {
                self.world.is_carried(*g)
                    && self
                        .world
                        .objects
                        .get(g)
                        .is_some_and(|o| o.wielder.is_none())
            })
            .collect();
        let wielded: Vec<u32> = self.world.wielded().map(|o| o.guid).collect();
        let fighting = self
            .attack_target
            .or(self.autoplay.casting_at())
            .and_then(|g| self.world.name_of(g).map(str::to_string));
        // Following's own journey is not kept for afterwards: following plans it again itself. Nor
        // anything while led, a failed replan's goal after the leader included (it outlives a stop).
        let own_trip = self
            .journey_goal()
            .filter(|_| !self.is_follow_journey() && !self.is_led());
        let trip = self.autoplay.resume_trip.or(own_trip);
        let cfg = &self.autoplay.config.survive;
        let corpse = self.own_corpse(p, rec.death.map(|d| d.at.truncate()));
        Some(View {
            now,
            dead: self.is_dead(),
            place: Place {
                at: p,
                cell: pl.cell,
            },
            corpse,
            traveling: self.traveling(),
            walking: self.is_walking()
                && self
                    .going
                    .as_ref()
                    .is_some_and(|g| g.owner == crate::body::going::Owner::Step("recover")),
            open: self.world.open_container.as_ref().map(|c| c.0),
            emptying: corpse.is_some_and(|(g, _)| self.autoplay.is_at_corpse(g)),
            emptied: corpse.is_some_and(|(g, _)| self.autoplay.looted.contains(&g)),
            carried,
            wielded,
            trip,
            fighting,
            recover: cfg.recover_corpse,
            held: self.is_corpse_run_held(),
            sent_to: self.body_let_down_for(),
            wall: bodies::unix_now(),
            rot_secs: bodies::rot_secs(self.world.stats.level),
            // Read only while the buffs go back, and costly: every wanted spell against the pack.
            unbuffed: rec.phase == Phase::Rebuff && self.buff_down(now).is_some(),
            death_limit: (cfg.death_limit > 0).then(|| {
                let mins = cfg.death_limit_minutes.max(0.0);
                (cfg.death_limit, Duration::from_secs_f32(mins * 60.0))
            }),
        })
    }

    /// The death recovery rule: true while it has the character, so the
    /// rest of the rules wait. A reflex, after "stay alive", the sidestep
    /// and leaving a trap.
    pub fn autoplay_recover(&mut self, now: Instant) -> bool {
        // The step the tick's facts decided, else (a row called on its own) decided now.
        let decided = match self.autoplay.recovery_action.take() {
            Some((at, action, spot)) if at == now => Some((action, spot)),
            _ => self.recovery_step(now),
        };
        let Some((action, corpse_spot)) = decided else {
            return false;
        };
        self.recovery_act(action, corpse_spot, now)
    }

    /// The recovery's step this tick: decided once (as the facts are gathered, `Client::perceive`
    /// before the plan), with the upkeep of a death just died. The action and where the body lay.
    pub(crate) fn recovery_step(&mut self, now: Instant) -> Option<(Action, Option<Vec2>)> {
        self.autoplay.recovery_action = None;
        let view = self.recovery_view(now)?;
        let was = self.autoplay.recovery.phase;
        let corpse_spot = self.autoplay.recovery.death.map(|d| d.at.truncate());
        let action = self.autoplay.recovery.step(&view);
        let phase = self.autoplay.recovery.phase;
        if was == Phase::None && phase == Phase::Dead {
            // Just died: nothing can be done from here, and a journey
            // carried on from the lifestone would walk to the wrong
            // place. It is remembered in `trip` for afterwards.
            self.cancel_travel();
            // The fight is over too. A spell target left behind reads as
            // still fighting: the buffs were never put back (the buff rule
            // waits out a fight) and the walk back waited out the cap, and
            // two minutes later a creature a dungeon away was given up on.
            // No stop is needed for a cast in the air: ACE fails it on
            // death itself, and without the fizzle's price
            // (`FailCast(false)`, Player_Death.cs:173).
            self.let_go(Release::Fight);
            self.autoplay.resume_trip = None;
            self.autoplay.growth.leave_deadly_ground(now);
            // And so is a visit to a counter: the run past its walk is
            // stopped and the window closed, or the buffs that go back
            // up below would wait for a counter across the town (see
            // `Client::counter_left_behind`).
            self.counter_left_behind(now);
            let spot = self
                .autoplay
                .recovery
                .death
                .map(|d| d.at)
                .unwrap_or_default();
            tracing::info!(
                "recovery: died at ({:.0}, {:.0}) with {} item(s) wielded",
                spot.x,
                spot.y,
                self.autoplay.recovery.wielded.len()
            );
        }
        self.autoplay.recovery_action = Some((now, action.clone(), corpse_spot));
        Some((action, corpse_spot))
    }

    /// Do the recovery's step. The buffs and the emptying of its body are the plan's buffs and
    /// loot rows (`decide`), which hold every other goal meanwhile: this only says so.
    fn recovery_act(&mut self, action: Action, corpse_spot: Option<Vec2>, now: Instant) -> bool {
        let status = |c: &Client| {
            let vitae = c.vitae_penalty() * 100.0;
            if vitae > 0.0 {
                format!("{} (vitae {vitae:.0}%)", c.autoplay.recovery.phase.label())
            } else {
                c.autoplay.recovery.phase.label().to_string()
            }
        };
        match action {
            Action::Nothing => false,
            Action::Wait => {
                let s = status(self);
                self.autoplay.say(Doing::Recovering, s);
                true
            }
            Action::Buff => {
                let s = status(self);
                self.autoplay.say(Doing::Recovering, s);
                // Nothing due, or nothing castable (the wand may be on the corpse): off we go.
                if self.autoplay.recovery.phase == Phase::Rebuff && self.autoplay_buffs_settled(now)
                {
                    self.autoplay.recovery.buffs_done();
                }
                false
            }
            Action::Travel(death) => {
                // A buff gone down on the way went back up first: the plan put the urgent pass
                // ahead of this reflex (`decide`).
                let s = status(self);
                self.autoplay.say(Doing::Recovering, s);
                if self.combat {
                    self.toggle_combat();
                }
                // Into a dungeon by its way in, as the hunt goes (`hunt::entrance`): the journey
                // planner plans to no dungeon cell (a_body_in_another_dungeon_is_gone_back_for_by_its_portal).
                let here = self
                    .player
                    .as_ref()
                    .map(|pl| (pl.cell, pl.world_position()));
                if let Some(portal) = here.and_then(|(cell, at)| way_into(death, cell, at)) {
                    // A recall of his own landing in that dungeon first, as the walk back to the
                    // area goes (`autoplay_keep_to_area`); its door only with none.
                    let tie = (self.recall_into(death.cell))
                        .filter(|_| self.visiting().is_none())
                        .filter(|t| self.journey_to(t.exit, crate::travel::ARRIVE));
                    if tie.is_some() {
                        return true;
                    }
                    if self.visiting().is_none() && !self.visit_portal(portal) {
                        tracing::info!("recovery: no way to {}", portal.name);
                        self.autoplay.recovery.no_way();
                    } else if self.is_own_visit() {
                        // Ticked as the row acts: from the player's tick no row runs, and one held
                        // for the buffs never set off (a_way_back_into_a_dungeon_held_sets_off_after).
                        self.tick_visit(now);
                    }
                    return true;
                }
                let goal = self.way_back(death);
                if let Did::Blocked(why) = self.go(self.step_owner(), goal, now) {
                    tracing::info!("recovery: no way back to the death spot: {}", why.what);
                    self.autoplay.recovery.no_way();
                }
                true
            }
            Action::Open(guid) => {
                let s = status(self);
                self.autoplay.say(Doing::Recovering, s);
                if self.combat {
                    self.toggle_combat();
                }
                // Walked to first, to within the use radius (`CORPSE_REACH`), then opened.
                let goal = Goal::Near {
                    guid,
                    within: CORPSE_REACH / 2.0,
                };
                match self.go(self.step_owner(), goal, now) {
                    Did::Done => {
                        self.stop_going(Some(self.step_owner()), "at the corpse");
                        self.interact(guid);
                        self.autoplay.recovery.open_sent(now);
                        // The loot rules' run empties it, paced by the server, whatever the profile.
                        self.autoplay.take_up_corpse(guid, now, LOOT_TIMEOUT);
                    }
                    Did::Blocked(why) => {
                        tracing::info!("recovery: no way to the corpse: {}", why.what);
                        self.autoplay.recovery.no_way();
                    }
                    _ => {}
                }
                true
            }
            Action::Empty(_) => {
                // Every item comes back (`corpse_now` on our own body); the plan's loot row runs it
                // and closes it.
                self.autoplay
                    .say(Doing::Recovering, "emptying the corpse".to_string());
                false
            }
            Action::Wield(guid) => {
                let name = self.world.name_of(guid).unwrap_or_default().to_string();
                self.autoplay
                    .say(Doing::Recovering, format!("wielding {name} again"));
                self.wield_guid(guid);
                true
            }
            Action::LogOff { deaths } => {
                self.log_off_for_deaths(deaths, now);
                true
            }
            Action::Finish { trip } => {
                // A walk back to a corpse given up on would hold every other rule up.
                let to_corpse = self.travel_goal_xy().zip(corpse_spot);
                if to_corpse.is_some_and(|(g, s)| g.distance(s) <= 1.0) {
                    self.cancel_travel();
                }
                // Its visit to the dungeon's door too: left open it is another row's visit to
                // every row (`decide::allowed`), and the walk back to the area never set off.
                if self.is_own_visit() {
                    self.drop_visit("the recovery is over");
                }
                // Not for a follower, whose way is its leader's: a trip handed back outlives a stop.
                if let Some(goal) = trip.filter(|_| !self.is_led()) {
                    self.autoplay.resume_trip = Some(goal);
                }
                self.autoplay.armed_for = None;
                self.autoplay.say(Doing::Idle, "back from the dead");
                false
            }
        }
    }

    /// The walk back for the corpse: to it when in view (it may lie on another floor), else to the
    /// place of the death, cell and floor, within [`NEAR`].
    fn way_back(&mut self, death: Place) -> Goal {
        let me = self.my_position().unwrap_or(death.at);
        if let Some((guid, _)) = self.own_corpse(me, Some(death.at.truncate())) {
            return Goal::Near {
                guid,
                within: CORPSE_REACH / 2.0,
            };
        }
        Goal::At {
            place: death,
            within: NEAR,
        }
    }

    /// Whether the buff rule has nothing left it could usefully do
    /// before the walk back: nothing due, or a wand it cannot wield.
    /// The rule itself pauses between casts, so one quiet tick is not
    /// the same as being done.
    fn autoplay_buffs_settled(&self, now: Instant) -> bool {
        let cfg = &self.autoplay.config.buffs;
        if !self.has_buff_clock() {
            return false;
        }
        match self.due_buff(cfg.top_up_within, now) {
            None => true,
            Some((spell, ..)) => {
                // Due but without a wand to cast it with, and none
                // carried to wield: it is on the corpse.
                let no_caster = matches!(self.can_cast(spell), crate::magic::CastCheck::NoCaster);
                let carries_one = self
                    .world
                    .inventory()
                    .any(|o| o.item_type & ac_world::item_type::CASTER != 0);
                if no_caster && !carries_one {
                    return true;
                }
                // Or the buff rule is holding it back (its own gate):
                // the walk is not worth waiting on a bar for.
                self.buff_held_back(spell, true).is_some()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The journey under way at death: somewhere far off.
    fn far_off() -> Goal {
        Goal::At {
            place: Place::on_map(Vec2::new(5000.0, 5000.0)),
            within: 3.0,
        }
    }

    fn view(now: Instant) -> View {
        View {
            now,
            dead: false,
            place: Place::on_map(Vec2::new(1000.0, 1000.0)),
            corpse: None,
            traveling: false,
            walking: false,
            open: None,
            emptying: false,
            emptied: false,
            carried: Vec::new(),
            wielded: vec![0x8000_0001, 0x8000_0002],
            trip: Some(far_off()),
            fighting: Some("Drudge Slinker".into()),
            recover: true,
            held: false,
            sent_to: None,
            wall: 1_000_000,
            rot_secs: 36_000,
            unbuffed: false,
            death_limit: None,
        }
    }

    fn after(t0: Instant, secs: f32) -> Instant {
        t0 + Duration::from_secs_f32(secs)
    }

    /// Dies at the spot, lands at the lifestone, settles.
    fn die_and_land(r: &mut Recovery, t0: Instant) -> View {
        let mut v = view(t0);
        v.dead = true;
        assert_eq!(r.step(&v), Action::Wait);
        assert_eq!(r.phase, Phase::Dead);
        assert_eq!(r.death, Some(Place::on_map(Vec2::new(1000.0, 1000.0))));
        assert_eq!(r.wielded, vec![0x8000_0001, 0x8000_0002]);
        assert_eq!(r.killer.as_deref(), Some("Drudge Slinker"));
        // Still dead a moment later.
        v.now = after(t0, 2.0);
        assert_eq!(r.step(&v), Action::Wait);
        // Alive at the lifestone, well away.
        v.dead = false;
        v.place = Place::on_map(Vec2::new(1400.0, 1300.0));
        v.now = after(t0, 5.0);
        assert_eq!(r.step(&v), Action::Wait);
        assert_eq!(r.phase, Phase::Landed);
        v.now = after(t0, 9.0);
        v
    }

    #[test]
    fn nothing_happens_while_alive() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        assert_eq!(r.step(&view(t0)), Action::Nothing);
        assert!(!r.active());
    }

    #[test]
    fn the_whole_way_back() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        // Settled: buff first.
        assert_eq!(r.step(&v), Action::Buff);
        assert_eq!(r.phase, Phase::Rebuff);
        v.now = after(t0, 12.0);
        assert_eq!(r.step(&v), Action::Buff);
        r.buffs_done();
        v.now = after(t0, 14.0);
        // Off to the spot.
        assert_eq!(
            r.step(&v),
            Action::Travel(Place::on_map(Vec2::new(1000.0, 1000.0)))
        );
        assert_eq!(r.phase, Phase::Returning);
        v.traveling = true;
        v.now = after(t0, 20.0);
        assert_eq!(r.step(&v), Action::Wait);
        // Arrived: the corpse is in view.
        v.traveling = false;
        v.place = Place::on_map(Vec2::new(1003.0, 998.0));
        v.corpse = Some((0xC000_0001, 4.0));
        v.now = after(t0, 60.0);
        assert_eq!(r.step(&v), Action::Open(0xC000_0001));
        assert_eq!(r.phase, Phase::Looting);
        // Asked once; not again straight away.
        v.now = after(t0, 61.0);
        assert_eq!(r.step(&v), Action::Wait);
        // It opened: the loot rules' run empties it, all of it, at the server's pace.
        v.open = Some(0xC000_0001);
        v.emptying = true;
        v.now = after(t0, 62.0);
        assert_eq!(r.step(&v), Action::Empty(0xC000_0001));
        assert_eq!(r.phase, Phase::Looting);
        v.open = None;
        v.now = after(t0, 62.5);
        assert_eq!(r.step(&v), Action::Empty(0xC000_0001), "still emptying");
        // Emptied: the gear is back in the pack, one wield at a time.
        v.emptying = false;
        v.emptied = true;
        v.carried = vec![0x8000_0002, 0x8000_0001];
        v.now = after(t0, 63.0);
        assert_eq!(r.step(&v), Action::Wield(0x8000_0002));
        v.now = after(t0, 63.5);
        assert_eq!(r.step(&v), Action::Wait, "one order a second");
        v.carried = vec![0x8000_0001];
        v.now = after(t0, 64.5);
        assert_eq!(r.step(&v), Action::Wield(0x8000_0001));
        v.carried = Vec::new();
        v.now = after(t0, 66.0);
        assert_eq!(
            r.step(&v),
            Action::Finish {
                trip: Some(far_off())
            }
        );
        assert_eq!(r.phase, Phase::None);
        assert_eq!(r.step(&v), Action::Nothing);
    }

    #[test]
    fn alive_in_place_counts_as_landed_after_a_while() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = view(t0);
        v.dead = true;
        r.step(&v);
        v.dead = false;
        v.now = after(t0, 3.0);
        assert_eq!(r.step(&v), Action::Wait);
        assert_eq!(r.phase, Phase::Dead, "not moved: not yet landed");
        v.now = after(t0, 12.0);
        r.step(&v);
        assert_eq!(r.phase, Phase::Landed);
    }

    #[test]
    fn buffing_is_capped() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        assert_eq!(r.step(&v), Action::Buff);
        v.now = after(t0, 9.0 + 121.0);
        assert!(matches!(r.step(&v), Action::Travel(_)));
    }

    #[test]
    fn recovery_can_be_turned_off() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        v.recover = false;
        assert_eq!(
            r.step(&v),
            Action::Finish {
                trip: Some(far_off())
            }
        );
    }

    #[test]
    fn a_death_keeps_its_place() {
        let t0 = Instant::now();
        // Killed in the Holtburg Dungeon's armoredillo rooms: its cell and floor are kept.
        let mut r = Recovery::default();
        let mut v = view(t0);
        v.dead = true;
        v.place = Place {
            at: Vec3::new(220.8, 47_190.0, -6.0),
            cell: 0x01F6_0215,
        };
        r.step(&v);
        assert_eq!(r.death, Some(v.place));
        // Killed out in the open: the place there.
        let mut r = Recovery::default();
        let mut v = view(t0);
        v.dead = true;
        r.step(&v);
        assert_eq!(r.death, Some(v.place));
    }

    #[test]
    fn a_death_seen_at_the_lifestone_keeps_where_it_fell() {
        // Blargerton killed in Kivik Lir's gallery while the player steered: the death was seen
        // only at Holtburg's lifestone, recorded there, and the corpse never gone back for.
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let gallery = Place {
            at: Vec3::new(494.0, 22_808.0, 0.0),
            cell: 0x0277_0180,
        };
        r.alive_at = Some(gallery);
        let mut v = view(t0);
        v.dead = true;
        r.step(&v);
        assert_eq!(r.death, Some(gallery), "recorded where it was seen");
    }

    #[test]
    fn a_death_upstairs_is_walked_back_to_upstairs() {
        // Upstairs beside Archmage Cindrue, no corpse in view: the way back is that floor's cell.
        let mut c = crate::testkit::offline_client();
        let upstairs = Place {
            at: ac_world::landblock_origin(0xA9B4_011B) + Vec3::new(152.3, 132.5, 69.0),
            cell: 0xA9B4_011B,
        };
        c.autoplay.recovery.death = Some(upstairs);
        let goal = c.way_back(upstairs);
        assert_eq!(
            goal,
            Goal::At {
                place: upstairs,
                within: NEAR
            }
        );
    }

    #[test]
    fn nothing_dropped_means_no_walk_back() {
        let t0 = Instant::now();
        let kept = "You have retained all your items. You do not need to recover your corpse!";
        let resume = Action::Finish {
            trip: Some(far_off()),
        };
        // The server's word a moment after the death: done on landing.
        let mut r = Recovery::default();
        let v = die_and_land(&mut r, t0);
        r.heard(kept, after(t0, 2.0));
        assert_eq!(r.step(&v), resume);
        // Any other line changes nothing.
        let mut r = Recovery::default();
        let v = die_and_land(&mut r, t0);
        r.heard("Drudge Slinker splits you apart!", after(t0, 2.0));
        assert_eq!(r.step(&v), Action::Buff);
        // Heard while buffing: off the recovery then.
        let mut v = v;
        v.now = after(t0, 20.0);
        r.heard(kept, after(t0, 19.0));
        assert_eq!(r.step(&v), resume);
        // Said about a death a minute before, not this one.
        let mut r = Recovery::default();
        r.heard(kept, t0);
        let v = die_and_land(&mut r, after(t0, 60.0));
        assert_eq!(r.step(&v), Action::Buff);
    }

    #[test]
    fn a_long_way_back_never_gives_the_corpse_up() {
        // Blargerton, carried off by a portal 500 m short, left his corpse at ten minutes.
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        r.step(&v);
        r.buffs_done();
        v.now = after(t0, 10.0);
        assert!(matches!(r.step(&v), Action::Travel(_)));
        v.traveling = true;
        v.now = after(t0, 3600.0);
        assert_eq!(r.step(&v), Action::Wait);
        v.traveling = false;
        assert!(matches!(r.step(&v), Action::Travel(_)));
        assert!(r.active());
    }

    #[test]
    fn a_journey_back_put_down_is_set_off_again() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        r.step(&v);
        r.buffs_done();
        for k in 0..6 {
            v.traveling = false;
            v.now = after(t0, 10.0 + 4.0 * k as f32);
            assert!(matches!(r.step(&v), Action::Travel(_)), "round {k}");
            v.traveling = true;
            v.now = after(t0, 12.0 + 4.0 * k as f32);
            assert_eq!(r.step(&v), Action::Wait);
        }
        assert!(r.active(), "given up on a journey that was put down");
    }

    #[test]
    fn no_way_there_finishes() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        r.step(&v);
        r.buffs_done();
        v.now = after(t0, 10.0);
        assert!(matches!(r.step(&v), Action::Travel(_)));
        r.no_way();
        v.now = after(t0, 11.0);
        assert!(matches!(r.step(&v), Action::Finish { .. }));
    }

    #[test]
    fn a_corpse_that_is_gone_is_not_waited_for() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        r.step(&v);
        r.buffs_done();
        v.now = after(t0, 10.0);
        r.step(&v);
        // Arrived at the spot, nothing there.
        v.place = Place::on_map(Vec2::new(1002.0, 1001.0));
        v.now = after(t0, 30.0);
        assert_eq!(r.step(&v), Action::Wait);
        assert_eq!(r.phase, Phase::Looting);
        v.now = after(t0, 50.0);
        // Nothing to wield either: done, and the journey is handed back.
        assert!(matches!(r.step(&v), Action::Finish { trip: Some(_) }));
    }

    #[test]
    fn a_corpse_that_vanishes_once_opened_is_not_waited_for() {
        // What ACE does with a corpse that has nothing on it: it is
        // destroyed the moment it is opened.
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        r.step(&v);
        r.buffs_done();
        v.now = after(t0, 10.0);
        v.place = Place::on_map(Vec2::new(1002.0, 1001.0));
        v.corpse = Some((0xC000_0001, 3.0));
        assert_eq!(r.step(&v), Action::Open(0xC000_0001));
        v.corpse = None;
        v.now = after(t0, 11.0);
        assert_eq!(r.step(&v), Action::Wait);
        v.now = after(t0, 14.0);
        assert!(matches!(r.step(&v), Action::Finish { .. }));
    }

    #[test]
    fn a_second_death_over_the_corpse_still_goes_back_for_it() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        r.step(&v);
        r.buffs_done();
        v.now = after(t0, 10.0);
        r.step(&v);
        // Killed again on the way.
        v.dead = true;
        v.place = Place::on_map(Vec2::new(1010.0, 1005.0));
        v.now = after(t0, 40.0);
        assert_eq!(r.step(&v), Action::Wait);
        assert_eq!(r.phase, Phase::Dead);
        assert_eq!(r.deaths, 2);
        v.dead = false;
        v.place = Place::on_map(Vec2::new(1400.0, 1300.0));
        v.now = after(t0, 45.0);
        r.step(&v);
        assert_eq!(r.phase, Phase::Landed);
        // Both corpses lie at the spot, and everything on them comes back.
        v.now = after(t0, 50.0);
        let a = r.step(&v);
        r.buffs_done();
        v.now = after(t0, 51.0);
        let b = r.step(&v);
        assert!(
            matches!(b, Action::Travel(_)),
            "gone back for, however many deaths: {a:?} then {b:?} in {:?}",
            r.phase
        );
    }

    #[test]
    fn a_corpse_seen_on_the_way_is_gone_to() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        r.step(&v);
        r.buffs_done();
        v.now = after(t0, 10.0);
        r.step(&v);
        v.traveling = true;
        // In view but too far to open: keep walking.
        v.corpse = Some((0xC000_0001, 40.0));
        v.now = after(t0, 20.0);
        assert_eq!(r.step(&v), Action::Wait);
        assert_eq!(r.phase, Phase::Returning);
        // Near enough: open it, journey or no journey.
        v.corpse = Some((0xC000_0001, 15.0));
        v.now = after(t0, 25.0);
        assert_eq!(r.step(&v), Action::Open(0xC000_0001));
    }

    #[test]
    fn a_corpse_on_another_floor_is_walked_to() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        r.step(&v);
        r.buffs_done();
        // Back over the spot on the flat, the corpse a floor away.
        v.place = Place::on_map(Vec2::new(1000.0, 1000.0));
        v.corpse = Some((0xC000_0001, 25.0));
        v.now = after(t0, 20.0);
        assert_eq!(
            r.step(&v),
            Action::Travel(Place::on_map(Vec2::new(1000.0, 1000.0)))
        );
        assert_eq!(r.phase, Phase::Returning);
    }

    #[test]
    fn a_death_spot_a_floor_up_is_not_arrived_at_from_under_it() {
        // Under the spot on the flat, a storey below it and no corpse in view: walked back up.
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        let up = Place::on_map(Vec2::new(1000.0, 1000.0));
        r.death = Some(Place {
            at: up.at + Vec3::new(0.0, 0.0, 6.0),
            ..up
        });
        r.step(&v);
        r.buffs_done();
        v.place = up;
        v.now = after(t0, 20.0);
        assert!(matches!(r.step(&v), Action::Travel(_)));
        assert_eq!(r.phase, Phase::Returning);
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_corpse_is_walked_to_before_it_is_opened() {
        // Back at the spot, its own corpse 8 m off on the Holtburg field: opened only from within
        // the use radius, after the slot's walk there.
        let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
        c.world.player_guid = Some(crate::testkit::ME);
        c.world.stats.name = "Bryn".into();
        c.autoplay.config.enabled = true;
        let me = c.my_position().expect("standing");
        let at = me + Vec3::new(8.0, 0.0, 0.0);
        let body = 0xC000_0001;
        let mut o = crate::testkit::corpse(body, "Corpse of Bryn");
        o.position = crate::testkit::placed(0xA9B4_0019, at);
        c.world.objects.insert(body, o);
        let t0 = Instant::now();
        let r = &mut c.autoplay.recovery;
        r.phase = Phase::Returning;
        r.since = t0;
        r.death = Some(Place {
            at,
            cell: 0xA9B4_0019,
        });
        let dt = 0.05;
        for frame in 0..(10.0 / dt) as u32 {
            let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
            c.tick_autoplay(now);
            if c.last_used == Some(body) {
                let me = c.my_position().unwrap();
                assert!(
                    me.distance(at) <= CORPSE_REACH,
                    "opened from {:.1} m",
                    me.distance(at)
                );
                assert!(frame > 0, "opened before any walk");
                return;
            }
            c.tick_player(crate::player::Input::default(), dt, now);
        }
        panic!("never opened: {}", c.autoplay.status);
    }

    #[test]
    fn the_nearest_body_not_rotted_is_one_on_the_landblock_stood_on_first() {
        let here = Place::on_map(Vec2::new(1000.0, 1000.0));
        let body = |at: Vec2, rots: u64| {
            let p = Place::on_map(at);
            Body {
                at: p.at.into(),
                cell: p.cell,
                rots,
            }
        };
        let r = Recovery {
            bodies: vec![
                body(Vec2::new(1001.0, 1000.0), 5),
                body(Vec2::new(1150.0, 1000.0), 500),
                body(Vec2::new(1030.0, 1000.0), 500),
            ],
            ..Recovery::default()
        };
        let got = r.nearest_body(here, 100).map(|p| p.at.truncate());
        assert_eq!(
            got,
            Some(Vec2::new(1030.0, 1000.0)),
            "the rotted one, or the far"
        );
        // Two at one spot, a pace apart and one 80 m over the other: the same one named from
        // any height (live, named in turn as it flew, his journey planned afresh each time).
        let mut r = Recovery::default();
        for (x, z) in [(1000.7, 5.0), (1000.2, 86.0)] {
            let mut b = body(Vec2::new(x, 1000.0), 500);
            b.at[2] = z;
            r.bodies.push(b);
        }
        let from = |x: f32, z: f32| {
            let mut p = Place::on_map(Vec2::new(x, 1000.0));
            p.at.z = z;
            r.nearest_body(p, 100).map(|p| p.at.z)
        };
        let named = [from(1000.0, 0.0), from(1000.4, 130.0), from(1000.0, 86.0)];
        assert_eq!(named, [Some(5.0); 3]);
    }

    #[test]
    fn the_body_its_escort_let_it_down_for_is_the_one_gone_for() {
        // Squad D, live: let down for its oldest body, it took the nearest, 80 m over that one
        // where it died hovering; its errand no longer his, it was held, and began again each tick.
        let t0 = Instant::now();
        let mut v = view(t0);
        v.place.at.z = 160.0;
        let (x, y) = (v.place.at.x, v.place.at.y);
        let body = |x: f32, z: f32| Body {
            at: [x, y, z],
            cell: v.place.cell,
            rots: v.wall + 1000,
        };
        let mut r = Recovery {
            bodies: vec![body(x + 300.0, 5.0), body(x, 85.0)],
            ..Recovery::default()
        };
        v.sent_to = Some(r.bodies[0].place());
        assert_eq!(r.step(&v), Action::Buff);
        assert_eq!(r.death, Some(r.bodies[0].place()), "the nearest was taken");
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_way_back_into_a_dungeon_held_sets_off_after() {
        // Blargerton died in Matron Hive East and stood 10 min at the Holtburg lifestone "going
        // back for the corpse": the visit to its portal began held, and nothing ticked it again.
        let t0 = Instant::now();
        let (mut c, _) = crate::testkit::a_caster_with_a_buff_due(t0);
        c.world.stats.name = "Blargerton".into();
        c.autoplay.config.enabled = true;
        let death = Place {
            at: Vec3::new(18764.0, 13315.0, -18.6),
            cell: 0x6146_0284,
        };
        let me = c.my_position().unwrap();
        let cell = c.player.as_ref().unwrap().cell;
        let portal = super::way_into(death, cell, me).expect("a way in");
        c.autoplay.running = Some("recover");
        assert!(c.visit_portal(portal));
        assert!(!c.traveling(), "held for the buff");
        c.autoplay.running = None;
        c.autoplay.config.buffs.spells.clear();
        let r = &mut c.autoplay.recovery;
        r.phase = Phase::Returning;
        r.since = t0;
        r.buffs_done = true;
        r.death = Some(death);
        for frame in 1..40u64 {
            let now = t0 + Duration::from_millis(frame * 50);
            c.tick_autoplay(now);
            c.tick_player(crate::player::Input::default(), 0.05, now);
            c.pathfinder.settle(Duration::from_secs(5));
        }
        assert!(
            c.traveling(),
            "still at the lifestone: {}",
            c.autoplay.status
        );
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_body_in_the_dungeon_he_is_tied_to_is_recalled_to() {
        // Live 2026-12-26: dead in the Bore he is tied to, he took the Caul recall, a portal and a
        // 5 km walk to its door, and a portal on the way cost him the corpse.
        let t0 = Instant::now();
        let (mut c, spells) = crate::testkit::a_caster_knowing(t0, &["Primary Portal Recall"]);
        c.world.stats.name = "Blargerton".into();
        c.autoplay.config.enabled = true;
        c.autoplay.config.buffs.spells.clear();
        let kind = ac_world::recalls::position_type::LINKED_PORTAL_ONE;
        let tied = ac_world::object::Position::new_flat(0x0291_0352, Vec3::new(210.0, -120.0, 6.0));
        c.world.stats.set_recall_position(kind, tied);
        let r = &mut c.autoplay.recovery;
        r.phase = Phase::Returning;
        r.since = t0;
        r.buffs_done = true;
        r.death = Some(Place {
            at: Vec3::new(599.0, 27531.0, -12.0),
            cell: 0x0291_02F2,
        });
        c.autoplay.running = Some("recover");
        for i in 0..40 {
            c.autoplay_recover(t0 + Duration::from_millis(50 * i));
            c.pathfinder.settle(Duration::from_secs(5));
        }
        let first = c.travel_trip().map(|t| t.steps[0].clone());
        assert!(
            matches!(first, Some(ac_world::trip::Step::Recall { spell, .. }) if spell == spells[0]),
            "{first:?} visiting {:?}",
            c.visiting()
        );
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_recovery_over_leaves_no_visit_to_the_dungeon_door() {
        // Live 2026-12-26: the corpse given up on, its visit to the Bore's door stayed open, and
        // as another row's visit it held the walk back to the area for 20 minutes.
        let t0 = Instant::now();
        let (mut c, _) = crate::testkit::a_caster_with_a_buff_due(t0);
        c.world.stats.name = "Blargerton".into();
        c.autoplay.config.enabled = true;
        c.autoplay.config.buffs.spells.clear();
        let death = Place {
            at: Vec3::new(18764.0, 13315.0, -18.6),
            cell: 0x6146_0284,
        };
        let me = c.my_position().unwrap();
        let cell = c.player.as_ref().unwrap().cell;
        let portal = super::way_into(death, cell, me).expect("a way in");
        c.autoplay.running = Some("recover");
        assert!(c.visit_portal(portal));
        let r = &mut c.autoplay.recovery;
        r.phase = Phase::Returning;
        r.since = t0;
        r.buffs_done = true;
        r.death = Some(death);
        r.no_way();
        c.autoplay_recover(t0 + Duration::from_secs(1));
        assert!(!c.autoplay.recovery.active());
        assert_eq!(c.visiting(), None, "the visit outlived its recovery");
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_death_seen_after_the_lifestone_teleport_is_gone_back_to() {
        // The whole client: the body stood alive by the spot, died there, and the server had it
        // at the lifestone before autoplay looked (the player steering, autoplay paused).
        let t0 = Instant::now();
        let fell = glam::Vec3::new(84.0, 84.0, 94.0);
        let mut c = crate::testkit::standing_at(0xA9B4_0019, fell);
        c.world.player_guid = Some(crate::testkit::ME);
        c.world.stats.name = "Blargerton".into();
        c.world.stats.attributes[1].base = 100;
        c.world.stats.vitals[0].current = 50;
        c.tick_player(crate::player::Input::default(), 0.05, t0);
        let spot = c.my_position().unwrap();
        c.world.stats.vitals[0].current = 0;
        c.tick_player(crate::player::Input::default(), 0.05, t0);
        crate::testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(30.0, 30.0, 94.0));
        assert!(c.my_position().unwrap().distance(spot) > 50.0);
        c.autoplay_recover(t0);
        let death = c.autoplay.recovery.death.expect("no death noted");
        assert!(
            death.at.distance(spot) < 1.0,
            "the death put at {:?}, not where it fell",
            death.at
        );
    }

    #[test]
    fn every_body_is_gone_back_for_in_turn() {
        // Killed at the spot, then again far off on the way back: both bodies are kept, the
        // newer gone back for first, then the older.
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        r.step(&v);
        r.buffs_done();
        v.dead = true;
        v.place = Place::on_map(Vec2::new(3000.0, 3000.0));
        v.now = after(t0, 20.0);
        r.step(&v);
        assert_eq!(r.bodies.len(), 2);
        v.dead = false;
        v.place = Place::on_map(Vec2::new(1400.0, 1300.0));
        v.now = after(t0, 25.0);
        r.step(&v);
        v.now = after(t0, 30.0);
        r.step(&v);
        r.buffs_done();
        v.now = after(t0, 31.0);
        let far = Place::on_map(Vec2::new(3000.0, 3000.0));
        assert_eq!(r.step(&v), Action::Travel(far));
        // There, nothing in view: that spot is done with, the other still out.
        v.place = far;
        v.now = after(t0, 40.0);
        r.step(&v);
        v.now = after(t0, 60.0);
        assert!(matches!(r.step(&v), Action::Finish { .. }));
        assert_eq!(r.bodies.len(), 1);
        assert!(r.bodies_changed, "written out");
        // Straight on to the older one, buffs first.
        v.now = after(t0, 61.0);
        assert_eq!(r.step(&v), Action::Buff);
        r.buffs_done();
        v.now = after(t0, 62.0);
        let first = Place::on_map(Vec2::new(1000.0, 1000.0));
        assert_eq!(r.step(&v), Action::Travel(first));
    }

    #[test]
    fn a_rotted_body_is_not_gone_back_for() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let v = view(t0);
        r.bodies.push(Body {
            at: [1000.0, 1000.0, 0.0],
            cell: 0,
            rots: v.wall,
        });
        assert_eq!(r.step(&v), Action::Nothing);
        assert!(r.bodies.is_empty());
    }

    #[test]
    fn a_death_that_dropped_nothing_leaves_no_body() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let v = die_and_land(&mut r, t0);
        r.heard(
            "You have retained all your items. You do not need to recover your corpse!",
            t0,
        );
        assert!(matches!(r.step(&v), Action::Finish { .. }));
        assert!(r.bodies.is_empty());
    }

    #[test]
    fn the_death_limit_logs_off_at_the_lifestone() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = view(t0);
        v.death_limit = Some((3, Duration::from_secs(3600)));
        for n in 0..3u32 {
            let at = after(t0, n as f32 * 100.0);
            v.dead = true;
            v.place = Place::on_map(Vec2::new(1000.0, 1000.0));
            v.now = at;
            r.step(&v);
            v.dead = false;
            v.place = Place::on_map(Vec2::new(1400.0, 1300.0));
            v.now = at + Duration::from_secs(5);
            r.step(&v);
            v.now = at + Duration::from_secs(9);
            let act = r.step(&v);
            if n < 2 {
                assert_eq!(act, Action::Buff, "death {}", n + 1);
            } else {
                assert_eq!(act, Action::LogOff { deaths: 3 });
            }
        }
        assert_eq!(r.bodies.len(), 3, "kept for next time");
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_buff_down_is_asked_about_only_while_the_buffs_go_back() {
        // Asked every tick of every character it was a third of a frame (the wanted list twice).
        let mut c = crate::testkit::standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
        c.autoplay.config.buffs.spells = vec!["Strength Self I".into()];
        let now = Instant::now();
        assert!(c.buff_down(now).is_some(), "a buff is down");
        assert!(
            !c.recovery_view(now).expect("a view").unbuffed,
            "asked at rest"
        );
        c.autoplay.recovery.phase = Phase::Rebuff;
        assert!(c.recovery_view(now).expect("a view").unbuffed);
    }

    #[test]
    fn never_left_with_a_buff_down() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut v = die_and_land(&mut r, t0);
        v.unbuffed = true;
        r.step(&v);
        r.buffs_done();
        v.now = after(t0, 9.0) + REBUFF_CAP;
        assert_eq!(r.step(&v), Action::Buff, "a buff still down");
        v.unbuffed = false;
        v.now += Duration::from_secs(1);
        assert!(matches!(r.step(&v), Action::Travel(_)));
    }

    #[test]
    fn labels_read() {
        assert_eq!(Phase::Returning.label(), "going back for the corpse");
        assert_eq!(Phase::default(), Phase::None);
    }

    #[test]
    fn a_body_in_another_dungeon_is_gone_back_for_by_its_portal() {
        // Blargerton's 18 bodies in Matron Hive East were asked of the journey planner from
        // 0x2F43, which plans to no dungeon cell: its "no way" let all 18 go at once.
        let body = Place {
            at: Vec3::new(18679.2, 13323.7, -18.0),
            cell: 0x6146_01EA,
        };
        let outside = Vec3::new(9085.0, 12945.0, 1.0);
        let portal = super::way_into(body, 0x2F43_0014, outside).expect("a way in");
        assert_eq!(portal.to_cell >> 16, 0x6146, "{}", portal.name);
        let inside = Vec3::new(18764.0, 13257.0, 0.0);
        assert!(
            super::way_into(body, 0x6146_036E, inside).is_none(),
            "already in it"
        );
        let field = Place {
            at: Vec3::new(9000.0, 12900.0, 0.0),
            cell: 0x2F43_0014,
        };
        assert!(
            super::way_into(field, 0xCC41_003A, outside).is_none(),
            "on the surface"
        );
    }
}
