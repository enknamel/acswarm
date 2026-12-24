//! A squad hidden while its escort hunts a dungeon alone between jobs (docs/squad-design.md
//! section 13): he orders it into the dungeon (`Assignment::Hide`), and each member flies out
//! past its bounds and holds there, past every creature's awareness, in a cell of the dungeon
//! still, so his fellowship shares his XP with it (`leech_fellows`).

use std::time::Instant;

use glam::Vec3;

use super::assign::Assignment;
use super::escort::{JobPlace, JobStage};
use super::view::Mate;
use crate::autoplay::{Doing, Role, SquadIdle};
use crate::body::server_walk::reached;
use crate::{Client, Goal};

/// Metres past a dungeon's bounds its squad hides: past the widest creature awareness, 75 m
/// (`VisualAwarenessRange_Highest`, Monster_Awareness.cs:382), which ACE measures in 3D (:288).
pub(crate) const HIDE_PAST: f32 = super::hover::HOVER_ABOVE;

/// Where a squad hides for a dungeon whose geometry lies within `lo..hi` (world): over its
/// middle, [`HIDE_PAST`] above its top. Above, never below: a flight down sets down on each floor.
pub(crate) fn hide_spot(lo: Vec3, hi: Vec3) -> Vec3 {
    let mid = (lo + hi) / 2.0;
    Vec3::new(mid.x, mid.y, hi.z + HIDE_PAST)
}

/// Whether `cell` is a room of the dungeon of landblock `block`: one flown out past its bounds
/// keeps the cell it left by.
pub(crate) fn is_inside(cell: u32, block: u32) -> bool {
    cell & 0xFFFF_0000 == block & 0xFFFF_0000 && cell & 0xFFFF >= 0x100
}

impl Client {
    /// Whether his squad's member `m` is in the dungeon he has it hide in (`squad_hide`).
    pub(crate) fn is_hidden(&self, m: &Mate) -> bool {
        self.squad_hide().is_some_and(|b| is_inside(m.cell, b))
    }

    /// This member's way into the dungeon its escort has the squad hide in, as its errand, while
    /// it stands outside it: `hunt::entrance`, led to like any errand, never gone to alone.
    pub(crate) fn hide_errand(&self) -> Option<JobPlace> {
        let block = self.escort_leader()?.squad.hide?;
        let (pl, me) = (self.player.as_ref()?, self.my_position()?);
        if is_inside(pl.cell, block) {
            return None;
        }
        let way_in = crate::hunt::entrance(block, me.truncate())?;
        Some(JobPlace {
            cell: way_in.from_cell,
            at: way_in.from,
            hide: true,
            ..Default::default()
        })
    }

    /// Where his tied portal, summoned for the party, lands inside the dungeon the squad hides
    /// in, him outside it: the way in he leads it by, whatever the road to its own portal.
    pub(crate) fn summon_into_hide(&self) -> Option<ac_world::Place> {
        let block = self.squad_hide()?;
        let outside = !is_inside(self.player.as_ref()?.cell, block);
        let way = self.castable_summon()?;
        (outside && is_inside(way.exit.cell, block)).then_some(way.exit)
    }

    /// The dungeon (landblock, `xxyy0000`) an escort's squad hides in while he hunts alone,
    /// parked: his one order for every member (`Assignment::Hide`), kept by `watch_hide`.
    pub(crate) fn squad_hide(&self) -> Option<u32> {
        let team = &self.autoplay.config.team;
        (self.autoplay.squad_hide).filter(|_| team.enabled && team.role == Role::Escort)
    }

    /// Where he hunts: `Some(Some(block))` a dungeon (his hunting area's, else his ground's when
    /// a portal leads into it), `Some(None)` open ground, `None` with neither chosen.
    fn hunted_dungeon(&self) -> Option<Option<u32>> {
        use crate::hunt::Shape;
        // His drawn area as it is set now, on the job that leads the squad back in too
        // (`hunting_area` is none on any job): changed, the squad is led to the new one.
        let questing = self.is_pursuing() || self.autoplay.academy.active;
        let area = (self.autoplay.config.fight.area.as_ref()).filter(|_| !questing);
        if let Some(area) = area {
            return Some(match &area.shape {
                Shape::Dungeon { landblock, .. } => Some(landblock & 0xFFFF_0000),
                Shape::Outline { .. } => None,
            });
        }
        // A ground is named by its landblock's high half (`Ground::landblock`).
        let (ground, ..) = self.hunting_ground()?;
        let dungeon = ac_world::hunting::at(ground).is_some_and(|g| g.is_dungeon());
        Some(dungeon.then_some(ground << 16))
    }

    /// Whether `block` is a dungeon's own landblock, flat with no terrain to rise through: a
    /// body flown up out of one keeps its cell (`Player::fly`). Unknown with no world grid: yes.
    fn is_dungeon_block(&mut self, block: u32) -> bool {
        self.travel_terrain()
            .is_none_or(|(grid, _)| grid.is_dungeon_block(block))
    }

    /// Housekeeping: the dungeon `squad` hides in. With `SquadIdle::HideAndLeech`, parked or on no
    /// quest's job, flying allowed: the one he hunts if it lets every member in; else the last.
    pub(super) fn watch_hide(&mut self, squad: &[Mate]) {
        let team = &self.autoplay.config.team;
        // Halted, none; on the job that leads one back in, it stands (`is_out_of_hiding`).
        let idle = (self.autoplay.job.as_ref()).is_some_and(|j| match j.stage {
            JobStage::Park { .. } => true,
            JobStage::Halt { .. } => false,
            _ => j.quest.is_empty(),
        });
        let asked = team.while_hunting == SquadIdle::HideAndLeech
            && idle
            && self.movement_rules.limits().noclip;
        // An oath not heard yet lifts no order: one hidden recalled out at a login.
        if !asked || squad.is_empty() {
            self.autoplay.squad_hide = None;
            return;
        }
        let block = match self.hunted_dungeon() {
            Some(hunted) => hunted,
            None => self.autoplay.squad_hide,
        };
        // By the game's rules (`quest_chain::can_enter`): one member kept out, none is sent.
        let lets_in = |b: u32| {
            crate::hunt::entrance(b, glam::Vec2::ZERO).is_some()
                && (squad.iter()).all(|m| {
                    // A level not heard yet (0) judges nothing.
                    m.squad.level == 0
                        || ac_world::quest_chain::can_enter(b >> 16, m.squad.level, &m.squad.flags)
                })
        };
        let block = block.filter(|b| lets_in(*b));
        self.autoplay.squad_hide = block.filter(|b| self.is_dungeon_block(*b));
    }

    /// The dungeon (landblock) this squad member is ordered to hide in (`Assignment::Hide`).
    pub(crate) fn squad_hideout(&self) -> Option<u32> {
        match self.assignment()? {
            Assignment::Hide { cell } => Some(cell & 0xFFFF_0000),
            // Let down to the way in, it is taken (`hide_errand`).
            Assignment::Errand { errand } if errand.hide => self.escort_leader()?.squad.hide,
            _ => None,
        }
    }

    /// The hide spot of the dungeon `block` this member stands in (`hide_spot` of its collision's
    /// bounds), worked out once; `None` for a block that is no dungeon's own.
    fn hideout_spot(&mut self, block: u32) -> Option<Vec3> {
        if let Some((_, spot)) = self.autoplay.hide.filter(|(b, _)| *b == block) {
            return Some(spot);
        }
        let assets = self.assets.clone();
        let world = self.player.as_mut()?.collision(&assets, block)?;
        let (lo, hi) = world.bounds().filter(|_| world.dungeon)?;
        let spot = hide_spot(lo, hi);
        self.autoplay.hide = Some((block, spot));
        Some(spot)
    }

    /// Its escort `leader`'s hide order done: into his dungeon by its portal, then flown straight
    /// up and out past its bounds, and held there. True while ordered; false with flying refused.
    pub(crate) fn hide_for_escort(&mut self, leader: &Mate, now: Instant) -> bool {
        let Some(block) = self.squad_hideout() else {
            self.autoplay.hide = None;
            return false;
        };
        let (Some(me), Some(pl)) = (self.my_position(), self.player.as_ref()) else {
            return false;
        };
        let owner = self.step_owner();
        if !pl.is_indoors() || pl.landblock() != block {
            self.autoplay.hide = None;
            // Outside it under his order to hide (a word older than its login): never in alone, it
            // waits where it is to be led (a_member_ordered_to_hide_outside_its_dungeon_waits_*).
            if matches!(self.assignment(), Some(Assignment::Hide { .. })) {
                self.stop_going(Some(owner), "outside the dungeon it hides in");
                if self.is_follow_journey() {
                    self.cancel_travel();
                }
                let line = format!("waiting for {} to lead it in", leader.name);
                self.autoplay.say(Doing::Following, line);
                return true;
            }
            // Its portal, the way planned whole and flown high (`is_job_flown_high`).
            if !self.follow_into(block, &leader.name, me, now) {
                self.stop_going(Some(owner), "no way into the escort's dungeon");
                let line = format!("no way into the dungeon {} hunts", leader.name);
                self.autoplay.say(Doing::Following, line);
            }
            return true;
        }
        let Some(spot) = self.hideout_spot(block) else {
            self.stop_going(Some(owner), "no bounds to hide past");
            return true;
        };
        if !self.set_noclip(true) {
            return false;
        }
        if reached(me, spot, crate::travel::ARRIVE) {
            self.stop_going(Some(owner), "hidden past the dungeon's bounds");
            let line = format!("hidden out of reach while {} hunts", leader.name);
            self.autoplay.say(Doing::Following, line);
            return true;
        }
        if self.traveling() {
            self.cancel_travel();
        }
        // Straight up first, out through the ceiling: across inside it would pass every room.
        let to = match me.z < spot.z - 1.0 {
            true => Vec3::new(me.x, me.y, spot.z),
            false => spot,
        };
        // Named by the dungeon's block: flown out of its rooms the body keeps the cell it left by.
        let goal = Goal::At {
            place: ac_world::Place {
                at: to,
                cell: block,
            },
            within: ac_nav::steering::ARRIVE,
        };
        let _ = self.go(owner, goal, now);
        let line = format!(
            "flying out past the dungeon's bounds to hide for {}",
            leader.name
        );
        self.autoplay.say(Doing::Following, line);
        true
    }
}

#[cfg(test)]
mod tests;
