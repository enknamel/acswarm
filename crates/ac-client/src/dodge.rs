//! Getting out of a projectile's way.
//!
//! A war spell is not a hit roll: the server makes a projectile
//! (`SpellProjectile` in ACE), aims it at where the target stands and
//! flies it there with its physics, and the damage is done when it
//! collides with the target's capsule. Arrows, bolts and thrown weapons
//! are launched the same way (`Creature_Missile`), as the ammunition
//! itself. The client is told once, on the projectile's creation, where
//! it is and how fast it moves, and hears nothing more until it lands;
//! the projectile's whole path is that one line, or that one arc when
//! the `Gravity` physics bit says it falls. So a character that steps a
//! couple of metres sideways before the bolt arrives is simply not hit,
//! and does not have to run from a caster the way it would from a
//! swordsman.
//!
//! The spell shapes all come down to single projectiles on the wire:
//!
//! - a **bolt** or **streak** is one object flying a straight line at
//!   the target (a streak is only faster and lower);
//! - an **arc** is lobbed: it carries the `Gravity` bit and its path is
//!   ballistic, which changes where it is at any moment but not the
//!   ground track, so the sidestep is the same;
//! - a **blast** or **volley** is a fan of objects, a **wall** a row of
//!   them side by side, a **ring** one from the caster in every
//!   direction: each arrives as its own object with its own velocity,
//!   and only the ones whose lines pass through us are threats;
//! - a **strike** starts beside the target and flies at it;
//! - an **arrow** or **thrown weapon** flies like a bolt, under gravity.
//!
//! Each tick `Client::autoplay_dodge` looks at every missile in view,
//! works out where it is now from where it started and how long ago,
//! and asks [`threat`] whether it will pass within [`MISS_BY`] of us in
//! the next [`HORIZON`]. For the soonest one it measures the room to
//! either side of the projectile's path with the walker's own
//! collision, picks a side with [`sidestep`], and hands the step to
//! `Client::tick_player` as `dodge_to`, which outranks every other
//! movement goal until the step is done. It takes the legs only: the
//! tick is left to the rest, so a cast goes on while the step is taken.
//!
//! Our own projectiles start beside us and fly away, so they never
//! come toward us and are never dodged. A fellow's are another matter:
//! nine characters standing a metre apart and shooting the same
//! creature put bolts across each other all afternoon, and a fifth of
//! one run's dodges were for a teammate's spell.
//!
//! Those are never dodged. A summoned creature fires nothing: none of ACE's 259 CombatPet
//! weenies has a spellbook, so a bolt beside our pet is the monster's it bites. A fellow's bolt
//! cannot hurt us -- ACE refuses the damage in `Player.CheckPKStatusVsTarget`, where a non-PK
//! on either side ends it -- though standing in its line destroys it (`SpellProjectile.
//! OnCollideObject` calls `ProjectileImpact` before it asks about PK). A step for it took the
//! legs from a cast or a swing. So [`can_hurt_us`] is read at intake and only what can hurt us is dodged.
//!
//! A projectile is dodged whether or not it could reach us: the wire
//! names its weenie, not its spell, and the DAT spell table carries no
//! projectile class, so a bolt cannot be tied to its spell's range;
//! the server lets one fly until it hits something or times out.
//!
//! The second half of this module is the other side of range: how far
//! our own attacks reach, and closing in before one is thrown.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use ac_nav::routing::Planned;
use ac_nav::steering::REPLAN_DISTANCE;
use ac_world::Place;
use glam::{Vec2, Vec3};

use crate::aim::{self, Shot};
use crate::autoplay::Doing;
use crate::did::Did;
use crate::{Client, Goal};

pub mod rings;

/// A projectile arriving later than this is left for a later tick: it
/// may yet be for someone else, and there is time.
pub const HORIZON: f32 = 1.5;
/// How far a sidestep goes at most. A bolt has to miss the capsule by
/// its own radius and ours, about a metre; a bit over twice that leaves
/// room for a late start.
pub const STEP: f32 = 2.5;
/// A side with less room than this is not stepped toward.
pub const LEAST_ROOM: f32 = 1.0;
/// How far out the room on each side is measured.
pub const LOOK: f32 = 3.0;
/// How long a sidestep is given before the other goals get the legs
/// back.
pub const LASTS: Duration = Duration::from_millis(600);
/// Close enough to the sidestep's end to call it done.
pub const STOP: f32 = 0.3;
/// How far a projectile's path has to pass from us to count as a miss:
/// our capsule's radius (0.4), the projectile's (up to 0.5), and a
/// margin for the server's view of where we stand.
pub const MISS_BY: f32 = 1.2;
/// The server's gravity (ACE `PhysicsGlobals.Gravity`), metres a
/// second squared, for things carrying the `Gravity` bit.
pub const GRAVITY: f32 = -9.8;
/// A creature this close to where a projectile started is taken to
/// have cast it.
const CASTER_WITHIN: f32 = 3.0;

/// A projectile in flight, as first seen.
#[derive(Debug, Clone, Copy)]
pub struct Track {
    /// Where it was when it appeared.
    pub origin: Vec3,
    /// Metres a second, world axes.
    pub velocity: Vec3,
    /// Downward acceleration: [`GRAVITY`] for an arc or an arrow, 0
    /// for a bolt.
    pub gravity: f32,
    /// When it appeared.
    pub seen: Instant,
    /// Who it looks to have come from (see `Client::fired_by`): a
    /// guess from where it appeared, not the wire's word.
    pub from: Option<u32>,
    /// Whether it could hurt this character if it landed (see
    /// [`can_hurt_us`]), read once when it appeared. A fellow's spell
    /// cannot, and is worth a great deal less of the character's time.
    pub can_hurt: bool,
    /// A sidestep was taken for it: one is enough.
    pub dodged: bool,
}

/// Whether a projectile from a creature whose description flags are
/// `caster` can hurt a character whose flags are `mine` (both
/// `ac_world::object_desc_flags`).
///
/// A monster's can. Another player's cannot, unless both sides are
/// player killers: ACE's `Player.CheckPKStatusVsTarget` refuses the
/// damage the moment either side is a non-PK, and the fellowship a
/// character hunts with is nine non-PKs shooting past each other.
///
/// Free is the exception, and it runs the other way: ACE short-circuits
/// to "allowed" the moment *either* side is Free
/// (`Player_Combat.CheckPKStatusVsTarget`, which returns no error at
/// all for it), so a Free player's spell lands on an ordinary character
/// for full damage. Either side carrying that bit is a threat.
///
/// Read the other way round when there is any doubt. The caster is a
/// guess (see `Client::fired_by`), and the two PK statuses the server
/// keeps are finer than these bits -- a PK and a PK Lite cannot touch
/// each other either -- so anything that looks at all like a threat is
/// taken for one and dodged as it always was.
pub fn can_hurt_us(caster: u32, mine: u32) -> bool {
    use ac_world::object_desc_flags as flags;
    if caster & flags::PLAYER == 0 {
        return true;
    }
    if (caster | mine) & flags::FREE_PK_STATUS != 0 {
        return true;
    }
    let pk = |f: u32| f & (flags::PLAYER_KILLER | flags::PK_LITE_STATUS) != 0;
    pk(caster) && pk(mine)
}

impl Track {
    /// Where the projectile is now.
    pub fn at(&self, now: Instant) -> Vec3 {
        let t = now.duration_since(self.seen).as_secs_f32();
        self.origin + self.velocity * t + Vec3::new(0.0, 0.0, 0.5 * self.gravity * t * t)
    }
}

/// The dodging rules' state.
#[derive(Debug, Default)]
pub struct State {
    /// Missiles in view, by guid.
    pub tracks: HashMap<u32, Track>,
    /// The target being closed on for an attack (see `Client::autoplay_approach`), whose walk
    /// is ours to end.
    pub approaching: Option<u32>,
    /// Where to shoot the target from when the shot does not clear from where the character
    /// stands: the target, where it stood when chosen, and the spot (`None`: none found).
    pub vantage: Option<(u32, Vec3, Option<Place>)>,
    /// Spots to shoot a target from whose walk the slot refused, by target: not chosen again.
    pub vantage_refused: Vec<(u32, Vec3)>,
    /// How fast this character's own spells have been seen to fly, by
    /// spell: an arc's height depends on it (see `crate::aim`).
    pub shot_speeds: HashMap<u32, f32>,
    /// The attack spell last cast, when, and the missiles already in the
    /// air then, until its own projectile is seen.
    pub fired: Option<(u32, Instant, Vec<u32>)>,
    /// What the attack spell last cast was thrown at, and where it stood then.
    pub fired_at: Option<(u32, Vec3)>,
    /// Our own projectiles in flight, by guid, until they land (see `Client::land_own_shots`).
    pub own_shots: HashMap<u32, OwnShot>,
    /// The target's health when the attack spell last cast left.
    pub fired_health: Option<f32>,
    /// Where our shot test had the attack spell last cast strike first, metres out; `None` clear.
    pub fired_strike: Option<f32>,
    /// The last of our shots that burst as it left (see `Client::hear_burst`).
    pub burst: Option<Burst>,
    /// Where two of our shots burst as they left, and when: not cast from for a minute (`DUD_KEPT`).
    pub dud_spots: Vec<(Vec3, Instant)>,
    /// The target being waited for out of a doorway, since when, and where (see
    /// `Client::pull_from_doorway`).
    pub pulling: Option<(u32, Instant, Option<Place>)>,
    /// Each door Setup's box in its own frame (see `Client::doors_near`).
    pub door_boxes: HashMap<u32, Option<(Vec3, Vec3)>>,
    /// Ring casters seen starting a cast, by guid (see `Client::step_out_of_rings`).
    pub ring_casts: HashMap<u32, rings::RingCast>,
}

/// A projectile leaving this long after a cast is not taken for it.
const FIRED_WITHIN: Duration = Duration::from_secs(5);
/// Our projectile flies within this of the line to its target (cosine, about 35 degrees): the
/// server aims it there, and a lob only rises (`SpellProjectile`).
const AIMED_WITHIN: f32 = 0.82;
/// A shot of ours still in view this long has flown out of reach, not landed.
const SHOT_FLIES_FOR: Duration = Duration::from_secs(10);
/// A shot landing within this of its target's middle is taken to have hit it (metres).
const SHOT_ON_TARGET: f32 = 2.0;
/// A shot landing within this of the terrain's height struck the ground (metres).
const SHOT_ON_GROUND: f32 = 0.5;

/// A second shot bursting within this of where the first did is from the same spot (metres).
const DUD_SPOT: f32 = 1.0;
/// A place to cast from keeps this far from a dud spot (metres): a step of 1.2 m launched (live).
const DUD_CLEAR: f32 = 1.5;
/// How long a dud spot is kept.
const DUD_KEPT: Duration = Duration::from_secs(60);
/// A burst pairs with the one before it only within this.
const BURST_PAIRED: Duration = Duration::from_secs(15);

/// One of our shots that burst as it left: where we stood, and at what, with its health then.
#[derive(Debug, Clone, Copy)]
pub struct Burst {
    pub stood: Vec3,
    pub target: Option<u32>,
    pub health: Option<f32>,
    pub when: Instant,
}

/// One of our own projectiles, from when it left to when it lands.
#[derive(Debug, Clone)]
pub struct OwnShot {
    pub spell: u32,
    pub track: Track,
    /// What it was thrown at, and where that stood when it was.
    pub target: Option<(u32, Vec3)>,
    /// Where our shot test had it strike first, metres out; `None` clear.
    pub strike: Option<f32>,
}

/// Our shot test's word on a shot, for the notes: clear, or where it strikes first.
fn predicted(strike: Option<f32>) -> String {
    match strike {
        None => "predicted clear".to_string(),
        Some(d) => format!("predicted to strike {d:.1} m out"),
    }
}

// ---- Reach: how far our own attacks go ---------------------------------
//
// The server refuses an attack from too far off (`MissileOutOfRange`)
// and nothing happens, so the fight rules close in first. The limits
// are the server's (ACE):
//
// - a spell reaches `BaseRangeConstant + skill * BaseRangeMod` metres,
//   capped at the outdoor radar range, with `skill` the school's
//   trained level (initial level plus ranks: no attribute formula and
//   no buffs, as the original client's `DetermineSpellRange` had it)
//   (`Player_Magic.VerifySpellRange`);
// - a bow, crossbow or thrown weapon reaches `MaximumVelocity^2 /
//   9.8` metres, capped at 85 yards (`Creature_Missile
//   .GetMaxMissileRange`), the velocity being the launcher's own
//   property with a default when it has none;
// - a melee swing needs the target within `MeleeDistance`, or within
//   `StickyDistance` and in sight, failing which the server walks us
//   there itself (`Player_Melee`): nothing for the rules to do.

/// Furthest any spell reaches (ACE `MaxRadarRange_Outdoors`).
pub const MAX_SPELL_RANGE: f32 = 75.0;
/// Furthest any missile flies, 85 yards (ACE `MissileRangeCap`).
pub const MAX_MISSILE_RANGE: f32 = 85.0 / 1.094;
/// The launch speed assumed for a launcher without one of its own
/// (ACE `DefaultMaxVelocity`).
pub const DEFAULT_MAX_VELOCITY: f32 = 20.0;
/// Appraisal float property carrying a launcher's launch speed (ACE
/// `PropertyFloat.MaximumVelocity`).
pub const MAXIMUM_VELOCITY: u32 = 26;
/// A swing lands within this (ACE `MeleeDistance`).
pub const MELEE_REACH: f32 = 0.6;
/// Or within this when the target is in sight (ACE `StickyDistance`).
pub const STICKY_REACH: f32 = 4.0;
/// An attack goes out only from within this fraction of its reach,
/// so a target edging away does not put the next one out of range.
pub const WITHIN: f32 = 0.85;
/// Without a line of sight the walk goes for the target itself, stopping
/// this close: round the corner it will be in sight long before that.
const NO_SIGHT_STOP: f32 = 2.5;
/// Standing places near a target tried for a clear shot, nearest the character first.
const VANTAGE_LOOKS: usize = 48;
/// Of those with a clear shot, how many are asked for a path before giving up.
const VANTAGE_WALKS: usize = 4;
/// A target that has moved this far (metres) since its vantage was chosen gets a new one.
const VANTAGE_MOVED: f32 = 2.0;
/// Close enough to a vantage spot (metres) to be shooting from it.
const AT_VANTAGE: f32 = 0.3;

/// How far a spell with `base_constant` and `base_mod` reaches for a
/// caster whose school skill (trained level, no buffs) is `skill`.
pub fn spell_range(base_constant: f32, base_mod: f32, skill: u32) -> f32 {
    (base_constant + skill as f32 * base_mod).min(MAX_SPELL_RANGE)
}

/// How far a launcher with launch speed `max_velocity` shoots.
pub fn missile_range(max_velocity: f32) -> f32 {
    (max_velocity * max_velocity * 0.102_040_82).min(MAX_MISSILE_RANGE)
}

/// The kinds of attack, for [`Client::attack_range`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum How {
    /// Casting this spell.
    Spell(u32),
    /// Shooting or throwing with the wielded launcher.
    Missile,
    /// Swinging.
    Melee,
}

impl Client {
    /// How far the attack `how` reaches from where we stand, by the
    /// server's rules (see the notes above): the spell's range at our
    /// trained skill, the wielded launcher's range (the default speed
    /// when it has not been appraised), or a swing's sticky reach.
    pub fn attack_range(&self, how: How) -> f32 {
        match how {
            How::Spell(id) => {
                let table = self.assets.spell_table().ok();
                let Some(sp) = table.as_ref().and_then(|t| t.get(id)) else {
                    return MAX_SPELL_RANGE;
                };
                let skill = Client::school_skill(sp.school)
                    .and_then(|s| self.world.stats.skill(s))
                    .map_or(0, |s| s.init_level + s.ranks as u32);
                spell_range(sp.base_range_constant, sp.base_range_mod, skill)
            }
            How::Missile => missile_range(self.launcher_speed()),
            How::Melee => STICKY_REACH,
        }
    }

    /// The wielded launcher's launch speed, the default when it has not
    /// been appraised.
    fn launcher_speed(&self) -> f32 {
        self.wielded_missile_weapon()
            .and_then(|g| self.appraisals.get(&g))
            .and_then(|a| a.float(MAXIMUM_VELOCITY))
            .map_or(DEFAULT_MAX_VELOCITY, |v| v as f32)
    }

    /// How the attack `how` flies (see `crate::aim`). A spell is an arc
    /// when the table says its projectile does not track and it is named
    /// one; every other spell, and a swing's line, flies straight.
    pub fn shot_for(&self, how: How) -> Shot {
        match how {
            How::Missile => Shot::Missile {
                speed: self.launcher_speed(),
            },
            How::Spell(id) => {
                let table = self.assets.spell_table().ok();
                let arc = table.as_ref().and_then(|t| t.get(id)).is_some_and(|sp| {
                    sp.bitfield & ac_formats::spell_table::flags::NON_TRACKING_PROJECTILE != 0
                        && sp.name.split_whitespace().any(|w| w == "Arc")
                });
                if arc {
                    Shot::Arc {
                        speed: self
                            .dodge
                            .shot_speeds
                            .get(&id)
                            .copied()
                            .unwrap_or(aim::ARC_SPEED),
                    }
                } else {
                    Shot::Bolt
                }
            }
            How::Melee => Shot::Bolt,
        }
    }

    /// Whether spell `id` is thrown as a projectile (see [`aim::flies`]);
    /// one the table does not have is taken to be.
    pub fn spell_flies(&self, id: u32) -> bool {
        self.assets
            .spell_table()
            .ok()
            .and_then(|t| t.get(id).map(|sp| aim::flies(sp.meta_spell_type)))
            .unwrap_or(true)
    }

    /// The shape of object `guid` standing at `feet`: its Setup's height
    /// and radius at its scale, a person's when that is not known.
    pub(crate) fn body_of(&self, guid: u32, feet: Vec3) -> aim::Body {
        let (height, radius) = self
            .world
            .objects
            .get(&guid)
            .and_then(|o| {
                let s = self.assets.setup(o.setup_id).ok()?;
                Some((s.height * o.scale, s.radius * o.scale))
            })
            .unwrap_or((0.0, 0.0));
        aim::Body::new(feet, height, radius)
    }

    /// Whether the attack `how`, thrown from where this character stands,
    /// gets to `target` without striking a wall or the ground on the way
    /// (see `crate::aim`). With nothing to go on it is taken to.
    pub(crate) fn shot_clears(&mut self, target: u32, how: How) -> bool {
        let Some(me) = self.my_position() else {
            return true;
        };
        let Some(at) = self.world.objects.get(&target).and_then(|o| o.world_pos()) else {
            return true;
        };
        let mine = self.world.player().map_or(0, |o| o.guid);
        let (from, to) = (self.body_of(mine, me), self.body_of(target, at));
        let Some(path) = aim::flight(self.shot_for(how), from, to) else {
            return false;
        };
        self.shot_flies(&path, how)
    }

    /// Where our shot test has `spell`, thrown from here at `target`, strike first: metres out
    /// from the caster's middle, `None` when it flies clear.
    fn predicted_strike(&mut self, spell: u32, target: u32) -> Option<f32> {
        let me = self.my_position()?;
        let at = self
            .world
            .objects
            .get(&target)
            .and_then(|o| o.world_pos())?;
        let mine = self.world.player().map_or(0, |o| o.guid);
        let (from, to) = (self.body_of(mine, me), self.body_of(target, at));
        let path = aim::flight(self.shot_for(How::Spell(spell)), from, to)?;
        self.first_hit(&path).map(|p| p.distance(path[0]))
    }

    /// Whether the attack `how` flying along `path` is struck by nothing: the landblock, the
    /// ground, or for a spell or an arrow a doorway (see `crate::doorway`; a swing goes through).
    pub(crate) fn shot_flies(&mut self, path: &[Vec3], how: How) -> bool {
        let assets = self.assets.clone();
        let clear = self
            .player
            .as_mut()
            .is_none_or(|pl| pl.flies_clear(&assets, path));
        clear && (matches!(how, How::Melee) || self.door_across(path).is_none())
    }

    /// Mark `at` a spot shots from do not land, for [`DUD_KEPT`]: the approach casts from another.
    pub(crate) fn mark_dud_spot(&mut self, at: Vec3, now: Instant) {
        self.dodge
            .dud_spots
            .retain(|(_, t)| now.duration_since(*t) < DUD_KEPT);
        self.dodge.dud_spots.push((at, now));
        self.dodge.vantage = None;
    }

    /// Whether `at` is a spot two of our shots burst at as they left (see `hear_burst`).
    pub(crate) fn is_dud_spot(&self, at: Vec3) -> bool {
        self.dodge
            .dud_spots
            .iter()
            .any(|(d, _)| d.distance(at) <= DUD_SPOT)
    }

    /// One of our shots, `spell` cast from `stood`, burst at `at` as it left. The second from the
    /// same spot at the same target, its health no lower than at the first cast, marks the spot:
    /// ACE had it strike something there (a point-blank hit looks the same on the wire, and hurts).
    fn hear_burst(&mut self, spell: u32, stood: Vec3, at: Vec3, now: Instant) {
        tracing::info!(
            "aim: {spell} burst as it left, {:.1} m out; {}",
            stood.distance(at),
            predicted(self.dodge.fired_strike.take()),
        );
        let target = self.dodge.fired_at.take().map(|(g, _)| g);
        let this = Burst {
            stood,
            target,
            health: self.dodge.fired_health.take(),
            when: now,
        };
        let Some(first) = self.dodge.burst.replace(this) else {
            return;
        };
        let health = target
            .and_then(|g| self.world.objects.get(&g))
            .and_then(|o| o.health);
        let unhurt = match (first.health, health) {
            (Some(was), Some(is)) => is >= was - 0.001,
            _ => true,
        };
        if first.target != target
            || first.stood.distance(stood) > DUD_SPOT
            || now.duration_since(first.when) > BURST_PAIRED
            || !unhurt
        {
            return;
        }
        self.dodge.burst = None;
        self.dodge.dud_spots.push((stood, now));
        self.dodge.vantage = None;
        let there = match self.first_hit(&[
            stood + Vec3::Z * aim::UNKNOWN_HEIGHT * aim::SPELL_HEIGHT,
            at,
        ]) {
            Some(_) => "our collision has something there",
            None => "nothing in our collision there",
        };
        let spell = self
            .assets
            .spell_table()
            .ok()
            .and_then(|t| t.get(spell).map(|s| s.name.clone()))
            .unwrap_or_else(|| format!("spell {spell}"));
        let o = ac_world::landblock_origin(crate::player::block_of(at));
        let line = format!(
            "shot: {spell} burst as it left, {:.1} m out at ({:.1}, {:.1}, {:.1}) in {:#06x}, twice, {} unhurt; {there}; casting from elsewhere",
            stood.distance(at),
            at.x - o.x,
            at.y - o.y,
            at.z,
            crate::player::block_of(at) >> 16,
            target.map_or_else(|| "the target".to_string(), |g| self.world.name_or_hex(g)),
        );
        tracing::info!("aim: {line}");
        self.events.push(crate::Event::Noted(line));
    }

    /// An attack spell has just been cast: its projectile, when it
    /// leaves, tells how fast that spell flies.
    pub(crate) fn note_fired(&mut self, spell: u32, target: u32, now: Instant) {
        let before = self
            .world
            .objects
            .values()
            .filter(|o| o.is_missile())
            .map(|o| o.guid)
            .collect();
        self.dodge.fired = Some((spell, now, before));
        self.dodge.fired_health = self.world.objects.get(&target).and_then(|o| o.health);
        self.dodge.fired_strike = self.predicted_strike(spell, target);
        if let (Some(me), Some(at)) = (
            self.my_position(),
            self.world.objects.get(&target).and_then(|o| o.world_pos()),
        ) {
            let o = ac_world::landblock_origin(crate::player::block_of(me));
            tracing::info!(
                "aim: {spell} at {} from ({:.1}, {:.1}, {:.1}) to ({:.1}, {:.1}, {:.1}), {:.1} m: {}",
                self.world.name_or_hex(target),
                me.x - o.x,
                me.y - o.y,
                me.z,
                at.x - o.x,
                at.y - o.y,
                at.z,
                me.distance(at),
                predicted(self.dodge.fired_strike),
            );
        }
        self.dodge.fired_at = self
            .world
            .objects
            .get(&target)
            .and_then(|o| o.world_pos())
            .map(|at| (target, at));
    }

    /// Read the speed of the spell last cast off the projectile that has
    /// just left this character: new since the cast, beside us, and
    /// moving away. The spell table does not say how fast a spell flies,
    /// and an arc's height depends on it.
    pub(crate) fn learn_shot_speeds(&mut self, now: Instant) {
        self.dodge
            .dud_spots
            .retain(|(_, when)| now.duration_since(*when) < DUD_KEPT);
        let Some((spell, at, before)) = self.dodge.fired.clone() else {
            return;
        };
        if now.duration_since(at) > FIRED_WITHIN {
            self.dodge.fired = None;
            return;
        }
        let Some(me) = self.my_position() else {
            return;
        };
        // Flying at what it was thrown at, too: a fellow shooting from the same huddle puts
        // missiles beside us moving away, and his arrow (24.9 m/s) was taken for our Frost Arc
        // (40 m/s), its speed and its landing both (test: a_fellows_arrow_is_not_taken_for_our_spell).
        let toward = self.dodge.fired_at.map(|(_, at)| at);
        let ours = self
            .world
            .objects
            .values()
            .filter(|o| o.is_missile() && o.parent.is_none() && !before.contains(&o.guid))
            .find_map(|o| {
                let p = o.world_pos()?;
                let flat = o.velocity.truncate();
                let aimed = toward.is_none_or(|at| {
                    let to = (at - p).truncate();
                    flat.dot(to) >= AIMED_WITHIN * flat.length() * to.length()
                });
                (p.distance(me) <= CASTER_WITHIN
                    && flat.length() > 0.5
                    && flat.dot((p - me).truncate()) > 0.0
                    && aimed)
                    .then(|| {
                        let falls = o.physics_state & ac_world::object::PHYSICS_STATE_GRAVITY != 0;
                        (o.guid, p, o.velocity, falls)
                    })
            });
        // Burst as it left: stopped and hidden beside us the moment the client first hears of it.
        let burst = ours.is_none().then(|| {
            self.world
                .objects
                .values()
                .filter(|o| o.is_missile() && o.parent.is_none() && !before.contains(&o.guid))
                .filter(|o| o.no_draw && o.velocity.length() < 0.5)
                .find_map(|o| o.world_pos().filter(|p| p.distance(me) <= CASTER_WITHIN))
        });
        if let Some(at) = burst.flatten() {
            self.dodge.fired = None;
            self.hear_burst(spell, me, at, now);
            return;
        }
        if let Some((guid, origin, velocity, falls)) = ours {
            self.dodge.burst = None;
            self.dodge.own_shots.insert(
                guid,
                OwnShot {
                    spell,
                    track: Track {
                        origin,
                        velocity,
                        gravity: if falls { GRAVITY } else { 0.0 },
                        seen: now,
                        from: None,
                        can_hurt: false,
                        dodged: false,
                    },
                    target: self.dodge.fired_at.take(),
                    strike: self.dodge.fired_strike.take(),
                },
            );
        }
        let speed = ours.map(|(_, _, v, _)| v.truncate().length());
        if let Some(speed) = speed {
            if self.dodge.shot_speeds.insert(spell, speed).is_none() {
                tracing::info!("aim: spell {spell} flies at {speed:.1} m/s");
            }
            self.dodge.fired = None;
        }
    }

    /// Where a projectile flying `path` first meets static collision or the ground: the shot test
    /// (`Player::flies_clear`) with the place, for saying what a shot struck.
    fn first_hit(&mut self, path: &[Vec3]) -> Option<Vec3> {
        let door = self.door_across(path).map(|(p, _)| p);
        let assets = self.assets.clone();
        let pl = self.player.as_mut()?;
        let worlds = pl.collision_along(&assets, path);
        for w in path.windows(2) {
            if let Some(d) = door.filter(|d| segment_holds(w[0], w[1], *d)) {
                return Some(d);
            }
            let (a, b) = (w[0], w[1]);
            let hit = worlds
                .iter()
                .filter_map(|c| c.world.segment_hit(a, b))
                .min_by(|x, y| x.total_cmp(y));
            if let Some(t) = hit {
                return Some(a + (b - a) * t);
            }
            if pl
                .terrain_height(b.x, b.y)
                .is_some_and(|z| b.z < z - crate::aim::GROUND_GRAZE)
            {
                return Some(b);
            }
        }
        None
    }

    /// Say where each of our own projectiles landed, the tick it is gone from view: how far out,
    /// how far from what it was thrown at, and whether our collision has what it struck. Arcs
    /// were seen striking something just in front of the caster that the shot test let through.
    pub(crate) fn land_own_shots(&mut self, now: Instant) {
        if self.dodge.own_shots.is_empty() {
            return;
        }
        let landed: Vec<u32> = self
            .dodge
            .own_shots
            .iter()
            .filter(|(g, s)| {
                self.world.objects.get(g).is_none_or(|o| o.no_draw)
                    || now.duration_since(s.track.seen) > SHOT_FLIES_FOR
            })
            .map(|(g, _)| *g)
            .collect();
        for guid in landed {
            let Some(shot) = self.dodge.own_shots.remove(&guid) else {
                continue;
            };
            let flew_for = now.duration_since(shot.track.seen);
            if flew_for > SHOT_FLIES_FOR {
                continue;
            }
            let landed_at = shot.track.at(now);
            let steps = ((flew_for.as_secs_f32() / 0.05).ceil() as u32).max(1);
            let path: Vec<Vec3> = (0..=steps)
                .map(|i| {
                    let t = shot.track.seen + flew_for.mul_f32(i as f32 / steps as f32);
                    shot.track.at(t)
                })
                .collect();
            let flew = shot.track.origin.distance(landed_at);
            let wall = self.first_hit(&path).map(|p| shot.track.origin.distance(p));
            let target = shot.target.map(|(g, was)| {
                let now_at = self
                    .world
                    .objects
                    .get(&g)
                    .and_then(|o| o.world_pos())
                    .unwrap_or(was);
                let middle = now_at + Vec3::new(0.0, 0.0, 1.0);
                (
                    self.world.name_or_hex(g),
                    shot.track.origin.distance(middle),
                    landed_at.distance(middle),
                )
            });
            let spell = self
                .assets
                .spell_table()
                .ok()
                .and_then(|t| t.get(shot.spell).map(|s| s.name.clone()))
                .unwrap_or_else(|| format!("spell {}", shot.spell));
            let aimed = match &target {
                Some((name, away, off)) if *off <= SHOT_ON_TARGET => {
                    format!("on {name} ({away:.1} m)")
                }
                Some((name, away, off)) => format!("{off:.1} m from {name} ({away:.1} m away)"),
                None => "at nothing known".to_string(),
            };
            // Landing on the land itself is a shot into a hill, which the path, ending at the
            // ground, never dips under.
            let ground = self
                .player
                .as_ref()
                .and_then(|pl| pl.terrain_height(landed_at.x, landed_at.y))
                .is_some_and(|z| (landed_at.z - z).abs() <= SHOT_ON_GROUND);
            let ours = match wall {
                Some(d) if (d - flew).abs() <= 1.0 => {
                    "; our collision has what it struck".to_string()
                }
                Some(d) => format!("; our collision has a wall {d:.1} m out"),
                None if ground => "; it struck the ground".to_string(),
                None => "; nothing in our collision there".to_string(),
            };
            let o = ac_world::landblock_origin(crate::player::block_of(landed_at));
            let line = format!(
                "shot: {spell} landed {flew:.1} m out at ({:.1}, {:.1}, {:.1}) in {:#06x}, {aimed}{ours}; {}",
                landed_at.x - o.x,
                landed_at.y - o.y,
                landed_at.z,
                crate::player::block_of(landed_at) >> 16,
                predicted(shot.strike),
            );
            tracing::info!("aim: {line}");
            self.events.push(crate::Event::Noted(line));
        }
    }

    /// Where to shoot `target` (standing at `at`) from when the shot does not clear from here: the
    /// nearest place the feet can stand, within `reach`, that the shot clears from and a path
    /// leads to, past the spots the slot refused. A creature on a roof is fought from the ground
    /// in sight of it, not from under it.
    fn vantage(&mut self, target: u32, at: Vec3, reach: f32, how: How) -> Option<Place> {
        let me = self.my_position()?;
        let mine = self.world.player().map_or(0, |o| o.guid);
        let shot = self.shot_for(how);
        let to = self.body_of(target, at);
        let places = self.standable_near(at, reach).unwrap_or_default();
        let mut spots: Vec<Vec3> = places.iter().map(|p| p.at).collect();
        let duds: Vec<Vec3> = self.dodge.dud_spots.iter().map(|(d, _)| *d).collect();
        self.dodge.vantage_refused.retain(|(g, _)| *g == target);
        let refused: Vec<Vec3> = self.dodge.vantage_refused.iter().map(|(_, s)| *s).collect();
        // A spot within REPLAN_DISTANCE of a refused one is the same goal to the slot.
        spots.retain(|s| {
            s.distance(at) <= reach
                && duds.iter().all(|d| d.distance(*s) >= DUD_CLEAR)
                && refused.iter().all(|r| r.distance(*s) > REPLAN_DISTANCE)
        });
        // A shot from here through a doorway is thrown from the target's room instead.
        let from_here = aim::flight(shot, self.body_of(mine, me), to);
        if let Some(from_here) = from_here.filter(|_| !matches!(how, How::Melee)) {
            if let Some((_, door)) = self.door_across(&from_here) {
                self.keep_past_doorway(&door, me, &mut spots);
            }
        }
        spots.sort_by(|a, b| a.distance(me).total_cmp(&b.distance(me)));
        let mut clear = Vec::new();
        for s in spots.into_iter().take(VANTAGE_LOOKS) {
            let Some(path) = aim::flight(shot, self.body_of(mine, s), to) else {
                continue;
            };
            if self.shot_flies(&path, how) {
                clear.push(s);
                if clear.len() == VANTAGE_WALKS {
                    break;
                }
            }
        }
        clear.into_iter().find_map(|s| {
            let p = *places.iter().find(|p| p.at == s)?;
            matches!(self.plan_walk(p, AT_VANTAGE), Planned::Route(_)).then_some(p)
        })
    }

    /// Close on `target` until it is within [`WITHIN`] of the reach of `how` and the shot is
    /// clear, by the slot's walk: `Done` to attack from here, `Acting` while the attack waits on
    /// the walk, `Blocked` when no walk gets it in reach and the target is given up.
    pub(crate) fn autoplay_approach(&mut self, target: u32, name: &str, how: How) -> Did {
        let Some((me, cell)) = self.player.as_ref().map(|p| (p.world_position(), p.cell)) else {
            return Did::Done;
        };
        let there = self
            .world
            .objects
            .get(&target)
            .and_then(|o| o.display.or(o.position))
            .map(|p| Place::of_position(&p));
        let Some(there) = there else {
            self.stop_approaching();
            return Did::Done;
        };
        let at = there.at;
        // Nearer than its reach, when nothing landed from further off.
        let range = self.attack_range(how);
        let range = self
            .autoplay
            .closing_on(target)
            .map_or(range, |cap| range.min(cap));
        // Within reach is not enough: the spell or the arrow has to get
        // there, and one that would strike a wall or the ground on the
        // way is not thrown (see `crate::aim`). Walk round (the steering
        // finds the way) until the shot is clear and in reach.
        // Nor from where two of our shots burst as they left: ACE struck something there that our
        // collision lacks (see `hear_burst`).
        // Mid-flight over a trap plate the shot is not judged from the air: up there it clears,
        // the walk was let go, the body came down out of sight and set off again, every second.
        if self.steering.flying && self.keep_walk() {
            return Did::Acting;
        }
        let seen =
            self.shot_clears(target, how) && (matches!(how, How::Melee) || !self.is_dud_spot(me));
        let stop = if seen { range * WITHIN } else { NO_SIGHT_STOP };
        // Walked off for a shot, a fight's stand is given up: held, it walked us back every tick.
        if !(at.distance(me) <= stop && seen) {
            self.leave_stand();
        }
        // A doorway either stands in: step out of it, or wait for the target to come out.
        if !seen && !matches!(how, How::Melee) && self.clear_doorway(target, name, at, how) {
            return Did::Acting;
        }
        if at.distance(me) <= stop && seen {
            self.stop_approaching();
            return Did::Done;
        }
        // No clear shot from here: a spell or an arrow is thrown from wherever it clears, so the
        // walk is to the nearest such place the feet can get to, not at the target, which may
        // stand on a roof above (a_caster_under_a_creature_on_a_roof_walks_out_to_where_it_is_in_sight).
        let spot = if seen || matches!(how, How::Melee) {
            None
        } else {
            // A spot found for a longer reach is looked for again once the reach is cut (nothing
            // landing from there): kept, it stood the walk between it and closing in, every frame
            // (test: a_spot_chosen_for_a_longer_reach_is_not_kept_once_the_reach_is_cut).
            let fresh = match self.dodge.vantage {
                Some((g, was, spot))
                    if g == target
                        && was.distance(at) <= VANTAGE_MOVED
                        && spot.is_none_or(|s| s.at.distance(at) <= range * WITHIN) =>
                {
                    // Got there and still no shot: the flight test was wrong here, so walk at it.
                    spot.filter(|s| s.at.distance(me) > 0.5)
                }
                _ => {
                    let spot = self.vantage(target, at, range * WITHIN, how);
                    if let Some(s) = spot.map(|p| p.at) {
                        tracing::info!(
                            "range: no clear shot at {name}; shooting from {:.1} {:.1} {:.1}, {:.1} m off",
                            s.x,
                            s.y,
                            s.z,
                            s.distance(me)
                        );
                    }
                    self.dodge.vantage = Some((target, at, spot));
                    spot
                }
            };
            if fresh.is_none() {
                if let Some((_, _, spot)) = self.dodge.vantage.as_mut() {
                    *spot = None;
                }
            }
            fresh
        };
        // Nowhere to walk (no clear spot, the target inside the stop already): throw it, and the
        // server says; a burst is heard (`hear_burst`). Holding stood Blargerton 20 s beside a
        // drudge his arcs were hitting (a_caster_beside_its_target_with_nowhere_to_walk_casts).
        if !seen && spot.is_none() && at.distance(me) <= stop {
            self.stop_approaching();
            // Unless nothing can land: from where two shots burst, or into a doorway the target
            // was waited out of (doorway.rs), it is given up (Blargerton cast 12 arcs into a door).
            let thrown = !matches!(how, How::Melee);
            if thrown && (self.is_dud_spot(me) || self.is_in_doorway(at)) {
                self.give_up_target(target, "no shot of ours lands on it", self.frame_at);
                return Did::blocked("no shot lands");
            }
            return Did::Done;
        }
        // Nothing to hit is ever a journey away: a target out of the region is an object left
        // over from somewhere the character has since left (the Academy's, most often).
        if !self.is_in_region(there) {
            tracing::info!(
                "range: {name} is not here any more ({:.0} m off)",
                at.distance(me)
            );
            self.stop_approaching();
            self.give_up_target(target, "not here any more", self.frame_at);
            return Did::blocked("not here any more");
        }
        // Clearing an errand he takes no step past `ON_ERRAND` of it for a shot: what he cannot hit
        // from the note is left alone (the user, 2026-11-29: stay on the note).
        let to = spot.map_or(at + (me - at).normalize_or_zero() * stop, |p| p.at);
        if self.is_past_errand(to) {
            self.stop_approaching();
            self.give_up_target(target, "no shot from the errand", self.frame_at);
            return Did::blocked("no shot from the errand");
        }
        if self.dodge.approaching != Some(target) {
            // Where we stand as well as how far off it is: a walk that
            // goes wrong from here can then be put on the map.
            if seen {
                tracing::info!(
                    "range: {name} is {:.1} m off, reach {range:.1} m: closing to {stop:.1} m, from {:.1} {:.1} {:.1} in {cell:#010x}",
                    at.distance(me),
                    me.x,
                    me.y,
                    me.z
                );
            } else {
                tracing::info!(
                    "range: no clear shot at {name} ({:.1} m off) from {:.1} {:.1} {:.1} in {cell:#010x}: moving",
                    at.distance(me),
                    me.x,
                    me.y,
                    me.z
                );
            }
            self.interrupt_travel("closing on a target");
        }
        self.dodge.approaching = Some(target);
        let goal = match spot {
            Some(place) => Goal::At {
                place,
                within: AT_VANTAGE,
            },
            None => Goal::Near {
                guid: target,
                within: stop,
            },
        };
        let did = self.go(self.step_owner(), goal, self.frame_at);
        match (did, spot) {
            // At a spot with still no shot: the next ask walks at the target.
            (Did::Done, Some(_)) if !seen => {}
            (Did::Done, _) => {
                self.stop_approaching();
                return Did::Done;
            }
            (Did::Blocked(_), Some(place)) => {
                tracing::info!("range: no way to the spot to shoot {name} from; trying another");
                self.dodge.vantage_refused.push((target, place.at));
                self.dodge.vantage = None;
            }
            // In full reach with a clear shot: thrown from here, the server allows it.
            (Did::Blocked(_), None) if seen && at.distance(me) <= range => {
                self.stop_approaching();
                return Did::Done;
            }
            (Did::Blocked(why), None) => {
                tracing::info!("range: no way to {name}: {}", why.what);
                self.stop_approaching();
                self.give_up_target(target, "no way to it", self.frame_at);
                return Did::Blocked(why);
            }
            _ => {}
        }
        self.autoplay.say(
            Doing::Fighting,
            if seen {
                format!("closing on {name}")
            } else {
                format!("getting {name} in sight")
            },
        );
        Did::Acting
    }

    /// Done closing on a target: the walk it set is ended.
    fn stop_approaching(&mut self) {
        if self.dodge.approaching.take().is_some() {
            self.stop_going(Some(self.step_owner()), "done closing in");
        }
    }
}

/// Whether `p` lies on the segment `a` to `b` (within a centimetre).
fn segment_holds(a: Vec3, b: Vec3, p: Vec3) -> bool {
    (a.distance(p) + p.distance(b) - a.distance(b)).abs() < 0.01
}

/// When a projectile at `pos` moving at `velocity`, falling at
/// `gravity` (0 for one that flies straight), will pass within
/// `radius` of `me` horizontally and at something like body height:
/// seconds from now until it is closest, or `None` when it will miss,
/// is already past, or is moving away. Gravity bends the path only in
/// z, so the ground track and the moment of closest approach are the
/// same as for the straight line; it decides whether the thing is at
/// our height when it gets here.
pub fn threat(pos: Vec3, velocity: Vec3, gravity: f32, me: Vec3, radius: f32) -> Option<f32> {
    let v = Vec2::new(velocity.x, velocity.y);
    let speed2 = v.length_squared();
    if speed2 < 0.25 {
        return None;
    }
    let rel = Vec2::new(me.x - pos.x, me.y - pos.y);
    let t = rel.dot(v) / speed2;
    if t <= 0.0 {
        return None;
    }
    let closest = Vec2::new(pos.x, pos.y) + v * t;
    if closest.distance(Vec2::new(me.x, me.y)) > radius {
        return None;
    }
    // Aimed at two thirds of the target's height; anything from the
    // knees to well over the head counts, a bolt at the feet is a
    // miss the server also sees.
    let z = pos.z + velocity.z * t + 0.5 * gravity * t * t;
    if z < me.z - 1.0 || z > me.z + 4.0 {
        return None;
    }
    Some(t)
}

/// [`threat`] to `me` running at `running` (flat) and keeping on: ACE aims a tracking spell where
/// its target's velocity at the launch takes it (`WorldObject_Magic.cs:1728`, `Trajectory.cs:568-614`).
pub fn led(pos: Vec3, velocity: Vec3, gravity: f32, me: Vec3, running: Vec3) -> Option<f32> {
    threat(pos, velocity - flat(running), gravity, me, MISS_BY)
}

/// `v` along the ground.
fn flat(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, 0.0)
}

/// Unit vectors to the left and to the right of a projectile's path,
/// flat.
pub fn sides(velocity: Vec3) -> (Vec3, Vec3) {
    let d = Vec2::new(velocity.x, velocity.y).normalize_or(Vec2::Y);
    let left = Vec3::new(-d.y, d.x, 0.0);
    (left, -left)
}

/// How far `me` already stands to the left of the path through `pos`
/// along `velocity` (negative: to the right).
pub fn lean(pos: Vec3, velocity: Vec3, me: Vec3) -> f32 {
    let (left, _) = sides(velocity);
    let rel = me - pos;
    rel.x * left.x + rel.y * left.y
}

/// Where to step to get out of a projectile's way: sideways to its
/// path, on the side we already lean to when it has [`LEAST_ROOM`]
/// (stepping across the path would put us on it as the bolt arrives),
/// else on the roomier side; as far as [`STEP`] or the room, whichever
/// is less. `room_left` and `room_right` are the clear metres to
/// either side, `lean` our present offset from the path (see [`lean`]).
/// `None` when neither side has room enough.
pub fn sidestep(
    me: Vec3,
    velocity: Vec3,
    room_left: f32,
    room_right: f32,
    lean: f32,
) -> Option<Vec3> {
    let (left, right) = sides(velocity);
    // Square on the path, the roomier side is the near one; off it by
    // a hand's breadth or more, the side we are already on is.
    let leaning_left = if lean.abs() < 0.2 {
        room_left >= room_right
    } else {
        lean > 0.0
    };
    let (near, near_room, far, far_room) = if leaning_left {
        (left, room_left, right, room_right)
    } else {
        (right, room_right, left, room_left)
    };
    let (dir, room) = if near_room >= LEAST_ROOM {
        (near, near_room)
    } else if far_room >= LEAST_ROOM {
        (far, far_room)
    } else {
        return None;
    };
    Some(me + dir * room.min(STEP))
}

impl Client {
    /// Step out of the way of any projectile about to hit us. True
    /// while a sidestep is under way, when nothing else should take
    /// the legs. The second reflex of `tick_autoplay`, after healing.
    pub(crate) fn autoplay_dodge(&mut self, now: Instant) -> bool {
        // A target being closed on that has died or gone is not walked
        // after any further (the fight rules only speak up about one
        // they are still fighting).
        if let Some(g) = self.dodge.approaching {
            let alive = self
                .world
                .objects
                .get(&g)
                .is_some_and(|o| o.alive_or_unknown());
            if !alive {
                self.stop_approaching();
            }
        }
        if !self.autoplay.config.survive.dodge {
            return false;
        }
        let Some((me, cell, running)) = self
            .player
            .as_ref()
            .map(|p| (p.world_position(), p.cell, flat(p.moving_at())))
        else {
            return false;
        };
        // Forget projectiles that have landed or gone, and note the
        // ones that have just appeared.
        let world = &self.world;
        self.dodge
            .tracks
            .retain(|g, _| world.objects.get(g).is_some_and(|o| !o.no_draw));
        // Who fired it is worked out here, once, while the projectile
        // is still sitting at its caster's feet: a moment later the
        // caster has moved and the huddle around it has changed, and
        // the answer decides how much of the character's time the
        // thing is worth.
        let fresh: Vec<u32> = self
            .world
            .objects
            .values()
            .filter(|o| o.is_missile() && !o.no_draw && o.parent.is_none())
            .filter(|o| o.velocity.length_squared() >= 0.25)
            .filter(|o| !self.dodge.tracks.contains_key(&o.guid))
            .map(|o| o.guid)
            .collect();
        for guid in fresh {
            let Some((origin, velocity, falls, name, wcid, state)) =
                self.world.objects.get(&guid).and_then(|o| {
                    Some((
                        o.world_pos()?,
                        o.velocity,
                        o.physics_state & ac_world::object::PHYSICS_STATE_GRAVITY != 0,
                        o.name.clone(),
                        o.weenie_class_id,
                        o.physics_state,
                    ))
                })
            else {
                continue;
            };
            let from = self.fired_by(origin);
            let can_hurt = self.can_be_hurt_by(from);
            let whose = from
                .and_then(|g| self.world.objects.get(&g))
                .map(|o| format!(", from {}", o.name))
                .unwrap_or_default();
            tracing::info!(
                "dodge: projectile {name} ({wcid}, {guid:#010x}) at {:.1} {:.1} {:.1} moving {:.1} {:.1} {:.1} ({:.1} m/s{}), state {state:#x}, {:.1} m off{whose}{}",
                origin.x,
                origin.y,
                origin.z,
                velocity.x,
                velocity.y,
                velocity.z,
                velocity.length(),
                if falls { ", falling" } else { "" },
                origin.distance(me),
                if can_hurt { "" } else { " (cannot hurt us)" },
            );
            self.dodge.tracks.insert(
                guid,
                Track {
                    origin,
                    velocity,
                    gravity: if falls { GRAVITY } else { 0.0 },
                    seen: now,
                    from,
                    can_hurt,
                    dodged: false,
                },
            );
        }
        self.watch_ring_casts(now);
        // A sidestep under way is kept up, unless its end is itself in the path of something that
        // can hurt us (only that: a fellow's bolt crossing the spot is let land).
        if let Some((goal, _)) = self.dodge_to {
            let in_the_way = self.dodge.tracks.values().any(|t| {
                t.can_hurt
                    && threat(t.at(now), t.velocity, t.gravity, goal, MISS_BY)
                        .is_some_and(|eta| eta <= HORIZON)
            });
            if !in_the_way {
                return true;
            }
            self.dodge_to = None;
        }
        // The soonest projectile on its way to us that can hurt us; with none, a ring being cast.
        let soonest = self.soonest(now, me, running);
        let Some((guid, eta)) = soonest else {
            return self.step_out_of_rings(now, me, cell);
        };
        let track = self.dodge.tracks[&guid];
        let name = self
            .world
            .objects
            .get(&guid)
            .map(|o| o.name.clone())
            .unwrap_or_else(|| "a spell".into());
        let caster = track
            .from
            .and_then(|g| self.world.name_of(g).map(str::to_string));
        // Room to either side, half a metre at a time: what the walker's own collision lets it
        // step to with a floor under it a step from ours, never over a ledge's edge
        // (a_dodge_on_a_towers_edge_never_steps_off_it).
        // Its path as seen running along with us: aimed where our running took us (`led`).
        let closing = track.velocity - running;
        let (left, right) = sides(closing);
        let assets = &self.assets;
        let Some(pl) = self.player.as_mut() else {
            return false;
        };
        let step = pl.capsule().step_up;
        // Flying, nothing is in a sidestep's way and no floor is asked of it (the user, 2026-12-02:
        // dodge all projectiles in the air too).
        let flying = pl.noclip;
        let mut room = |dir: Vec3| -> f32 {
            if flying {
                return LOOK;
            }
            let mut clear = 0.0f32;
            let mut k = 0.5f32;
            while k <= LOOK + 1e-3 {
                let to = me + dir * k;
                let floor = pl.ground_height(assets, to.x, to.y, me.z + step);
                let on_floor = floor.is_some_and(|z| (z - me.z).abs() <= step);
                if pl.line_blocked(assets, cell, me, to) || !on_floor {
                    break;
                }
                clear = k;
                k += 0.5;
            }
            clear
        };
        let mut room_left = room(left);
        let mut room_right = room(right);
        // Nothing clear on either side, not even half a metre, is not
        // a corridor: it is the walk test failing where we stand (a
        // character just placed by the server, its feet not yet
        // settled on the ground it was given). A step taken blind
        // costs nothing if a wall stops it; standing still costs the
        // hit.
        let blind = room_left < 0.5 && room_right < 0.5;
        if blind {
            room_left = LOOK;
            room_right = LOOK;
        }
        let lean = lean(track.at(now), closing, me);
        if let Some(t) = self.dodge.tracks.get_mut(&guid) {
            t.dodged = true;
        }
        let from = caster
            .as_ref()
            .map(|c| format!(" from {c}"))
            .unwrap_or_default();
        let Some(goal) = sidestep(me, closing, room_left, room_right, lean) else {
            self.autoplay.note(
                format!(
                    "no room to dodge {name}{from}: {room_left:.1} m left, {room_right:.1} m right"
                ),
                now,
            );
            return false;
        };
        tracing::info!(
            "dodge: {name}{from}{} arrives in {eta:.2} s, {:.1} m off, running {:.1} m/s, lean {lean:.2}, room {room_left:.1} left {room_right:.1} right{}, stepping to {:.1} {:.1}",
            if track.can_hurt { "" } else { ", which cannot hurt us," },
            track.at(now).distance(me),
            running.length(),
            if blind { " (blind: the walk test failed both ways)" } else { "" },
            goal.x,
            goal.y
        );
        self.dodge_to = Some((goal, now + LASTS));
        self.stepped_aside = Some(now);
        self.steering.reset();
        self.autoplay
            .say(Doing::Dodging, format!("dodging {name}{from}"));
        true
    }

    /// The soonest tracked projectile that can hurt us on its way to `me`, running at `running`,
    /// within [`HORIZON`] (see [`led`]).
    fn soonest(&self, now: Instant, me: Vec3, running: Vec3) -> Option<(u32, f32)> {
        let mut best: Option<(u32, f32)> = None;
        for (g, t) in &self.dodge.tracks {
            if t.dodged || !t.can_hurt {
                continue;
            }
            if let Some(eta) = led(t.at(now), t.velocity, t.gravity, me, running) {
                if eta <= HORIZON && best.is_none_or(|(_, s)| eta < s) {
                    best = Some((*g, eta));
                }
            }
        }
        best
    }

    /// The creature that seems to have fired a projectile that appeared at `origin`, within
    /// [`CASTER_WITHIN`]: the nearest one mid-windup, else the nearest; never this character
    /// or a summoned creature (no CombatPet weenie has a spellbook).
    ///
    /// The wire names no caster, but a monster holds its windup as its forward motion until
    /// the spell leaves (`motion_cmd::is_casting`), and a projectile is made at its caster's
    /// feet. An arrow's archer swings rather than winds up, so it falls to the nearest.
    fn fired_by(&self, origin: Vec3) -> Option<u32> {
        let me = self.world.player_guid;
        self.world
            .objects
            .values()
            .filter(|o| {
                Some(o.guid) != me
                    && o.item_type & ac_world::item_type::CREATURE != 0
                    && o.parent.is_none()
                    && o.pet_owner == 0
            })
            .filter_map(|o| {
                let idle = !ac_world::object::motion_cmd::is_casting(o.motion.forward);
                o.world_pos().map(|p| (idle, p.distance(origin), o.guid))
            })
            .filter(|(_, d, _)| *d <= CASTER_WITHIN)
            .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map(|(_, _, g)| g)
    }

    /// Whether a projectile fired by `caster` could hurt this character
    /// (see [`can_hurt_us`]). One whose caster is not known is taken for
    /// a threat: the guess is the doubtful part, not the rule. A fellow is no threat.
    fn can_be_hurt_by(&self, caster: Option<u32>) -> bool {
        let Some(caster) = caster.and_then(|g| self.world.objects.get(&g)) else {
            return true;
        };
        let ours = |g: u32| {
            g != 0
                && (self.world.player_guid == Some(g)
                    || self.autoplay.team.mates.iter().any(|m| m.guid == g))
        };
        if ours(caster.guid) {
            return false;
        }
        let mine = self.world.player().map_or(0, |o| o.object_desc_flags);
        can_hurt_us(caster.object_desc_flags, mine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fellows_arrow_is_not_taken_for_our_spell() {
        // Scn Mage and Scn Seller half a metre apart at ACB5: the Seller's arrow appeared beside
        // the Mage moving away, and was taken for its Frost Arc -- speed, landing and all.
        let t0 = Instant::now();
        let mut c = crate::testkit::offline_client();
        crate::testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
        let me = c.my_position().unwrap();
        let drudge = crate::testkit::standing_by(&mut c, 0x8000_0001, "Drudge Skulker", 20.0);
        c.note_fired(1_234, drudge.guid, t0);
        let missile = |guid: u32, at: Vec3, velocity: Vec3| ac_world::WorldObject {
            guid,
            name: "missile".into(),
            physics_state: ac_world::object::PHYSICS_STATE_MISSILE,
            position: Some(ac_world::object::Position::new_flat(
                0xA9B4_0019,
                at - ac_world::landblock_origin(0xA9B4_0019),
            )),
            velocity,
            ..Default::default()
        };
        // The fellow's arrow, away from us and off to the side.
        c.world.objects.insert(
            0x8000_0100,
            missile(
                0x8000_0100,
                me + Vec3::new(-0.5, 1.5, 1.2),
                Vec3::new(-12.0, 21.8, -1.8),
            ),
        );
        c.learn_shot_speeds(t0 + Duration::from_millis(200));
        assert!(c.dodge.own_shots.is_empty(), "the arrow was taken for ours");
        assert!(!c.dodge.shot_speeds.contains_key(&1_234));
        // Ours, at the drudge.
        c.world.objects.insert(
            0x8000_0101,
            missile(
                0x8000_0101,
                me + Vec3::new(0.8, 0.0, 1.2),
                Vec3::new(40.0, 0.0, 0.0),
            ),
        );
        c.learn_shot_speeds(t0 + Duration::from_millis(2_200));
        assert!(c.dodge.own_shots.contains_key(&0x8000_0101));
        assert_eq!(c.dodge.shot_speeds.get(&1_234), Some(&40.0));
    }

    #[test]
    fn a_shot_of_ours_is_said_to_land_where_its_flight_ends() {
        // Where our arcs land was guessed at ("hitting the ceiling"); the landing is now said.
        let t0 = Instant::now();
        let mut c = crate::testkit::offline_client();
        crate::testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
        let me = c.my_position().unwrap();
        let drudge = crate::testkit::standing_by(&mut c, 0x8000_0001, "Drudge Slave", 20.0);
        let track = Track {
            origin: me + Vec3::new(0.5, 0.0, 1.2),
            velocity: Vec3::new(15.0, 0.0, 0.0),
            gravity: 0.0,
            seen: t0,
            from: None,
            can_hurt: false,
            dodged: false,
        };
        let target = Some((drudge.guid, drudge.world_pos().unwrap()));
        c.dodge.own_shots.insert(
            0x8000_0100,
            OwnShot {
                spell: 1,
                track,
                target,
                strike: None,
            },
        );
        // Gone from view a fifth of a second out: three metres, nowhere near the drudge.
        c.land_own_shots(t0 + Duration::from_millis(200));
        let said: Vec<String> = c
            .drain_events()
            .into_iter()
            .filter_map(|e| match e {
                crate::Event::Noted(s) if s.starts_with("shot:") => Some(s),
                _ => None,
            })
            .collect();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("landed 3.0 m out"), "{}", said[0]);
        assert!(
            said[0].contains("m from Drudge Slave (19.5 m away)"),
            "{}",
            said[0]
        );
        assert!(c.dodge.own_shots.is_empty());
    }

    const ME: Vec3 = Vec3::new(100.0, 100.0, 10.0);
    /// Where the server aims: two thirds of the way up the target.
    const CHEST: f32 = 1.1;

    /// A projectile launched from `from` (feet) at `speed` straight at
    /// our chest, the way the server aims a bolt.
    fn aimed(from: Vec3, speed: f32) -> (Vec3, Vec3) {
        let origin = from + Vec3::new(0.0, 0.0, CHEST);
        let target = ME + Vec3::new(0.0, 0.0, CHEST);
        (origin, (target - origin).normalize() * speed)
    }

    /// A projectile lobbed from `from` at `speed` (flat) so that,
    /// falling under [`GRAVITY`], it comes down on our chest: the
    /// ballistic solution the server uses for arcs and arrows.
    fn lobbed(from: Vec3, speed: f32) -> (Vec3, Vec3) {
        let origin = from + Vec3::new(0.0, 0.0, CHEST);
        let target = ME + Vec3::new(0.0, 0.0, CHEST);
        let flat = Vec2::new(target.x - origin.x, target.y - origin.y);
        let t = flat.length() / speed;
        let dir = flat.normalize() * speed;
        // z(t) = z0 + vz t + g t^2 / 2 = target z
        let vz = (target.z - origin.z - 0.5 * GRAVITY * t * t) / t;
        (origin, Vec3::new(dir.x, dir.y, vz))
    }

    #[test]
    fn a_bolt_aimed_at_us_is_a_threat_with_its_flight_time() {
        // Ten metres south of us, flying north at 20 m/s.
        let (pos, v) = aimed(Vec3::new(100.0, 90.0, 10.0), 20.0);
        let t = threat(pos, v, 0.0, ME, MISS_BY).expect("a hit");
        assert!((t - 0.5).abs() < 1e-3, "{t}");
    }

    #[test]
    fn a_bolt_led_at_a_runner_is_a_threat_to_him_running_not_standing() {
        // ACE aims a tracking bolt where the target's velocity takes it: from ten metres south,
        // at 20 m/s, at where a character running east at 4 m/s is in half a second.
        let running = Vec3::new(4.0, 0.0, 0.0);
        let from = Vec3::new(102.0, 90.0, ME.z);
        let v = Vec3::new(0.0, 20.0, 0.0);
        let t = led(from, v, 0.0, ME, running).expect("kept running, it hits");
        assert!((t - 0.5).abs() < 0.05, "{t}");
        assert_eq!(
            led(from, v, 0.0, ME, Vec3::ZERO),
            None,
            "stopped, it passes"
        );
    }

    #[test]
    fn a_streak_is_a_bolt_that_gets_here_sooner() {
        // The same ten metres at 45 m/s: under a quarter of a second,
        // but still seen in time, and still on the same line.
        let (pos, v) = aimed(Vec3::new(100.0, 90.0, 10.0), 45.0);
        let t = threat(pos, v, 0.0, ME, MISS_BY).expect("a hit");
        assert!(t < 0.25 && t > 0.2, "{t}");
        let (l, _) = sides(v);
        assert!((l - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-4);
    }

    #[test]
    fn an_arc_is_lobbed_and_still_comes_down_on_us() {
        // Twelve metres off, thrown up so that it falls on our chest.
        let (pos, v) = lobbed(Vec3::new(100.0, 88.0, 10.0), 12.0);
        assert!(v.z > 3.0, "it goes up first: {v}");
        let t = threat(pos, v, GRAVITY, ME, MISS_BY).expect("a hit");
        assert!((t - 1.0).abs() < 1e-3, "{t}");
        // Read as a straight line it would sail high over our head.
        assert_eq!(threat(pos, v, 0.0, ME, MISS_BY), None);
        // And the track knows where it is halfway: up in the air.
        let seen = Instant::now();
        let track = Track {
            origin: pos,
            velocity: v,
            gravity: GRAVITY,
            seen,
            from: None,
            can_hurt: true,
            dodged: false,
        };
        let mid = track.at(seen + Duration::from_millis(500));
        assert!(mid.z > pos.z + 1.0, "{mid}");
        let end = track.at(seen + Duration::from_millis(1000));
        assert!((end.z - (ME.z + CHEST)).abs() < 0.05, "{end}");
    }

    #[test]
    fn an_arrow_flies_like_a_bolt_under_gravity() {
        // An archer twenty metres off, 30 m/s: a shallow arc.
        let (pos, v) = lobbed(Vec3::new(120.0, 100.0, 10.0), 30.0);
        let t = threat(pos, v, GRAVITY, ME, MISS_BY).expect("a hit");
        assert!((t - 20.0 / 30.0).abs() < 1e-3, "{t}");
        // The sidestep is across its line, north or south.
        let goal = sidestep(ME, v, 3.0, 3.0, 0.0).expect("room");
        assert!(
            (goal.x - ME.x).abs() < 1e-4 && (goal.y - ME.y).abs() > 2.0,
            "{goal}"
        );
    }

    #[test]
    fn only_the_ring_member_coming_our_way_is_a_threat() {
        // A ring: one projectile every 45 degrees from a caster four
        // metres to our south-west, all at 15 m/s.
        let caster = Vec3::new(97.0, 97.0, 10.0);
        let mut hits = 0;
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            let dir = Vec3::new(a.cos(), a.sin(), 0.0);
            let pos = caster + dir * 0.8 + Vec3::new(0.0, 0.0, CHEST);
            if threat(pos, dir * 15.0, 0.0, ME, MISS_BY).is_some() {
                hits += 1;
                // The one heading north-east.
                assert!(dir.x > 0.5 && dir.y > 0.5, "{dir}");
            }
        }
        assert_eq!(hits, 1);
    }

    #[test]
    fn only_the_wall_member_in_line_with_us_is_a_threat() {
        // A wall: five projectiles two metres apart, side by side,
        // all flying north from ten metres south.
        let mut hits = Vec::new();
        for i in -2..=2 {
            let pos = Vec3::new(100.0 + 2.0 * i as f32, 90.0, 10.0 + CHEST);
            if threat(pos, Vec3::new(0.0, 20.0, 0.0), 0.0, ME, MISS_BY).is_some() {
                hits.push(i);
            }
        }
        assert_eq!(hits, vec![0]);
        // A fan (a blast or volley) is the same test with the
        // velocities rotated: the middle one is straight at us, the
        // outer ones swing wide.
        let (pos, v) = aimed(Vec3::new(100.0, 90.0, 10.0), 20.0);
        let mut hits = 0;
        for step in -2..=2 {
            let a = step as f32 * 15f32.to_radians();
            let rv = Vec3::new(
                v.x * a.cos() - v.y * a.sin(),
                v.x * a.sin() + v.y * a.cos(),
                v.z,
            );
            if threat(pos, rv, 0.0, ME, MISS_BY).is_some() {
                hits += 1;
            }
        }
        assert_eq!(hits, 1);
    }

    #[test]
    fn a_bolt_that_will_miss_is_not() {
        // Passing three metres to our east.
        let pos = Vec3::new(103.0, 90.0, 11.0);
        let v = Vec3::new(0.0, 20.0, 0.0);
        assert_eq!(threat(pos, v, 0.0, ME, MISS_BY), None);
        // Grazing within the margin still counts.
        let pos = Vec3::new(100.8, 90.0, 11.0);
        assert!(threat(pos, v, 0.0, ME, MISS_BY).is_some());
    }

    #[test]
    fn a_bolt_going_away_or_already_past_is_not() {
        // Our own: starts a metre in front of us, flies off north.
        let pos = Vec3::new(100.0, 101.0, 11.0);
        let v = Vec3::new(0.0, 20.0, 0.0);
        assert_eq!(threat(pos, v, 0.0, ME, MISS_BY), None);
        // One that has flown through and beyond.
        let pos = Vec3::new(100.0, 105.0, 11.0);
        assert_eq!(threat(pos, v, 0.0, ME, MISS_BY), None);
        // Not moving at all.
        assert_eq!(
            threat(Vec3::new(100.0, 90.0, 11.0), Vec3::ZERO, 0.0, ME, MISS_BY),
            None
        );
    }

    #[test]
    fn a_bolt_far_above_or_below_is_not() {
        let v = Vec3::new(0.0, 20.0, 0.0);
        assert_eq!(
            threat(Vec3::new(100.0, 90.0, 20.0), v, 0.0, ME, MISS_BY),
            None
        );
        assert_eq!(
            threat(Vec3::new(100.0, 90.0, 5.0), v, 0.0, ME, MISS_BY),
            None
        );
    }

    #[test]
    fn a_track_flies_straight_from_where_it_was_seen() {
        let seen = Instant::now();
        let t = Track {
            origin: Vec3::new(0.0, 0.0, 1.0),
            velocity: Vec3::new(10.0, 0.0, 0.0),
            gravity: 0.0,
            seen,
            from: None,
            can_hurt: true,
            dodged: false,
        };
        let p = t.at(seen + Duration::from_millis(500));
        assert!((p - Vec3::new(5.0, 0.0, 1.0)).length() < 1e-3, "{p}");
    }

    #[test]
    fn the_sidestep_is_across_the_path_on_the_roomier_side() {
        // Flying north: left is west (-x), right is east (+x).
        let v = Vec3::new(0.0, 20.0, 0.0);
        let goal = sidestep(ME, v, 3.0, 1.5, 0.0).expect("room");
        assert!(
            (goal - Vec3::new(100.0 - STEP, 100.0, 10.0)).length() < 1e-4,
            "{goal}"
        );
        let goal = sidestep(ME, v, 1.5, 3.0, 0.0).expect("room");
        assert!(
            (goal - Vec3::new(100.0 + STEP, 100.0, 10.0)).length() < 1e-4,
            "{goal}"
        );
        // Only as far as there is room.
        let goal = sidestep(ME, v, 1.5, 1.0, 0.0).expect("room");
        assert!(
            (goal - Vec3::new(98.5, 100.0, 10.0)).length() < 1e-4,
            "{goal}"
        );
    }

    #[test]
    fn the_sidestep_keeps_to_the_side_we_lean_to_when_it_has_room() {
        let v = Vec3::new(0.0, 20.0, 0.0);
        // Already half a metre east of the path: keep going east even
        // though the west has more room.
        let goal = sidestep(ME, v, 3.0, 1.5, -0.5).expect("room");
        assert!(goal.x > ME.x, "{goal}");
        // Unless the east is a wall.
        let goal = sidestep(ME, v, 3.0, 0.5, -0.5).expect("room");
        assert!(goal.x < ME.x, "{goal}");
    }

    #[test]
    fn no_room_either_side_is_no_step() {
        let v = Vec3::new(0.0, 20.0, 0.0);
        assert_eq!(sidestep(ME, v, 0.5, 0.5, 0.0), None);
    }

    #[test]
    fn lean_is_signed_by_side() {
        let v = Vec3::new(0.0, 20.0, 0.0);
        let path = Vec3::new(100.0, 90.0, 10.0);
        assert!(
            lean(path, v, Vec3::new(99.0, 100.0, 10.0)) > 0.0,
            "west is left"
        );
        assert!(
            lean(path, v, Vec3::new(101.0, 100.0, 10.0)) < 0.0,
            "east is right"
        );
        assert!(lean(path, v, ME).abs() < 1e-6);
    }

    #[test]
    fn a_spell_reaches_its_constant_plus_skill_times_mod_up_to_the_radar() {
        // ACE: min(BaseRangeConstant + magicSkill * BaseRangeMod, 75).
        assert!((spell_range(25.0, 0.1, 100) - 35.0).abs() < 1e-5);
        assert!((spell_range(25.0, 0.1, 0) - 25.0).abs() < 1e-5);
        assert_eq!(spell_range(25.0, 0.1, 1000), MAX_SPELL_RANGE);
    }

    #[test]
    fn a_missile_reaches_its_speed_squared_over_gravity_up_to_85_yards() {
        // ACE: min(maxVelocity^2 * 0.1020408, 85 / 1.094): the default
        // launcher speed of 20 gives 40.8 m.
        assert!((missile_range(DEFAULT_MAX_VELOCITY) - 40.816).abs() < 0.01);
        assert!((missile_range(10.0) - 10.204).abs() < 0.01);
        assert!((missile_range(30.0) - 77.697).abs() < 0.01, "capped");
        assert!((MAX_MISSILE_RANGE - 77.697).abs() < 0.01);
    }

    #[test]
    fn a_swing_reaches_the_servers_sticky_distance() {
        assert_eq!(MELEE_REACH, 0.6);
        assert_eq!(STICKY_REACH, 4.0);
    }

    #[test]
    fn sides_are_perpendicular_and_flat() {
        let v = Vec3::new(3.0, 4.0, 1.0);
        let (l, r) = sides(v);
        assert!((l.x * v.x + l.y * v.y).abs() < 1e-6);
        assert!((l + r).length() < 1e-6);
        assert_eq!(l.z, 0.0);
        assert!((l.length() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_monsters_spell_can_hurt_us_and_a_fellows_cannot() {
        use ac_world::object_desc_flags as flags;
        // Nothing flagged a player is a monster, and a monster's spell
        // always lands.
        assert!(can_hurt_us(0, 0));
        assert!(can_hurt_us(flags::ATTACKABLE, flags::PLAYER));
        // Two ordinary players: ACE refuses the damage either way
        // round, so the bolt only dies on us.
        assert!(!can_hurt_us(flags::PLAYER, flags::PLAYER));
        // A player killer's does land -- on another player killer.
        assert!(can_hurt_us(
            flags::PLAYER | flags::PLAYER_KILLER,
            flags::PLAYER | flags::PLAYER_KILLER
        ));
        // But not on someone who is not one, whichever side is which.
        assert!(!can_hurt_us(
            flags::PLAYER | flags::PLAYER_KILLER,
            flags::PLAYER
        ));
        assert!(!can_hurt_us(
            flags::PLAYER,
            flags::PLAYER | flags::PLAYER_KILLER
        ));
        // Free runs the other way: ACE short-circuits to "allowed" the
        // moment either side is Free, so a Free player's spell lands on
        // an ordinary character for full damage. Read as one more PK bit
        // that both sides had to carry, the one projectile that can kill
        // us was the one demoted to a courtesy.
        assert!(can_hurt_us(
            flags::PLAYER | flags::FREE_PK_STATUS,
            flags::PLAYER
        ));
        assert!(can_hurt_us(
            flags::PLAYER,
            flags::PLAYER | flags::FREE_PK_STATUS
        ));
    }

    /// The Holtburg field these tests stand in.
    const HOLTBURG: u32 = 0xA9B4_0019;
    /// This character's own guid in the world model.
    const ME_GUID: u32 = 0x5000_0009;

    /// A creature standing at `at`, described by `flags`.
    fn creature(guid: u32, name: &str, flags: u32, at: Vec3) -> ac_world::WorldObject {
        ac_world::WorldObject {
            object_desc_flags: flags,
            position: crate::testkit::placed(HOLTBURG, at),
            scale: 1.0,
            ..crate::testkit::creature(guid, name)
        }
    }

    /// A bolt made at `from`'s chest and flying at `at`'s, the way the
    /// server aims one.
    fn bolt(guid: u32, from: Vec3, at: Vec3, speed: f32) -> ac_world::WorldObject {
        let origin = from + Vec3::new(0.0, 0.0, CHEST);
        let target = at + Vec3::new(0.0, 0.0, CHEST);
        ac_world::WorldObject {
            guid,
            name: "Lightning Bolt V".into(),
            physics_state: ac_world::object::PHYSICS_STATE_MISSILE,
            velocity: (target - origin).normalize() * speed,
            position: Some(ac_world::object::Position::new_flat(
                HOLTBURG,
                origin - ac_world::landblock_origin(HOLTBURG),
            )),
            scale: 1.0,
            ..Default::default()
        }
    }

    /// A character standing in the Holtburg field, offline, over the
    /// game's archives. The room to either side is
    /// measured with the walker's own collision, so this wants the
    /// real landscape.
    fn in_the_field() -> Client {
        let mut c = crate::testkit::standing_at(HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
        let me = c.player.as_ref().unwrap().world_position();
        c.world.player_guid = Some(ME_GUID);
        // The character's own object: the PK rule reads its flags.
        c.world.objects.insert(
            ME_GUID,
            creature(
                ME_GUID,
                "Blargerton",
                ac_world::object_desc_flags::PLAYER,
                me,
            ),
        );
        c
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_dodge_on_a_towers_edge_never_steps_off_it() {
        // Live 2026-11-29: on the tower's edge by the Tamian note a Whirling Blade from the west
        // was dodged 1.5 m north, off the edge: 150 m from the note, 98 m down, never back.
        let cell = 0xA953_001D;
        let top = Vec3::new(32532.875, 16045.987, 147.925);
        let local = top - ac_world::landblock_origin(cell);
        let mut c = crate::testkit::standing_in_the_field(123, cell, local);
        c.world.player_guid = Some(ME_GUID);
        let flags = ac_world::object_desc_flags::PLAYER;
        let me = c.my_position().unwrap();
        c.world
            .objects
            .insert(ME_GUID, creature(ME_GUID, "Blargerton", flags, me));
        for _ in 0..100 {
            if c.standable_near(me, 1.0).is_some() {
                break;
            }
            c.pathfinder.settle(Duration::from_secs(5));
        }
        assert!(c.standable_near(me, 1.0).is_some(), "the region built");
        let now = Instant::now();
        // The Warlock's Whirling Blade as the log saw it, 0.3 s on: where it was, how it moved.
        let (warlock, shot) = (0x8000_0002, 0x8000_0009);
        let v = Vec3::new(9.9, 0.6, -11.2);
        let at = Vec3::new(32516.6, 16043.9, 167.7) + v * 0.3;
        let caster = creature(
            warlock,
            "Warlock of the Blood",
            0,
            Vec3::new(32516.6, 16043.9, 166.0),
        );
        c.world.objects.insert(warlock, caster);
        let mut blade = bolt(shot, at, me, 15.0);
        blade.velocity = v;
        blade.position = Some(ac_world::object::Position::new_flat(
            HOLTBURG,
            at - ac_world::landblock_origin(HOLTBURG),
        ));
        c.world.objects.insert(shot, blade);
        assert!(c.autoplay_dodge(now), "no dodge at all");
        for i in 1..=30 {
            let at = now + Duration::from_millis(50 * i);
            c.tick_player(crate::player::Input::default(), 0.05, at);
        }
        let z = c.my_position().unwrap().z;
        assert!(z > top.z - 1.0, "stepped off the edge: down to {z:.1}");
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_fellows_bolt_is_known_at_intake_and_never_dodged() {
        let mut c = in_the_field();
        let me = c.player.as_ref().unwrap().world_position();
        let now = Instant::now();
        // A fellow twelve metres off, shooting through where we stand
        // at whatever we are both fighting.
        let (fellow, shot) = (0x5000_0001, 0x8000_0001);
        let stands = me + Vec3::new(0.0, -12.0, 0.0);
        c.world.objects.insert(
            fellow,
            creature(
                fellow,
                "+Brynnu",
                ac_world::object_desc_flags::PLAYER,
                stands,
            ),
        );
        c.world.objects.insert(shot, bolt(shot, stands, me, 15.0));
        // It cannot hurt us: left to land, a cast in the air or none.
        assert!(!c.autoplay_dodge(now), "stepped for a fellow's bolt");
        let track = c.dodge.tracks[&shot];
        assert_eq!(track.from, Some(fellow), "the caster guess");
        assert!(!track.can_hurt);
        assert_eq!(c.dodge_to, None);
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_bolt_beside_our_pet_is_the_monsters_it_bites() {
        // A wasp biting a shaman stood nearer the shaman's bolt than the shaman did: the bolt was
        // blamed on the wasp and left to hit. No summoned creature has a spell to cast.
        let mut c = in_the_field();
        let me = c.player.as_ref().unwrap().world_position();
        let now = Instant::now();
        let (wasp, shaman, shot) = (0x6000_0009, 0x6000_0001, 0x8000_0009);
        let stands = me + Vec3::new(0.0, -12.0, 0.0);
        let mut pet = creature(wasp, "Fire Phyntos Wasp", 0, stands);
        pet.pet_owner = ME_GUID;
        c.world.objects.insert(wasp, pet);
        c.world.objects.insert(
            shaman,
            creature(
                shaman,
                "Drudge Shaman",
                0,
                stands + Vec3::new(0.0, -1.5, 0.0),
            ),
        );
        c.world.objects.insert(shot, bolt(shot, stands, me, 15.0));
        assert!(c.autoplay_dodge(now), "left the bolt to hit");
        let track = c.dodge.tracks[&shot];
        assert_eq!(track.from, Some(shaman), "the caster guess");
        assert!(track.can_hurt);
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_bolt_is_blamed_on_the_creature_winding_up_not_the_nearest() {
        // The caster holds its windup as its forward motion until the bolt leaves; a fellow
        // standing nearer the bolt did not throw it.
        let mut c = in_the_field();
        let me = c.player.as_ref().unwrap().world_position();
        let now = Instant::now();
        let (fellow, shaman, shot) = (0x5000_0002, 0x6000_0001, 0x8000_0009);
        let stands = me + Vec3::new(0.0, -12.0, 0.0);
        let flags = ac_world::object_desc_flags::PLAYER;
        c.world
            .objects
            .insert(fellow, creature(fellow, "+Brynnu", flags, stands));
        let mut caster = creature(
            shaman,
            "Drudge Shaman",
            0,
            stands + Vec3::new(0.0, -1.5, 0.0),
        );
        caster.motion.forward = ac_world::object::motion_cmd::CAST_SPELL & 0xFFFF;
        c.world.objects.insert(shaman, caster);
        c.world.objects.insert(shot, bolt(shot, stands, me, 15.0));
        assert!(c.autoplay_dodge(now), "left the shaman's bolt to hit");
        assert_eq!(c.dodge.tracks[&shot].from, Some(shaman), "the caster guess");
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_dodge_leaves_the_tick_to_the_cast() {
        // A spell can be cast on the move: the dodge row took the tick and every cast waited
        // the step out.
        let mut c = in_the_field();
        let me = c.player.as_ref().unwrap().world_position();
        let now = Instant::now();
        let (shaman, shot) = (0x6000_0001, 0x8000_0002);
        let stands = me + Vec3::new(0.0, -12.0, 0.0);
        c.world.objects.insert(
            shaman,
            creature(
                shaman,
                "Drudge Shaman",
                ac_world::object_desc_flags::ATTACKABLE,
                stands,
            ),
        );
        c.world.objects.insert(shot, bolt(shot, stands, me, 15.0));
        let row = crate::autoplay::steps::STEPS
            .iter()
            .find(|s| s.name == "dodge")
            .unwrap();
        assert!(
            matches!((row.run)(&mut c, now), Did::Done),
            "claimed the tick"
        );
        assert!(c.dodge_to.is_some(), "no step taken");
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_monsters_bolt_is_dodged_whatever_else_is_in_hand() {
        // The reflex as it was. In the run this change came from it
        // fired 543 times and nothing landed on anyone, and for a
        // character that can be hurt it is what keeps him alive.
        let mut c = in_the_field();
        let me = c.player.as_ref().unwrap().world_position();
        let now = Instant::now();
        let (shaman, shot) = (0x6000_0001, 0x8000_0002);
        let stands = me + Vec3::new(0.0, -12.0, 0.0);
        c.world.objects.insert(
            shaman,
            creature(
                shaman,
                "Drudge Shaman",
                ac_world::object_desc_flags::ATTACKABLE,
                stands,
            ),
        );
        c.world.objects.insert(shot, bolt(shot, stands, me, 15.0));
        // Mid-cast and mid-swing both.
        c.autoplay.cast_sent = Some(now);
        c.attack_pending = true;
        c.last_attack = now;
        assert!(
            c.autoplay_dodge(now),
            "a spell about to land was not dodged"
        );
        assert!(c.dodge.tracks[&shot].can_hurt);
        assert!(c.dodge_to.is_some());
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_monsters_bolt_is_dodged_flying_too_and_the_body_steps_aside_in_the_air() {
        // The user (2026-12-02): dodge all projectiles, in the air too. Flying, the reflex stood
        // down ("no floor to step along") and a Phalanx's lightning hit him hovering.
        let mut c = in_the_field();
        c.movement_rules = crate::player::MovementRules::Unrestricted;
        let limits = c.movement_rules.limits();
        c.player.as_mut().unwrap().set_limits(limits);
        let o = ac_world::landblock_origin(HOLTBURG);
        let up = c.my_position().unwrap() + Vec3::new(0.0, 0.0, 60.0);
        let mut now = Instant::now();
        // Stood still past the take-off's hold, then up.
        for _ in 0..30 {
            now += Duration::from_millis(50);
            c.tick_player(crate::player::Input::default(), 0.05, now);
        }
        assert!(c.set_noclip(true));
        c.player.as_mut().unwrap().local = up - o;
        let me = c.my_position().unwrap();
        let (shaman, shot) = (0x6000_0001, 0x8000_0002);
        let stands = me + Vec3::new(0.0, -12.0, 0.0);
        let flags = ac_world::object_desc_flags::ATTACKABLE;
        (c.world.objects).insert(shaman, creature(shaman, "Drudge Shaman", flags, stands));
        c.world.objects.insert(shot, bolt(shot, stands, me, 15.0));
        assert!(c.autoplay_dodge(now), "not dodged in the air");
        assert!(c.dodge_to.is_some());
        for _ in 0..12 {
            now += Duration::from_millis(50);
            c.tick_player(crate::player::Input::default(), 0.05, now);
        }
        let at = c.my_position().unwrap();
        let aside = (at - me).truncate().length();
        assert!(aside > 0.7, "moved {aside:.2} m aside in 0.6 s");
        assert!((at.z - me.z).abs() < 0.5 && c.noclip(), "fell to {at}");
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_spell_that_would_land_outranks_a_fellows_that_arrives_sooner() {
        let mut c = in_the_field();
        let me = c.player.as_ref().unwrap().world_position();
        let now = Instant::now();
        // The fellow is nearer, so his bolt gets here first; the
        // shaman's is the one that matters.
        let (fellow, friendly) = (0x5000_0001, 0x8000_0001);
        let beside = me + Vec3::new(0.0, -4.0, 0.0);
        c.world.objects.insert(
            fellow,
            creature(
                fellow,
                "+Brynnu",
                ac_world::object_desc_flags::PLAYER,
                beside,
            ),
        );
        c.world
            .objects
            .insert(friendly, bolt(friendly, beside, me, 15.0));
        let (shaman, harmful) = (0x6000_0001, 0x8000_0002);
        let across = me + Vec3::new(12.0, 0.0, 0.0);
        c.world.objects.insert(
            shaman,
            creature(
                shaman,
                "Drudge Shaman",
                ac_world::object_desc_flags::ATTACKABLE,
                across,
            ),
        );
        c.world
            .objects
            .insert(harmful, bolt(harmful, across, me, 15.0));
        // Nothing else in hand, so both are eligible.
        assert!(c.autoplay_dodge(now));
        assert!(
            c.dodge.tracks[&harmful].dodged,
            "the step was taken for the fellow's bolt"
        );
        assert!(!c.dodge.tracks[&friendly].dodged);
    }

    /// The Mite Sentry on the roof of a building in 0xBDAF.
    const MITE: u32 = 0x8000_0301;

    /// A caster inside that building, 4.3 m under the mite, which stands at the returned point:
    /// the client, that point, the spell and its reach.
    fn under_a_mite_on_a_roof() -> (Client, Vec3, How, f32) {
        let block = 0xBDAF_0000u32;
        let origin = ac_world::landblock_origin(block);
        let mut c =
            crate::testkit::standing_in_the_field(20, 0xBDAF_0103, Vec3::new(181.0, 129.6, 92.1));
        let roof = Vec3::new(181.0, 129.6, 96.4);
        let mut mite = crate::testkit::creature(MITE, "Mite Sentry");
        mite.position = Some(ac_world::object::Position::new_flat(
            ac_world::outdoor_cell(block, roof),
            roof,
        ));
        c.world.objects.insert(MITE, mite);
        let (spell, sp) = c
            .assets
            .spell_table()
            .unwrap()
            .find_by_name("Shock Wave I")
            .map(|(id, sp)| (id, sp.clone()))
            .expect("Shock Wave I");
        let reach = spell_range(sp.base_range_constant, sp.base_range_mod, 0).max(6.0) * WITHIN;
        (c, origin + roof, How::Spell(spell), reach)
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_caster_under_a_creature_on_a_roof_walks_out_to_where_it_is_in_sight() {
        // A scenario caster stood under the mite "getting Mite Sentry in sight" for 30 s: the walk
        // went to the creature's position and the graph put that on the floor beneath it.
        let (mut c, at, how, reach) = under_a_mite_on_a_roof();
        let block = 0xBDAF_0000u32;
        let origin = ac_world::landblock_origin(block);
        assert!(!c.shot_clears(MITE, how), "no shot through the ceiling");
        let spot = c
            .vantage(MITE, at, reach, how)
            .expect("somewhere in sight of the roof")
            .at;
        assert!(spot.distance(at) <= reach, "within reach: {spot:?}");
        crate::testkit::stand(
            &mut c,
            ac_world::outdoor_cell(block, spot - origin),
            spot - origin,
        );
        assert!(
            c.shot_clears(MITE, how),
            "the shot clears from {:?}",
            spot - origin
        );
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_vantage_is_chosen_only_where_the_planner_has_a_way() {
        let (mut c, at, how, reach) = under_a_mite_on_a_roof();
        let to = c
            .vantage(MITE, at, reach, how)
            .expect("somewhere in sight of the roof");
        let spot = to.at;
        match c.plan_walk(to, AT_VANTAGE) {
            Planned::Route(r) => {
                let end = r.waypoints.last().expect("a route has an end").place.at;
                assert!(
                    end.distance(spot) <= AT_VANTAGE,
                    "ends at {end:?}, not {spot:?}"
                );
            }
            other => panic!("chose {spot:?}, which the planner has no way to: {other:?}"),
        }
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_refused_vantage_is_passed_for_the_next() {
        // The walk to the spot chosen to shoot the mite from gets nowhere for the slot's
        // give-up: that spot alone is passed, and the next ask walks to another.
        let (mut c, _, how, _) = under_a_mite_on_a_roof();
        let t0 = Instant::now();
        c.frame_at = t0;
        assert_eq!(c.autoplay_approach(MITE, "Mite Sentry", how), Did::Acting);
        let first = c.dodge.vantage.and_then(|(_, _, s)| s).expect("a spot");
        c.frame_at = t0 + crate::GIVE_UP_AFTER + Duration::from_secs(1);
        assert_eq!(c.autoplay_approach(MITE, "Mite Sentry", how), Did::Acting);
        assert_eq!(c.dodge.vantage_refused, vec![(MITE, first.at)]);
        assert_eq!(c.autoplay_approach(MITE, "Mite Sentry", how), Did::Acting);
        let next = c
            .dodge
            .vantage
            .and_then(|(_, _, s)| s)
            .expect("another spot");
        assert!(next.at.distance(first.at) > REPLAN_DISTANCE, "{next:?}");
        assert_eq!(
            c.going.as_ref().and_then(|g| g.goal.place()),
            Some(next),
            "walking to it"
        );
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_spot_chosen_for_a_longer_reach_is_not_kept_once_the_reach_is_cut() {
        // Blargerton on a hill by the Tusker Barracks (0xAD7D) at a Drudge Lurker 58 m off and 18 m
        // below: his arcs struck the slope, the reach was cut to 29 m, and the spot up the hill found
        // for the full reach was kept. He flipped every frame between it and closing in, 1048 times.
        let block = 0xAD7D_0000u32;
        let origin = ac_world::landblock_origin(block);
        let me = Vec3::new(55.6, 71.8, 45.8);
        let mut c =
            crate::testkit::standing_in_the_field(31, ac_world::outdoor_cell(block, me), me);
        c.world.player_guid = Some(crate::testkit::ME);
        let below = Vec3::new(62.1, 125.5, 28.4);
        const LURKER: u32 = 0x8000_0401;
        let mut lurker = crate::testkit::creature(LURKER, "Drudge Lurker");
        lurker.position = Some(ac_world::object::Position::new_flat(
            ac_world::outdoor_cell(block, below),
            below,
        ));
        c.world.objects.insert(LURKER, lurker);
        let (spell, _) = c
            .assets
            .spell_table()
            .unwrap()
            .find_by_name("Flame Arc III")
            .expect("Flame Arc III");
        let how = How::Spell(spell);
        let cap = 29.0;
        c.autoplay.closing = Some((LURKER, cap));
        let uphill = Vec3::new(55.5, 70.5, 47.0);
        let uphill = Place {
            at: origin + uphill,
            cell: ac_world::outdoor_cell(block, uphill),
        };
        c.dodge.vantage = Some((LURKER, origin + below, Some(uphill)));
        let t0 = Instant::now();
        let dt = 0.05;
        let (mut flips, mut last) = (0, None);
        let mut ready = false;
        for frame in 0..10 * 20 {
            let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
            ready = c.autoplay_approach(LURKER, "Drudge Lurker", how) == Did::Done;
            c.tick_player(crate::player::Input::default(), dt, now);
            let seen = c.autoplay.status.starts_with("closing");
            flips += usize::from(last.is_some_and(|l| l != seen));
            last = Some(seen);
            if ready {
                break;
            }
        }
        let at = c.player.as_ref().unwrap().world_position();
        assert!(ready, "still walking after 10 s, at {}", at - origin);
        assert!(flips < 20, "{flips} flips");
        assert!(
            at.distance(origin + below) <= cap,
            "{:.1} m off",
            at.distance(origin + below)
        );
        assert!(c.shot_clears(LURKER, how), "no shot from {}", at - origin);
    }

    /// A shot of ours at `at` that burst as the client first heard of it: stopped and hidden.
    fn burst_at(c: &mut Client, guid: u32, at: Vec3) {
        c.world.objects.insert(
            guid,
            ac_world::WorldObject {
                guid,
                name: "Shockwave".into(),
                physics_state: ac_world::object::PHYSICS_STATE_MISSILE,
                no_draw: true,
                position: Some(ac_world::object::Position::new_flat(
                    0x01F6_01FA,
                    at - ac_world::landblock_origin(0x01F6_01FA),
                )),
                ..Default::default()
            },
        );
    }

    #[test]
    fn two_shots_bursting_as_they_leave_one_spot_mark_it() {
        // +Scn Mage in 0x01F601FA cast Shock Wave I thirty times at a Swamp Rat 4.5 m off: each
        // projectile arrived stopped and hidden 1.2 m out, and the rat was never touched.
        let t0 = Instant::now();
        let mut c = crate::testkit::offline_client();
        crate::testkit::stand(&mut c, 0x01F6_01FA, Vec3::new(91.6, -61.63, -6.0));
        let me = c.my_position().unwrap();
        let rat = crate::testkit::standing_by(&mut c, 0x8000_0001, "Swamp Rat", -4.5);
        c.note_fired(64, rat.guid, t0);
        burst_at(&mut c, 0x8000_0100, me + Vec3::new(-1.1, -0.3, 1.2));
        c.learn_shot_speeds(t0 + Duration::from_millis(2_000));
        assert!(!c.is_dud_spot(me), "one burst could be a point-blank hit");
        c.note_fired(64, rat.guid, t0 + Duration::from_millis(3_000));
        burst_at(&mut c, 0x8000_0101, me + Vec3::new(-1.1, -0.3, 1.2));
        c.learn_shot_speeds(t0 + Duration::from_millis(5_000));
        assert!(c.is_dud_spot(me), "the second, the rat unhurt");
        assert!(
            !c.is_dud_spot(me + Vec3::new(2.0, 0.0, 0.0)),
            "a step away is not"
        );
        let said = c.drain_events().into_iter().any(
            |e| matches!(e, crate::Event::Noted(n) if n.starts_with("shot:") && n.contains("burst as it left")),
        );
        assert!(said, "the burst is noted");
        c.learn_shot_speeds(t0 + Duration::from_secs(70));
        assert!(!c.is_dud_spot(me), "kept a minute, not for good");
    }

    #[test]
    fn shots_that_burst_on_a_target_they_hurt_mark_nothing() {
        // Point-blank, a projectile strikes its target as it leaves: the same on the wire.
        let t0 = Instant::now();
        let mut c = crate::testkit::offline_client();
        crate::testkit::stand(&mut c, 0x01F6_01FA, Vec3::new(91.6, -61.63, -6.0));
        let me = c.my_position().unwrap();
        let rat = crate::testkit::standing_by(&mut c, 0x8000_0001, "Swamp Rat", -1.5);
        c.note_fired(64, rat.guid, t0);
        burst_at(&mut c, 0x8000_0100, me + Vec3::new(-1.1, 0.0, 1.2));
        c.learn_shot_speeds(t0 + Duration::from_millis(2_000));
        c.world.objects.get_mut(&rat.guid).unwrap().health = Some(0.6);
        c.note_fired(64, rat.guid, t0 + Duration::from_millis(3_000));
        burst_at(&mut c, 0x8000_0101, me + Vec3::new(-1.1, 0.0, 1.2));
        c.learn_shot_speeds(t0 + Duration::from_millis(5_000));
        assert!(!c.is_dud_spot(me), "the rat was hurt");
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_closed_door_stops_a_spell() {
        // "Spells cannot fly through doors": ACE flies them into a closed one, though it lets the
        // character walk through. The Holtburg Dungeon's door 0x701F6057 stands in 0x01F601FD.
        let mut c =
            crate::testkit::standing_in_the_field(27, 0x01F6_01FA, Vec3::new(91.0, -60.0, -6.0));
        let rat = crate::testkit::standing_by(&mut c, 0x8000_0001, "Swamp Rat", 7.0);
        let (spell, _) = c
            .assets
            .spell_table()
            .unwrap()
            .find_by_name("Shock Wave I")
            .map(|(id, sp)| (id, sp.clone()))
            .expect("Shock Wave I");
        let how = How::Spell(spell);
        assert!(c.shot_clears(rat.guid, how), "through the open doorway");
        let door = ac_world::WorldObject {
            guid: 0x701F_6057,
            name: "Door".into(),
            setup_id: 0x0200_024F,
            object_desc_flags: ac_world::object_desc_flags::DOOR,
            physics_state: 0x10018,
            position: Some(ac_world::object::Position {
                cell: 0x01F6_01FD,
                local: Vec3::new(94.75, -60.0, -6.0),
                rotation: glam::Quat::from_xyzw(
                    0.0,
                    0.0,
                    -std::f32::consts::FRAC_1_SQRT_2,
                    std::f32::consts::FRAC_1_SQRT_2,
                ),
            }),
            scale: 1.0,
            ..Default::default()
        };
        c.world.objects.insert(door.guid, door);
        assert!(!c.shot_clears(rat.guid, how), "not through the shut door");
        c.world.objects.get_mut(&0x701F_6057).unwrap().physics_state |=
            ac_world::object::PHYSICS_STATE_ETHEREAL;
        assert!(
            !c.shot_clears(rat.guid, how),
            "nor through its doorway open"
        );
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_caster_beside_its_target_with_nowhere_to_walk_casts() {
        // Blargerton in 0x01F60230 stood 20 s "getting Drudge Servant in sight" while the drudge,
        // 1.5 m off by our world, hit him: our test found no clear shot and no spot with one, and
        // the walk at it was done already. Here it is put where the test finds none (north).
        let origin = ac_world::landblock_origin(0x01F6_0000);
        let here = Vec3::new(229.8, 47212.8, 0.0) - origin;
        let mut c = crate::testkit::standing_in_the_field(27, 0x01F6_0230, here);
        let me = c.my_position().unwrap();
        let drudge = crate::testkit::standing_by(&mut c, 0x8000_0001, "Drudge Servant", 0.0);
        let at = me + Vec3::new(0.0, 1.5, 0.0);
        c.world.objects.get_mut(&drudge.guid).unwrap().position = Some(
            ac_world::object::Position::new_flat(0x01F6_0230, at - origin),
        );
        let (spell, _) = c
            .assets
            .spell_table()
            .unwrap()
            .find_by_name("Frost Arc III")
            .map(|(id, sp)| (id, sp.clone()))
            .expect("Frost Arc III");
        let how = How::Spell(spell);
        assert!(
            !c.shot_clears(drudge.guid, how),
            "the case: our test finds no clear shot"
        );
        assert_eq!(
            c.autoplay_approach(drudge.guid, "Drudge Servant", how),
            Did::Done,
            "the shot is thrown, not held for"
        );
        assert!(c.going.is_none(), "and no walk is left standing");
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_caster_where_its_shots_burst_with_nowhere_to_walk_gives_its_target_up() {
        // Blargerton cast 12 Shock Arcs at a Diamond Golem in a doorway from where two had burst
        // as they left, the door frame between: nothing of his lands from there, so none is cast.
        let origin = ac_world::landblock_origin(0x01F6_0000);
        let here = Vec3::new(229.8, 47212.8, 0.0) - origin;
        let mut c = crate::testkit::standing_in_the_field(27, 0x01F6_0230, here);
        let me = c.my_position().unwrap();
        let drudge = crate::testkit::standing_by(&mut c, 0x8000_0001, "Drudge Servant", 0.0);
        let at = me + Vec3::new(0.0, 1.5, 0.0);
        c.world.objects.get_mut(&drudge.guid).unwrap().position = Some(
            ac_world::object::Position::new_flat(0x01F6_0230, at - origin),
        );
        let (spell, _) = c
            .assets
            .spell_table()
            .unwrap()
            .find_by_name("Frost Arc III")
            .map(|(id, sp)| (id, sp.clone()))
            .expect("Frost Arc III");
        c.dodge.dud_spots.push((me, Instant::now()));
        let did = c.autoplay_approach(drudge.guid, "Drudge Servant", How::Spell(spell));
        assert!(
            matches!(did, Did::Blocked(_)),
            "given up, not thrown: {did:?}"
        );
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_bolt_at_a_creature_in_arms_reach_strikes_it_before_the_wall_behind() {
        // Blargerton in Tusker Barracks hit Tusker Guards 1.4 to 1.9 m off with Flame Bolt VI where
        // our test had 16 of 18 strike a wall: the flight ran on through the guard to its middle.
        let origin = ac_world::landblock_origin(0x5A48_0000);
        let here = Vec3::new(17341.02, 13765.18, -6.0) - origin;
        let mut c = crate::testkit::standing_in_the_field(41, 0x5A48_0159, here);
        let me = c.my_position().unwrap();
        let guard = crate::testkit::standing_by(&mut c, 0x8000_0001, "Tusker Guard", 0.0);
        // North-west, where the wall beside him had our bolt struck 1.3 m out: the guard, 1.4 m
        // round (setup 0x02000964), is in the way well before that.
        let a = 157.5f32.to_radians();
        let at = me + Vec3::new(a.cos(), a.sin(), 0.0) * 1.8;
        let o = c.world.objects.get_mut(&guard.guid).unwrap();
        o.setup_id = 0x0200_0964;
        o.scale = 1.0;
        o.position = Some(ac_world::object::Position::new_flat(
            0x5A48_0159,
            at - origin,
        ));
        let (spell, _) = c
            .assets
            .spell_table()
            .unwrap()
            .find_by_name("Flame Bolt VI")
            .map(|(id, sp)| (id, sp.clone()))
            .expect("Flame Bolt VI");
        assert!(c.shot_clears(guard.guid, How::Spell(spell)));
    }
}
