use std::time::Instant;

use super::server_walk::{reached, server_walk_over, standing_aside};
use super::standing::walk_start;
use crate::{dodge, player, Client, Standing};

/// What the character did this frame, for whoever draws it.
#[derive(Debug, Default)]
pub struct PlayerFrame {
    /// Position, look or pose changed: the model needs re-placing.
    pub dirty: bool,
    /// Part transforms from the current animation frame.
    pub pose: Option<Vec<glam::Mat4>>,
}

impl Client {
    pub(crate) fn tick_player(
        &mut self,
        input: player::Input,
        dt: f32,
        now: Instant,
    ) -> PlayerFrame {
        self.held_run = input.run;
        self.frame_at = now;
        // Where the body stands alive, for the corpse's spot: whatever autoplay is doing.
        if !self.is_dead() {
            if let Some(pl) = &self.player {
                let at = ac_world::Place {
                    at: pl.world_position(),
                    cell: pl.cell,
                };
                self.autoplay.recovery.alive_at = Some(at);
            }
        }
        // The user taking the controls ends an overland trip. Autoplay on, its journey is put
        // down for its row to walk on once the keys are let go, not read as no way there
        // (a_journey_put_down_while_the_player_steers_is_walked_on_once_the_keys_are_let_go).
        let manual = input.forward != 0.0 || input.strafe != 0.0;
        self.hand_on_keys = manual;
        if manual {
            self.hand_off_giving();
        }
        if manual && (self.traveling() || self.visiting().is_some()) {
            if self.autoplay.config.enabled {
                self.interrupt_travel("the player is steering");
            } else {
                tracing::info!("travel: cancelled, the user took over");
                self.cancel_travel();
            }
        }
        // A visit: the journey there, the walk up to the person, the use.
        // Before the journey's stretch is read, so a visit that takes over
        // from its journey walks this frame.
        if !manual {
            self.tick_visit(now);
        }
        // The stretch of the journey, if one is being made, walked by the slot.
        self.walk_journey(now);
        let travelling = self.traveling();
        let going = self.going_to();
        let walk_source = self.going.as_ref().map_or("hand", |g| g.owner.label());
        // A journey's stretch flown, there being no other way (`Travel.fly`).
        let fly_gaps = self.going.as_ref().is_some_and(|g| g.journey) && self.is_journey_flying();
        if !(fly_gaps && self.is_walk_flown_high()) {
            self.steering.fly_high = None;
        }
        // Held up in the air: it hovers where it is, its route kept, nothing steered.
        let aloft = self.is_held_aloft();
        // Player movement, camera, and reporting.
        if let Some(pl) = self.player.as_mut() {
            let mut input = input;
            self.walk_frame = None;
            pl.pace_cap = None;
            // Server-driven MoveTo (using something out of reach): run toward
            // the target until close enough, unless the user takes over.
            // Without one, the walk in the slot.
            if (self.move_to.is_none() && going.is_none()) || manual {
                self.steering.reset();
            }
            let me = pl.world_position();
            if self.steering.is_flying_leg(me) {
                self.steering.landing = self.steering.route.as_ref().and_then(|c| c.landing());
            }
            // Off a flown leg (landed, or the walk put down): the flying it turned on ends, but
            // over a trap plate it flies on to the crossing's landing first, nothing else steered.
            let crossing = if aloft {
                None
            } else {
                end_flight(&mut self.steering, pl)
            };
            // Each mover below caps this frame's step at its aim; keys and nothing steering, none.
            pl.step_cap = None;
            pl.climb_cap = None;
            pl.aim_z = None;
            // A sidestep out of a spell's way comes before every other
            // goal, for the moment it lasts; it ends when its time is
            // up, when it is reached, or when the user takes over.
            let dodging = match self.dodge_to {
                Some((target, until)) => {
                    let d = target - pl.world_position();
                    let reached = glam::Vec2::new(d.x, d.y).length() < dodge::STOP;
                    if manual || now >= until || reached {
                        self.dodge_to = None;
                        None
                    } else {
                        Some(target)
                    }
                }
                None => None,
            };
            {
                let mut source = "dodge";
                let goal = if let Some(target) = dodging {
                    // Straight there: the step was checked for room
                    // when it was chosen, and there is no time to plan.
                    let d = target - pl.world_position();
                    let flat = glam::Vec2::new(d.x, d.y);
                    if flat.length() > 1e-3 {
                        pl.heading = (-flat.x).atan2(flat.y);
                    }
                    // No step past the spot (docs/movement-plan.md).
                    pl.step_cap = Some(flat.length());
                    input.forward = 1.0;
                    input.run = true;
                    None
                } else {
                    source = match self.move_to {
                        Some(_) => "server walk",
                        None => walk_source,
                    };
                    match self.move_to {
                        Some(ac_world::object::MoveTarget::Object(g)) => self
                            .world
                            .objects
                            .get(&g)
                            .and_then(|o| o.display.or(o.position))
                            .map(|p| (ac_world::landblock_origin(p.cell) + p.local, 1.0, p.cell)),
                        Some(ac_world::object::MoveTarget::Position { cell, local }) => {
                            Some((ac_world::landblock_origin(cell) + local, 0.3, cell))
                        }
                        None => going.filter(|_| !aloft),
                    }
                };
                tracing::trace!(
                    "move: goal {goal:?} manual {manual} move_to {:?} travelling {}",
                    self.move_to,
                    travelling
                );
                // A server walk the server has answered for, walked all
                // the way, is over: nothing more is coming to end it.
                if dodging.is_none()
                    && server_walk_over(
                        self.move_to,
                        goal.map(|(at, stop, _)| (at, stop)),
                        pl.world_position(),
                        self.move_to_answered,
                    )
                {
                    tracing::debug!("server move-to over: there, and answered");
                    self.move_to = None;
                }
                if let Some(land) = crossing {
                    // Level to above the landing, then down onto it: never straight down here.
                    let high = glam::Vec3::new(land.x, land.y, land.z.max(me.z));
                    let flat = glam::Vec2::new(land.x - me.x, land.y - me.y).length();
                    let aim = if flat > ac_nav::steering::FLY_ARRIVE.0 {
                        high
                    } else {
                        land
                    };
                    fly_at(pl, &mut input, aim);
                } else if let Some((g, stop, goal_cell)) = goal {
                    // Whoever is steering says how far this frame may
                    // carry us; by default nothing does.
                    let d = g - pl.world_position();
                    let flat = glam::Vec2::new(d.x, d.y);
                    if !manual && pl.noclip && !self.steering.flying {
                        // Flying: straight there, up or down as needed,
                        // nothing in the way, and never past it; at the run,
                        // straight up too (a_flight_straight_up_climbs_at_the_run_not_the_walk).
                        input.run = true;
                        if flat.length() > stop {
                            pl.heading = (-flat.x).atan2(flat.y);
                            pl.step_cap = Some(flat.length());
                            input.forward = 1.0;
                        }
                        // Level with it at last, as `fly_at`: a portal's mouth is taken only on
                        // its height (a_flight_comes_level_with_a_goal_under_a_metre_above_it).
                        pl.climb_cap = Some(d.z.abs());
                        pl.aim_z = Some(g.z);
                        input.climb = (d.z / 0.3).clamp(-1.0, 1.0);
                    } else if !manual
                        && (self.steering.flying || !reached(pl.world_position(), g, stop))
                    {
                        // Flown, followed down to its landing, the goal in reach from the air or
                        // not (test: a_flown_walk_lands_though_its_goal_is_in_reach_from_the_air).
                        // Along the planned route only: the steering follows it, standing while
                        // it is planned and refusing when there is no way.
                        let goal_place = ac_world::Place {
                            at: g,
                            cell: goal_cell,
                        };
                        self.steering.grounded = !self.movement_rules.limits().noclip;
                        self.steering.fly_gaps = fly_gaps;
                        let mut standing = Standing {
                            player: pl,
                            pathfinder: &mut self.pathfinder,
                        };
                        let aim = self.steering.steer(&mut standing, goal_place, stop, now);
                        // A flown leg over a trap plate: flying from its rise to its landing.
                        let fly = self
                            .steering
                            .is_flying_leg(standing.player.world_position());
                        if fly && !standing.player.noclip {
                            self.steering.flying = standing.player.set_noclip(true);
                        }
                        // Steered off the flown leg this frame: landed, it walks this frame's
                        // step (a step flown on at the landing's height went into a ramp's rise).
                        end_flight(&mut self.steering, standing.player);
                        tracing::trace!(
                            target: "steer",
                            "at {:?} goal {g:?} aim {aim:?}",
                            standing.player.world_position()
                        );
                        // A server object is not in the geometry: physics walks through it;
                        // retail went round, so the aim goes round it in the corridor (`detour`).
                        let steered = aim;
                        // A server walk with no way there is let go, so the next report calls
                        // the use off; whoever wanted it reads what it was for.
                        if source == "server walk" && aim == ac_nav::Aim::NoWay {
                            self.server_walk_refused = match self.move_to.take() {
                                Some(ac_world::object::MoveTarget::Object(g)) => Some(g),
                                Some(ac_world::object::MoveTarget::Position { .. }) => {
                                    self.last_used
                                }
                                None => None,
                            };
                            tracing::info!("server move-to let go: no way to it");
                        }
                        let aim = match aim {
                            ac_nav::Aim::Go(at) if !fly => {
                                let me = pl.world_position();
                                let cap = pl.capsule();
                                let clutter = self
                                    .clutter
                                    .refresh(&self.world, me, |id| self.assets.setup(id).ok());
                                let course = self.steering.route.as_ref();
                                let pathfinder = &self.pathfinder;
                                let body: &player::Player = pl;
                                ac_nav::Aim::Go(ac_nav::obstacles::detour(
                                    clutter,
                                    me,
                                    at,
                                    &cap,
                                    |a, b| {
                                        course.is_some_and(|c| {
                                            c.is_in_corridor(a) && c.is_in_corridor(b)
                                        }) && pathfinder.can_walk(walk_start(body, a), b, cap)
                                    },
                                ))
                            }
                            standing => standing,
                        };
                        self.walk_frame = Some(crate::tally::WalkFrame {
                            at: now,
                            goal: g,
                            goal_cell,
                            source,
                            aim: match aim {
                                ac_nav::Aim::Go(at) => Some(at),
                                ac_nav::Aim::NoWay | ac_nav::Aim::Wait => None,
                            },
                            detoured: aim != steered,
                            route: self
                                .steering
                                .route
                                .as_ref()
                                .map(|r| (r.next, r.waypoints.len())),
                            wedged: pl.wedged(),
                            waiting: self.steering.is_waiting(),
                        });
                        // Standing is the whole of the answer to a wait or a no way: the mover
                        // sets off forward whatever the aim, keeping its old heading.
                        match aim {
                            ac_nav::Aim::NoWay | ac_nav::Aim::Wait => input.forward = 0.0,
                            ac_nav::Aim::Go(at) if fly && pl.noclip => fly_at(pl, &mut input, at),
                            ac_nav::Aim::Go(at) => {
                                let d = at - pl.world_position();
                                let flat = glam::Vec2::new(d.x, d.y);
                                if flat.length() > 1e-3 {
                                    pl.heading = (-flat.x).atan2(flat.y);
                                    pl.step_cap = Some(flat.length());
                                    pl.pace_cap = self.steering.pace();
                                    input.forward = 1.0;
                                    input.run = true;
                                }
                            }
                        }
                        // On a leader's route, no nearer him than the follow distance (`room`).
                        match self.steering.room {
                            Some(room) if room <= 0.0 => {
                                input.forward = 0.0;
                                input.climb = 0.0;
                            }
                            Some(room) => {
                                pl.step_cap = Some(pl.step_cap.map_or(room, |c| c.min(room)))
                            }
                            None => {}
                        }
                    }
                }
            }
            // Stamina caps the jump (ACE refuses nothing but retail
            // greyed the charge bar; we cap the power at what is left).
            pl.max_jump_power = player::max_jump_power(self.world.stats.vitals[1].current, 0.0);
            // The Jump skill drives the height, from the sheet at its current (buffed) value; every
            // character runs at the one rate, whatever its Run skill (`player::RUN_RATE`).
            let table = self.assets.skill_table().ok();
            let current = |stats: &ac_world::stats::PlayerStats, id: u32| {
                stats
                    .skill(id)
                    .map(|sk| stats.skill_value(sk, table.as_ref().and_then(|t| t.get(id))))
                    .unwrap_or(0)
            };
            let jump = current(&self.world.stats, ac_world::stats::skill::JUMP);
            if jump > 0 {
                pl.jump_skill = jump;
            }
            pl.run_rate = player::RUN_RATE;
            pl.speed_boost = self.speed_boost;
            pl.jump_height = self.jump_height;
            pl.set_limits(self.movement_rules.limits());
            if let Some(p) = self.pending_jump.take() {
                if !pl.noclip {
                    pl.jump(p);
                }
            }
            pl.update(&self.assets, &input, dt);
            if let Some(j) = pl.last_jump.take() {
                tracing::info!("jump power {:.2} velocity {:?}", j.power, j.velocity);
                self.session.send_action(
                    ac_net::messages::action::JUMP,
                    &ac_net::messages::jump(j.power, j.velocity.to_array(), 1),
                );
            }
            // One-shot motions the server broadcast for us (attacks, emotes).
            let mut cmds = Vec::new();
            if let Some(o) = self.world.player_mut() {
                while let Some(c) = o.commands.pop() {
                    cmds.push(c);
                }
            }
            for c in cmds {
                pl.play_command(&self.assets, c.command as u32, c.speed);
            }
            let pose = pl.animate(&self.assets, &input, dt);
            if pose.is_some() {
                pl.dirty = true;
            }
            let quiet = standing_aside(self.move_to, self.move_to_since, now);
            let mut ran_out = None;
            if !quiet && self.move_to.is_some() {
                tracing::debug!("server move-to timed out");
                ran_out = self.move_to.take();
            }
            let told = pl.told_server(&input);
            pl.report(&mut self.session, &told, now, quiet);
            // What went out, for the world to know the server's echo of
            // it by when it comes back after the character has been put
            // somewhere else.
            if let Some((cell, local)) = pl.take_sent() {
                self.world.player_reported(cell, local);
            }
            let dirty = pl.dirty;
            if pl.dirty {
                pl.dirty = false;
                if let Some(o) = self.world.player_mut() {
                    o.position = Some(ac_world::Position {
                        cell: pl.cell,
                        local: pl.local,
                        rotation: pl.rotation(),
                    });
                }
                self.world.walked();
            }
            // A server walk let go short of what it was walking to: the
            // use it was for is walked the rest of the way (see `visit`).
            if ran_out.is_some() {
                self.server_walk_ran_out(ran_out, now);
            }
            return PlayerFrame { dirty, pose };
        }
        PlayerFrame::default()
    }
}

/// Fly at `at`, a flown leg's waypoint: up or down first and level across only at its height, so
/// no stretch the server sweeps between two reports dips into the plate's reach.
fn fly_at(pl: &mut player::Player, input: &mut player::Input, at: glam::Vec3) {
    let d = at - pl.world_position();
    let flat = glam::Vec2::new(d.x, d.y);
    // No step past the aim, on the flat or the height (docs/movement-plan.md).
    pl.step_cap = Some(flat.length());
    pl.climb_cap = Some(d.z.abs());
    pl.aim_z = Some(at.z);
    // Eased over the last 0.3 m: a long frame at full climb overshoots the height.
    input.climb = (d.z / 0.3).clamp(-1.0, 1.0);
    input.forward = 0.0;
    // Up or down at the one run rate too (docs/movement-plan.md): at the walk's, 1.5 m/s.
    input.run = true;
    // Level across at its height, or set down on a floor over it, as low as it goes.
    let level = d.z.abs() < ac_nav::steering::FLY_ARRIVE.1 || (pl.is_set_down() && d.z < 0.0);
    if flat.length() > 0.05 && level {
        pl.heading = (-flat.x).atan2(flat.y);
        input.forward = flat.length().clamp(0.2, 1.0);
    }
}

/// Off a flown leg (landed, or the walk put down), the flying it turned on ends; over a trap
/// plate it flies on to the crossing's landing first: that landing, else `None`.
fn end_flight(steering: &mut ac_nav::Steering, pl: &mut player::Player) -> Option<glam::Vec3> {
    let me = pl.world_position();
    if !steering.flying || steering.is_flying_leg(me) {
        return None;
    }
    let over = ac_nav::fly_over::is_under_crossing(
        ac_world::Place {
            at: me,
            cell: pl.cell,
        },
        pl.capsule().radius,
    );
    let (flat, rise) = ac_nav::steering::FLY_ARRIVE;
    let landed = |l: &glam::Vec3| {
        glam::Vec2::new(l.x - me.x, l.y - me.y).length() <= flat && (l.z - me.z).abs() <= rise
    };
    let crossing = steering.landing.filter(|l| over && !landed(l));
    if crossing.is_none() {
        pl.set_noclip(false);
        steering.flying = false;
        steering.landing = None;
    }
    crossing
}
