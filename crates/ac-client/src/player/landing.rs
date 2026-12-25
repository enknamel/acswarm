//! Flying let go of above the floor: flown down to it, never dropped (a fall's landing kills).

use glam::Vec3;

use super::{Input, Player, CLIMB_RATE};
use ac_scene::Assets;

/// Seconds a body stands still before it flies off its feet. Off a run, ACE runs on its physics
/// and gravity drops it (Player_Tick.cs:309): local ACE 2026-11-29, off at once died; 0.5 s, 1 s none.
const TAKEOFF_STILL: f32 = 1.0;
/// Metres over the floor a body flown down stops at, held still, before it sets down.
const SET_DOWN_FROM: f32 = 1.5;
/// Seconds held there: ACE hurts a body landing past 15.75 m/s down (Player_Move.cs:252-262), and
/// squad members flown down at 25 m/s died of it (local ACE 2026-12-02, live 2026-12-01).
const SET_DOWN_STILL: f32 = 1.0;
/// Metres a second down the last of the way onto the floor.
const SET_DOWN_SPEED: f32 = 2.0;
/// Metres a second down at most, at any height: under ACE's 15.75 that hurts (Player_Move.cs:259).
/// ACE's body runs ahead of the reports: Squad C, 20 m up by them, hit at 22 m/s (live 2026-12-02).
pub(super) const SAFE_DESCENT: f32 = 12.0;

/// Metres a second up (down negative) a flying body climbs at `climb` (-1 to 1) at `speed`: up a
/// share of its pace (`CLIMB_RATE`), down at the whole of it (the user, 2026-11-29). ACE hurts past
/// 15.75 m/s down (Player_Move.cs:252-262) in its own physics' velocity, which flying never sets.
pub(super) fn climb_speed(climb: f32, speed: f32) -> f32 {
    let climb = climb.clamp(-1.0, 1.0);
    climb * speed * if climb > 0.0 { CLIMB_RATE } else { 1.0 }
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
    /// Put down somewhere new (a teleport): it stands still [`TAKEOFF_STILL`] there before flying.
    pub(crate) fn restart_takeoff_hold(&mut self) {
        self.still_for = 0.0;
    }

    /// Flying, and still waiting out `TAKEOFF_STILL` on the floor it rises from.
    pub(crate) fn is_takeoff_pending(&self) -> bool {
        self.noclip && self.still_for < TAKEOFF_STILL
    }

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

    /// Flying let go of: flown straight down at the run's pace, set down onto the floor itself
    /// (`set_down`), let go only there, never a step of falling; with no floor known, let go.
    pub(super) fn land(&mut self, assets: &Assets, dt: f32) -> bool {
        let down = Input {
            climb: -1.0,
            run: true,
            ..Input::default()
        };
        let speed = self.pace(&down);
        let me = self.world_position();
        // Higher up than the floor search reaches (30 m), the open ground under it.
        let floor = (self.ground_height(assets, me.x, me.y, me.z))
            .or_else(|| self.terrain_height(me.x, me.y));
        if floor.is_none_or(|z| me.z - z <= 0.02) {
            // Flown onto the floor (`set_down`), or none known under it at all: gravity settles it.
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

    /// The height step `dz` (down) of a flight to `at` (its new spot on the flat): over the floor
    /// it flies to, stopped [`SET_DOWN_FROM`] above, held [`SET_DOWN_STILL`], then set down slowly.
    pub(super) fn set_down(&mut self, assets: &Assets, at: Vec3, dz: f32, dt: f32) -> f32 {
        let floor = (self.ground_height(assets, at.x, at.y, at.z))
            .or_else(|| self.terrain_height(at.x, at.y));
        let Some(floor) = floor else {
            return dz;
        };
        // A floor flown through to one under it (a dungeon's, a roof) is no landing.
        let near = crate::body::movement::SAME_FLOOR;
        if self.aim_z.is_some_and(|z| (z - floor).abs() > near) {
            self.held_over_floor = 0.0;
            return dz;
        }
        let above = (at.z - floor).max(0.0);
        if above > SET_DOWN_FROM + 0.05 {
            self.held_over_floor = 0.0;
            return dz.max(SET_DOWN_FROM - above);
        }
        if self.held_over_floor < SET_DOWN_STILL {
            self.held_over_floor += dt;
            return 0.0;
        }
        self.set_down = above <= 0.01;
        dz.max(-SET_DOWN_SPEED * dt).max(-above)
    }

    /// Flying, set down on the floor it flew down to: it goes no lower.
    pub fn is_set_down(&self) -> bool {
        self.noclip && self.set_down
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

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_body_flown_down_stops_over_the_floor_holds_and_sets_down_slowly() {
        // Local ACE 2026-12-02: squad members flown down at 25 m/s onto a portal's mouth took 30-35
        // impact damage at 50 health and died; ACE hurts past 15.75 m/s down (Player_Move.cs:259).
        let mut c =
            crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 84.0, 0.0));
        c.movement_rules = MovementRules::Unrestricted;
        let me = c.my_position().unwrap();
        let now = std::time::Instant::now();
        let dt = 0.05;
        c.tick_player(Input::default(), dt, now);
        assert!(c.set_noclip(true));
        let o = ac_world::landblock_origin(0xA9B4_0019);
        let ground = c.assets.world_grid().unwrap().height_at(me.truncate());
        c.player.as_mut().unwrap().local = Vec3::new(me.x, me.y, ground + 60.0) - o;
        assert!(c.set_noclip(false));
        let mut trace = vec![ground + 60.0];
        for i in 1..=20 * 20 {
            let at = now + std::time::Duration::from_secs_f32(dt * i as f32);
            c.tick_player(Input::default(), dt, at);
            trace.push(c.my_position().unwrap().z);
        }
        let pl = c.player.as_ref().unwrap();
        let floor = pl.terrain_height(me.x, me.y).expect("the field's ground");
        let last = *trace.last().unwrap();
        assert!(
            (last - floor).abs() < 0.05,
            "at {last}, the floor at {floor}"
        );
        let (mut held, mut fastest_low) = (0.0f32, 0.0f32);
        for w in trace.windows(2) {
            let speed = (w[0] - w[1]) / dt;
            let up = w[0] - floor;
            assert!(speed <= SAFE_DESCENT + 0.01, "{speed} m/s down {up} m up");
            if w[0] - floor <= SET_DOWN_FROM + 0.1 {
                fastest_low = fastest_low.max(speed);
                held += if speed.abs() < 1e-3 && w[1] - floor > 0.5 {
                    dt
                } else {
                    0.0
                };
            }
        }
        assert!(held >= SET_DOWN_STILL - dt, "held {held} s over the floor");
        assert!(
            fastest_low <= SET_DOWN_SPEED + 0.01,
            "set down at {fastest_low} m/s"
        );
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_body_flown_down_by_the_players_own_key_goes_through_the_floor() {
        // Live 2026-12-24: flying by hand, the descend key set the body down on the ground and
        // held it there; only a row's flight is set down, the player's goes where it is flown.
        let mut c =
            crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 84.0, 0.0));
        c.movement_rules = MovementRules::Unrestricted;
        let now = std::time::Instant::now();
        let dt = 0.05;
        c.tick_player(Input::default(), dt, now);
        assert!(c.set_noclip(true));
        let me = c.my_position().unwrap();
        let floor = c.assets.world_grid().unwrap().height_at(me.truncate());
        let o = ac_world::landblock_origin(0xA9B4_0019);
        c.player.as_mut().unwrap().local = Vec3::new(me.x, me.y, floor + 3.0) - o;
        let fly = |c: &mut crate::Client, dive: bool, from: u32| {
            let down = Input {
                climb: -1.0,
                dive,
                ..Input::default()
            };
            for i in from..from + 20 * 6 {
                let at = now + std::time::Duration::from_secs_f32(dt * i as f32);
                c.tick_player(down, dt, at);
            }
            c.my_position().unwrap().z
        };
        // A row's flight is set down on the floor and stays; the key's goes on down through it.
        let set_down = fly(&mut c, false, 1);
        let stays = fly(&mut c, false, 200);
        assert!((set_down - stays).abs() < 0.01 && set_down > floor - 5.0);
        let under = fly(&mut c, true, 400);
        assert!(
            under < set_down - 10.0,
            "at {under}, set down at {set_down}"
        );
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_flying_body_comes_down_no_faster_than_ace_lets_it_land() {
        // Down at the full move speed (the user, 2026-11-29), the body ACE runs ahead of our reports
        // hit the ground first: Squad C died three times landing (live 2026-12-02).
        let mut c =
            crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 84.0, 0.0));
        c.movement_rules = MovementRules::Unrestricted;
        let me = c.my_position().unwrap();
        let ground = c.assets.world_grid().unwrap().height_at(me.truncate());
        let now = std::time::Instant::now();
        let dt = 0.05;
        // Stood still past the take-off's hold first (`TAKEOFF_STILL`).
        for i in 0..30 {
            c.tick_player(
                Input::default(),
                dt,
                now + std::time::Duration::from_millis(50 * i),
            );
        }
        let now = now + std::time::Duration::from_secs(2);
        assert!(c.set_noclip(true));
        let o = ac_world::landblock_origin(0xA9B4_0019);
        let down = Input {
            climb: -1.0,
            run: true,
            ..Input::default()
        };
        let pace = SAFE_DESCENT;
        // Flown down by the climb key, then let go of and landed: each a second, at the safe pace.
        for (what, input, flying) in [("flown", down, true), ("landed", Input::default(), false)] {
            c.player.as_mut().unwrap().local = Vec3::new(me.x, me.y, ground + 80.0) - o;
            assert!(c.set_noclip(flying) || !flying);
            let was = c.my_position().unwrap().z;
            for i in 1..=20 {
                let at = now + std::time::Duration::from_secs_f32(dt * i as f32);
                c.tick_player(input, dt, at);
            }
            let fell = was - c.my_position().unwrap().z;
            assert!(
                (fell - pace).abs() < 0.5,
                "{what} {fell:.1} m in 1 s, not {pace:.1}"
            );
            assert!(c.set_noclip(true));
        }
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_body_put_down_by_a_teleport_stands_still_before_it_flies_off() {
        // Live: Squad C stood still 7 s before a portal, came out and flew at once; ACE's body,
        // never stood still in the new place, landed hard and killed it three times.
        let mut c =
            crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 84.0, 0.0));
        c.movement_rules = MovementRules::Unrestricted;
        let now = std::time::Instant::now();
        let dt = 0.05;
        for i in 0..60 {
            c.tick_player(
                Input::default(),
                dt,
                now + std::time::Duration::from_millis(50 * i),
            );
        }
        let now = now + std::time::Duration::from_secs(3);
        c.hear_teleport(now);
        assert!(c.set_noclip(true));
        let up = Input {
            climb: 1.0,
            run: true,
            ..Input::default()
        };
        let was = c.my_position().unwrap().z;
        for i in 1..=18 {
            c.tick_player(
                up,
                dt,
                now + std::time::Duration::from_secs_f32(dt * i as f32),
            );
        }
        let rose = c.my_position().unwrap().z - was;
        assert!(rose.abs() < 0.01, "off {rose:.1} m within 0.9 s of landing");
        for i in 19..=40 {
            c.tick_player(
                up,
                dt,
                now + std::time::Duration::from_secs_f32(dt * i as f32),
            );
        }
        assert!(c.my_position().unwrap().z - was > 1.0, "never took off");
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
}
