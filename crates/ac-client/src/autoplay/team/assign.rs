//! The escort's job is its squad's one controller (docs/intent-tree.md): each tick it gives every
//! member its goal, an [`Assignment`] said on his board word (`SquadWord::assigned`). A member
//! does its assignment and nothing else for the job; it only reports what it needs (errand, body,
//! buffs), which the controller reads to decide. Heard none on a job, it holds where it is.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::escort::{JobPlace, JobStage};
use crate::Client;

/// A squad member's goal for its escort's job, as he assigns it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Assignment {
    /// Go to the job's gathering spot, at its height, and wait there for him.
    Gather { cell: u32, at: Vec3 },
    /// Stand at this lifestone: the squad parked or halted.
    Stand { cell: u32, at: Vec3 },
    /// Into the dungeon of landblock `cell` he hunts alone, then flown out past its bounds and
    /// held there, out of every creature's reach, sharing his XP (section 13).
    Hide { cell: u32 },
    /// Hold where it is, aloft if flying: he comes back to the squad from his death.
    Hold,
    /// Walk his route after him: a hunt's source, a dungeon, or flying refused.
    Follow,
    /// To `errand` by the planner's route, then out of reach above it till let down.
    Hover { errand: JobPlace },
    /// Down from the hover to `above` metres over `errand`, within his protections' reach, held
    /// there till he has them up on it; then sent on down (`Errand`): unprotected it dies at once.
    Protect { errand: JobPlace, above: f32 },
    /// Down to `errand`, its own, and do it (pick up, hand in, its body): he stands at it clear.
    Errand { errand: JobPlace },
}

impl Client {
    /// The escort's assignment for each member of his squad this tick, by name: the job's stage
    /// decides; at Work, every member goes to the one errand the job leads to (`errand_ahead`).
    pub(crate) fn assignments(&self) -> Vec<(String, Assignment)> {
        let Some(job) = self.autoplay.job.as_ref() else {
            return Vec::new();
        };
        // Out of reach is flown, over an errand outdoors; a hunt is fought at, beside him.
        let flown = self.movement_rules.limits().noclip;
        let errand = (self.errand_ahead()).filter(|e| flown && e.is_pickup_outdoors());
        let down = self.member_let_down();
        let hide = self.squad_hide();
        // The way in to hide, where none hovers over it: taken beside him, stood at it.
        let way_in = self.errand_ahead().filter(|e| e.hide);
        let beside = |m: &super::view::Mate| {
            self.is_at_errand()
                && (self.my_position())
                    .is_some_and(|me| m.world.distance(me) <= crate::plan::ESCORT_BEHIND)
        };
        // With one let down to its body, each with a body at that spot goes down to its own with
        // it (the user, 2026-12-24: in parallel where they are close together).
        let place = |e: &JobPlace| ac_world::Place {
            cell: e.cell,
            at: e.at,
        };
        let body_here = |m: &super::view::Mate| {
            let (to, mine) = (errand.as_ref()?, m.squad.errand.as_ref()?);
            let one = crate::recovery::Recovery::is_one_spot(place(to), place(mine));
            (down.is_some() && to.corpse && mine.corpse && m.health > 0.0 && one)
                .then(|| mine.clone())
        };
        let of = |m: &super::view::Mate| match &job.stage {
            // Hidden in the dungeon he hunts, it stays hidden whatever the stage; one outside it
            // stands at the stone till led in (a_member_outside_his_dungeon_is_stood_at_the_stone).
            _ if self.is_hidden(m) => Assignment::Hide {
                cell: hide.unwrap_or(m.cell),
            },
            JobStage::Park { cell, at } | JobStage::Halt { cell, at, .. } => Assignment::Stand {
                cell: *cell,
                at: *at,
            },
            _ if self.autoplay.escort_returning => Assignment::Hold,
            JobStage::Gather { cell, at } => Assignment::Gather {
                cell: *cell,
                at: self.gathering_aloft(*cell, *at),
            },
            JobStage::Fetch { .. } => Assignment::Follow,
            JobStage::Work => match &errand {
                Some(e) if down.as_deref() == Some(m.name.as_str()) => match self.protect_height(m)
                {
                    Some(above) => Assignment::Protect {
                        errand: e.clone(),
                        above,
                    },
                    None => Assignment::Errand { errand: e.clone() },
                },
                Some(e) => match body_here(m) {
                    Some(errand) => Assignment::Errand { errand },
                    None => Assignment::Hover { errand: e.clone() },
                },
                None => match way_in.clone().filter(|_| beside(m)) {
                    Some(errand) => Assignment::Errand { errand },
                    None => Assignment::Follow,
                },
            },
        };
        (self.squad().into_iter())
            .map(|m| (m.name.clone(), of(m)))
            .collect()
    }

    /// This member's assignment from the escort it follows, as he said it: `None` with no escort,
    /// or none said for it yet.
    pub(crate) fn assignment(&self) -> Option<Assignment> {
        let me = &self.world.stats.name;
        let leader = self.escort_leader()?;
        (leader.squad.assigned.iter())
            .find(|(n, _)| n == me)
            .map(|(_, a)| a.clone())
    }
}

impl Assignment {
    /// Whether `other` is the same order: the same kind of goal at the same place (an errand
    /// hovered over, protected at and come down to is one).
    pub(crate) fn is_same_order(&self, other: &Assignment) -> bool {
        use Assignment::*;
        let key = |a: &Assignment| match a {
            Gather { cell, at } => (0, *cell, *at),
            Stand { cell, at } => (1, *cell, *at),
            Hold => (2, 0, Vec3::ZERO),
            Hide { cell } => (5, *cell, Vec3::ZERO),
            Follow => (3, 0, Vec3::ZERO),
            Hover { errand } | Protect { errand, .. } | Errand { errand } => {
                (4, errand.cell, errand.at)
            }
        };
        let (a, b) = (key(self), key(other));
        a.0 == b.0 && a.1 == b.1 && a.2.distance(b.2) < 1.0
    }
}

#[cfg(test)]
impl Assignment {
    /// What a stage alone assigns, no errand at Work: for tests that say a leader's word by hand.
    pub(crate) fn of_stage(stage: &JobStage) -> Assignment {
        match stage {
            JobStage::Park { cell, at } | JobStage::Halt { cell, at, .. } => Assignment::Stand {
                cell: *cell,
                at: *at,
            },
            JobStage::Gather { cell, at } => Assignment::Gather {
                cell: *cell,
                at: *at,
            },
            JobStage::Fetch { .. } | JobStage::Work => Assignment::Follow,
        }
    }
}

#[cfg(test)]
mod tests;
