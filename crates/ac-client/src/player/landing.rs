//! Flying let go of above the floor: flown down to it, never dropped (a fall's landing kills).

use glam::Vec3;

use super::{Input, Player, CLIMB_RATE};
use ac_scene::Assets;

/// Metres over one flown step's drop below which a landing body lets go: a fall that short lands
/// well under the 15.75 m/s past which ACE deals impact damage (Player_Move.cs:247).
const LAND_LET_GO: f32 = 0.5;
/// Metres a second a flying body descends at most: ACE hurts a landing past 15.75 m/s down
/// (11.25434 + 4.5, Player_Move.cs:252-262); 40 points at ~21 m/s killed a level-5.
pub(super) const MAX_DESCENT: f32 = 10.0;
/// Seconds a body stands still before it flies off its feet. Off a run, ACE runs on its physics
/// and gravity drops it (Player_Tick.cs:309): local ACE 2026-11-29, off at once died; 0.5 s, 1 s none.
const TAKEOFF_STILL: f32 = 1.0;

/// Metres a second up (down negative) a flying body climbs at `climb` (-1 to 1) at `speed`: a
/// share of its pace (`CLIMB_RATE`), never down faster than [`MAX_DESCENT`].
pub(super) fn climb_speed(climb: f32, speed: f32) -> f32 {
    (climb.clamp(-1.0, 1.0) * speed * CLIMB_RATE).max(-MAX_DESCENT)
}

impl Player {
    /// Fly, or stop flying. Flying ignores walls, floors and gravity;
    /// the server does not mind, since it takes the position the client
    /// reports (it runs its own collision only to notice what was
    /// touched, portals included) and counts the client as standing on
    /// the ground wherever it says it is. It refuses only a move that is
    /// both 50 m from the last and more than a landblock away, and
    /// crossing between two dungeons or two buildings' interiors in
    /// different landblocks. Stopping mid-air drops the character onto
    /// whatever is below.
    ///
    /// That is a server that takes the client's word for it. One that
    /// runs its own physics keeps the character at the wall it was
    /// flown into, so flying is only for a server that allows it.
    /// Flying is refused when the movement rules do not allow it
    /// ([`MovementLimits::noclip`](super::MovementLimits::noclip)): the server would keep the
    /// character where its own physics put it. Returns false then, and
    /// true whenever the character ends up as asked.
    pub fn set_noclip(&mut self, on: bool) -> bool {
        if on && !self.limits.noclip {
            // A follower whose leader is flying asks every tick; say it
            // once until the rules or the answer change.
            if !self.noclip_refused {
                tracing::warn!(
                    "flying refused: server-safe movement is on (Options, \"movement rules\")"
                );
                self.noclip_refused = true;
            }
            return false;
        }
        self.noclip_refused = false;
        if self.noclip == on {
            return true;
        }
        self.noclip = on;
        self.jump_charge = None;
        self.charge_pinned = false;
        self.landing = !on;
        if on {
            self.airborne = false;
            self.vz = 0.0;
        }
        self.moving = true;
        self.dirty = true;
        true
    }

    /// One step on its feet (or falling): still counted on while it neither steps nor falls.
    pub(super) fn count_still(&mut self, steering: bool, dt: f32) {
        self.still_for = match steering || self.airborne {
            true => 0.0,
            false => self.still_for + dt,
        };
    }

    /// Flying, still held on the floor it rose from till it has stood still `TAKEOFF_STILL`.
    pub(super) fn is_takeoff_held(&mut self, dt: f32) -> bool {
        if self.still_for >= TAKEOFF_STILL {
            return false;
        }
        self.still_for += dt;
        self.ground_velocity = Vec3::ZERO;
        self.moving = false;
        true
    }

    /// What the server hears of `input`: flying or coming down from it, no step. Told of a run, ACE
    /// moves the body by its own physics (Player_Tick.cs:309), dropping it by gravity to the ground.
    pub(crate) fn told_server(&self, input: &Input) -> Input {
        match self.noclip || self.landing {
            true => Input {
                forward: 0.0,
                strafe: 0.0,
                ..*input
            },
            false => *input,
        }
    }

    /// Flying let go of: flown straight down at the run's climb rate onto the floor itself, let go
    /// only there, never a step of falling; with no floor known under it, let go.
    pub(super) fn land(&mut self, assets: &Assets, dt: f32) -> bool {
        let down = Input {
            climb: -1.0,
            run: true,
            ..Input::default()
        };
        let speed = self.pace(&down);
        let me = self.world_position();
        let drop = (speed * CLIMB_RATE).min(MAX_DESCENT) * dt + LAND_LET_GO;
        // Higher up than the floor search reaches (30 m), the open ground under it.
        let floor = (self.ground_height(assets, me.x, me.y, me.z))
            .or_else(|| self.terrain_height(me.x, me.y));
        if let Some(z) = floor.filter(|z| me.z - z <= drop) {
            // Flown the last of the way onto the floor itself: let go there, nothing to fall.
            self.climb_cap = Some((me.z - z).max(0.0));
            self.fly(assets, &down, Vec3::ZERO, speed, dt);
        }
        if floor.is_none_or(|z| me.z - z <= drop) {
            // On the floor, or none known under it at all: gravity settles it.
            self.landing = false;
            self.airborne = true;
            self.vz = 0.0;
            self.air_velocity = Vec3::ZERO;
            self.moving = true;
            self.dirty = true;
            return true;
        }
        self.climb_cap = None;
        self.fly(assets, &down, Vec3::ZERO, speed, dt)
    }
}

#[cfg(test)]
mod tests {
    use super::super::MovementRules;
    use super::*;

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn flying_let_go_of_high_up_comes_down_flying_and_never_falls() {
        // Live 2026-11-27: three of the squad let go 60-80 m over their corpses and died of the fall.
        let mut c =
            crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 84.0, 0.0));
        c.movement_rules = MovementRules::Unrestricted;
        let me = c.my_position().unwrap();
        let ground = c.assets.world_grid().unwrap().height_at(me.truncate());
        let now = std::time::Instant::now();
        let dt = 0.05;
        c.tick_player(Input::default(), dt, now);
        assert!(c.set_noclip(true));
        let o = ac_world::landblock_origin(0xA9B4_0019);
        c.player.as_mut().unwrap().local = Vec3::new(me.x, me.y, ground + 60.0) - o;
        assert!(c.set_noclip(false));
        // Fallen: dropped with neither flying nor coming down flying, as gravity drops it.
        let mut fallen = 0.0f32;
        let mut was = c.my_position().unwrap().z;
        for i in 1..=20 * 20 {
            let at = now + std::time::Duration::from_secs_f32(dt * i as f32);
            c.tick_player(Input::default(), dt, at);
            let z = c.my_position().unwrap().z;
            let pl = c.player.as_ref().unwrap();
            if !pl.noclip && !pl.landing {
                fallen += (was - z).max(0.0);
            }
            // Flown all the way onto the floor: never a step of falling, however short.
            let floor = pl.terrain_height(me.x, me.y).unwrap_or(z);
            let flown = pl.noclip || pl.landing;
            assert!(flown || z - floor < 0.05, "let go {:.2} m up", z - floor);
            was = z;
        }
        assert!(fallen < 2.0, "fell {fallen} m");
        let pl = c.player.as_ref().unwrap();
        let ground = pl.terrain_height(me.x, me.y).expect("the field's ground");
        assert!(
            (was - ground).abs() < 0.5,
            "at {was}, the ground at {ground}"
        );
        assert!(!c.is_aloft(), "still in the air");
    }

    /// The forward commands of the MoveToStates queued so far (0 for none), in order.
    fn forwards_told(c: &crate::Client) -> Vec<u32> {
        let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let move_to = ac_net::messages::action::MOVE_TO_STATE;
        (c.session.queued().iter())
            .filter(|(_, b)| b.len() >= 16 && word(b, 0) == 0xF7B1 && word(b, 8) == move_to)
            .map(|(_, b)| word(b, 12) & 0x4)
            .collect()
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_body_flown_forward_tells_the_server_of_no_step() {
        // Live 2026-11-29: six of the squad died of impact flying a leg; on local ACE a probe flown
        // 100 m level, 89 m up, took "20 points of massive impact damage" mid-air and died.
        let mut c =
            crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 84.0, 0.0));
        c.movement_rules = MovementRules::Unrestricted;
        let now = std::time::Instant::now();
        let dt = 0.05;
        let run = Input {
            forward: 1.0,
            run: true,
            ..Input::default()
        };
        c.tick_player(run, dt, now);
        assert!(
            forwards_told(&c).iter().any(|f| *f != 0),
            "walked and never said so"
        );
        assert!(c.set_noclip(true));
        let flown = forwards_told(&c).len();
        for i in 1..=40 {
            let at = now + std::time::Duration::from_secs_f32(dt * i as f32);
            c.tick_player(run, dt, at);
        }
        assert!(c.player.as_ref().unwrap().noclip, "not flying");
        let told = forwards_told(&c);
        assert!(told.len() > flown, "flew off and never said it stopped");
        assert!(
            told[flown..].iter().all(|f| *f == 0),
            "told the server it ran: {told:?}"
        );
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_body_flies_off_its_feet_only_once_it_has_stood_still() {
        // Local ACE 2026-11-29: flown straight up off a run, the probe died 85 m up of impact.
        let mut c =
            crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 84.0, 0.0));
        c.movement_rules = MovementRules::Unrestricted;
        let now = std::time::Instant::now();
        let dt = 0.05;
        let at = |i: u32| now + std::time::Duration::from_secs_f32(dt * i as f32);
        let run = Input {
            forward: 1.0,
            run: true,
            ..Input::default()
        };
        for i in 0..20 {
            c.tick_player(run, dt, at(i));
        }
        let off = c.my_position().unwrap().z;
        assert!(c.set_noclip(true));
        let up = Input {
            climb: 1.0,
            run: true,
            ..Input::default()
        };
        // Still on the floor it ran on till it has stood there; then up.
        let held = (TAKEOFF_STILL / dt) as u32 - 2;
        for i in 20..20 + held {
            c.tick_player(up, dt, at(i));
            let z = c.my_position().unwrap().z;
            assert!(z - off < 0.01, "flew {:.1} m up off a run", z - off);
        }
        for i in 20 + held..20 + held + 40 {
            c.tick_player(up, dt, at(i));
        }
        let z = c.my_position().unwrap().z;
        assert!(z - off > 2.0, "never flew up: {:.1} m", z - off);
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_body_coming_down_from_flying_never_jumps() {
        // Live: the portal mouth's jump (travel::mouth) went out while he came down from flying;
        // ACE took its velocity and fell him by gravity (Player_Tick.cs:309) till he touched
        // ground at its terminal speed: 94 points to him, death to the squad's level 45s.
        let mut c =
            crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 84.0, 0.0));
        c.movement_rules = MovementRules::Unrestricted;
        let me = c.my_position().unwrap();
        let ground = c.assets.world_grid().unwrap().height_at(me.truncate());
        let now = std::time::Instant::now();
        let dt = 0.05;
        c.tick_player(Input::default(), dt, now);
        assert!(c.set_noclip(true));
        let o = ac_world::landblock_origin(0xA9B4_0019);
        c.player.as_mut().unwrap().local = Vec3::new(me.x, me.y, ground + 60.0) - o;
        assert!(c.set_noclip(false));
        // Stamina to jump with: with none every jump is refused, landing or not.
        c.world.stats.vitals[1].current = 100;
        let mut came_down = false;
        for i in 1..=20 * 20 {
            let at = now + std::time::Duration::from_secs_f32(dt * i as f32);
            c.tick_player(Input::default(), dt, at);
            let pl = c.player.as_mut().unwrap();
            let up = pl.world_position().z - ground;
            if up > 2.0 {
                assert!(!pl.jump(1.0), "jumped {up:.0} m up, coming down");
            }
            came_down |= up < 1.0;
        }
        assert!(came_down, "never came down");
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_body_flown_down_meets_the_ground_slower_than_the_server_hurts() {
        // Live 2026-11-28: Squad I came down flying at ~20 m/s and took 40 points of impact.
        let mut c =
            crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 84.0, 0.0));
        c.movement_rules = MovementRules::Unrestricted;
        let me = c.my_position().unwrap();
        let ground = c.assets.world_grid().unwrap().height_at(me.truncate());
        let now = std::time::Instant::now();
        let dt = 0.05;
        c.tick_player(Input::default(), dt, now);
        assert!(c.set_noclip(true));
        let o = ac_world::landblock_origin(0xA9B4_0019);
        c.player.as_mut().unwrap().local = Vec3::new(me.x, me.y, ground + 60.0) - o;
        // Flown straight down at the run, then let go of: the landing's own way down too.
        let down = Input {
            climb: -1.0,
            run: true,
            ..Input::default()
        };
        let (mut was, mut fastest) = (c.my_position().unwrap().z, 0.0f32);
        for i in 1..=30 * 20 {
            let at = now + std::time::Duration::from_secs_f32(dt * i as f32);
            if i == 40 {
                assert!(c.set_noclip(false));
            }
            let input = if i < 40 { down } else { Input::default() };
            c.tick_player(input, dt, at);
            let z = c.my_position().unwrap().z;
            fastest = fastest.max((was - z) / dt);
            was = z;
        }
        assert!(fastest < 15.0, "came down at {fastest:.1} m/s");
        assert!(!c.is_aloft(), "still in the air at {was}");
    }
}
