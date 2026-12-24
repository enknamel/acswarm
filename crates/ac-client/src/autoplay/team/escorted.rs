//! A squad member's side of its escort's jobs (`escort`, docs/squad-design.md section 10): what it
//! says on the board, the job taken up once sworn, released to its own errand when the escort
//! stands at it, and standing at the lifestone while parked or halted.

use std::time::Instant;

use super::escort::{EscortJob, JobPlace, SquadWord};
use super::view::Mate;
use crate::autoplay::growth::pursuit::PursuitStep;
use crate::autoplay::Duty;
use crate::autoplay::{Doing, Role};
use crate::body::server_walk::reached;
use crate::Client;

/// Enchantment time is said in whole steps of this (seconds): a word unchanged between steps
/// compares equal, and an escort's top-up (`top_up_within`, 300 s) is a step early at most.
const BUFF_STEP: f32 = 60.0;

impl Client {
    /// Its squad word as its last tick left it, worked out once a tick; before any tick, now.
    pub fn squad_said(&self) -> SquadWord {
        (self.autoplay.word_said.clone()).unwrap_or_else(|| self.squad_word())
    }

    /// What this character says on the board for an escort's jobs: an escort its job; one following
    /// an escort its running timers, oath, working pursuit, enchantments and whether it lost him;
    /// anyone else nothing, so the rows it says each round compare equal.
    pub fn squad_word(&self) -> SquadWord {
        if self.autoplay.config.team.role == Role::Escort {
            return SquadWord {
                job: self.autoplay.job.clone(),
                clearing: self.errand_to_clear(),
                assigned: self.assignments(),
                founder: self.squad_founder(),
                fighting: self.is_escort_fighting(Instant::now()),
                hide: self.squad_hide(),
                ..Default::default()
            };
        }
        if self.escort_leader().is_none() {
            return SquadWord::default();
        }
        let unix = crate::holdings::unix_now();
        SquadWord {
            job: None,
            waits: (self.quest_log.waits.iter())
                .filter(|(_, until)| **until > unix)
                .map(|(t, until)| (t.clone(), *until))
                .collect(),
            sworn: self.is_sworn(),
            errand: self.errand(),
            buffs: self.buffs_left(),
            lost: self.autoplay.lost_leader,
            level: self.world.stats.level.max(0) as u32,
            flags: (self.travel.quests_done.iter())
                .filter(|f| super::escort::is_gate_flag(f))
                .map(|f| f.to_ascii_lowercase())
                .collect(),
            lockpick: self.lockpick(),
            stuck: self.job_stuck(),
            clearing: None,
            assigned: Vec::new(),
            hovering: self.autoplay.hover.is_some(),
            founder: None,
            fighting: false,
            hide: None,
        }
    }

    /// An escort fights ahead now: a target in hand and a stage that lets him (docs/squad-design.md
    /// 12.2). A target kept from before the job, or one fought standing for the squad, holds none.
    fn is_escort_fighting(&self, now: Instant) -> bool {
        let target = self.attack_target.or(self.autoplay.casting_at());
        let duty = self.duty(now);
        // The escort row due has him (standing for one behind, going on): a target he holds then
        // is not fought, and a squad held for it waited on him as he waited on it
        // (an_escort_waiting_for_one_behind_never_tells_it_he_is_fighting).
        target.is_some()
            && duty.allows("fight")
            && duty != Duty::EscortStanding
            && !self.escort_due(now)
    }

    /// Sworn to a patron: by the process's fealty roster (`Autoplay::roster_sworn`), or by the
    /// server's word once it has answered an allegiance update.
    pub(crate) fn is_sworn(&self) -> bool {
        self.autoplay.roster_sworn
            || (self.world.allegiance.as_ref()).is_some_and(|a| a.patron.is_some())
    }

    /// The taken job's pursuit that cannot go on, in words, once worked out since it was taken:
    /// no line working, one stuck.
    fn job_stuck(&self) -> Option<String> {
        let taken = self.autoplay.job_taken_at?;
        let worked_out = self.quest_board_at.is_some_and(|t| t > taken);
        if !worked_out || self.working_pursuit().is_some() {
            return None;
        }
        self.pursuit.iter().find_map(|l| match &l.step {
            PursuitStep::Stuck { why } => Some(format!("{}: {why}", l.title)),
            _ => None,
        })
    }

    /// Its errand: its oldest body out, else the working pursuit's place, and its creatures when
    /// that is a hunt.
    pub(crate) fn errand(&self) -> Option<JobPlace> {
        if let Some(body) = self.corpse_errand() {
            return Some(body);
        }
        if let Some(way_in) = self.hide_errand() {
            return Some(way_in);
        }
        let line = self.working_pursuit()?;
        let place = match &line.step {
            PursuitStep::Hunt { landblock, .. } => self.pursued_place(*landblock)?,
            PursuitStep::TakeUp { at, .. }
            | PursuitStep::HandIn { at, .. }
            | PursuitStep::PickUp { at, .. }
            | PursuitStep::OpenChest { at, .. }
            | PursuitStep::UseOn { at, .. }
            | PursuitStep::AskFor { at, .. }
            | PursuitStep::GiveTo { at, .. } => *at,
            _ => return None,
        };
        let hunt = match line.step {
            PursuitStep::Hunt { .. } => self.autoplay.growth.pursuit_sought.clone(),
            _ => Vec::new(),
        };
        Some(JobPlace {
            cell: place.cell,
            at: place.at,
            hunt,
            hand_in: matches!(line.step, PursuitStep::HandIn { .. }),
            corpse: false,
            hide: false,
        })
    }

    /// An escorted member's body to go back for, as its errand: the one its recovery has in hand,
    /// else the nearest not rotted (`nearest_body`). None with corpse runs off or no escort.
    fn corpse_errand(&self) -> Option<JobPlace> {
        self.escort_leader()?;
        let rec = &self.autoplay.recovery;
        if !self.autoplay.config.survive.recover_corpse || rec.phase == crate::recovery::Phase::Dead
        {
            return None;
        }
        let wall = crate::holdings::unix_now();
        let here = ac_world::Place {
            at: self.my_position()?,
            cell: self.player.as_ref()?.cell,
        };
        let nearest = || rec.nearest_body(here, wall);
        let body = rec.death.filter(|_| rec.active()).or_else(nearest)?;
        Some(JobPlace {
            cell: body.cell,
            at: body.at,
            corpse: true,
            hide: false,
            ..JobPlace::default()
        })
    }

    /// Each enchantment category on the character and the longest left of it, in seconds.
    fn buffs_left(&self) -> Vec<(u32, f32)> {
        let mut categories: Vec<u32> = (self.world.stats.enchantments.iter())
            .map(|e| e.category as u32)
            .collect();
        categories.sort_unstable();
        categories.dedup();
        categories
            .into_iter()
            // One with no end is infinity, which JSON cannot carry: the whole row would go unheard.
            .filter_map(|c| Some((c, self.category_left(c, 0)?.min(f32::MAX))))
            .map(|(c, left)| (c, (left / BUFF_STEP).floor() * BUFF_STEP))
            .collect()
    }

    /// The escort this character follows, when its leader is one.
    pub(crate) fn escort_leader(&self) -> Option<&Mate> {
        self.followed_leader().filter(|m| m.role == Role::Escort)
    }

    /// The followed escort's job.
    pub(crate) fn escorted_job(&self) -> Option<&EscortJob> {
        self.escort_leader()?.squad.job.as_ref()
    }

    /// Whether its corpse runs wait: in an escort's squad, till he stands at its body clear and lets
    /// it down (`is_released`); back at its lifestone it neither rebuffs nor goes for one alone (the
    /// user, 2026-11-28: not without him making it safe).
    pub(crate) fn is_corpse_run_held(&self) -> bool {
        self.escort_leader().is_some() && !self.is_released()
    }

    /// Whether its escort has sent it down to its own errand (`Assignment::Errand`): it does it
    /// (pick up, open, ask, take up, hand in, its body), as its pursuit says, while he waits.
    /// Only while it is its errand still: one done, the next is his to lead it to.
    pub(crate) fn is_released(&self) -> bool {
        let Some(super::assign::Assignment::Errand { errand }) = self.assignment() else {
            return false;
        };
        // The way in to hide is `hide_for_escort`'s to take, no pursuit's.
        let same = |mine: JobPlace| super::hover::is_same_errand(&mine, &errand);
        !errand.hide && self.errand().is_some_and(same)
    }

    /// The body its escort has let it down for, when its errand is one.
    pub(crate) fn body_let_down_for(&self) -> Option<ac_world::Place> {
        let Some(super::assign::Assignment::Errand { errand }) = self.assignment() else {
            return None;
        };
        let (cell, at) = (errand.cell, errand.at);
        errand.corpse.then_some(ac_world::Place { cell, at })
    }

    /// Whether a giver may be called on: by anyone but a squad member, only once released at it.
    pub(crate) fn may_call_on_giver(&self) -> bool {
        self.escort_leader().is_none() || self.is_released()
    }

    /// The lifestone a parked or halted squad stands at (`Assignment::Stand`).
    pub(crate) fn squad_stand(&self) -> Option<ac_world::Place> {
        match self.assignment()? {
            super::assign::Assignment::Stand { cell, at } => Some(ac_world::Place { cell, at }),
            _ => None,
        }
    }

    /// Following a parked or halted escort: go to its lifestone and stand there. True while it does.
    pub(crate) fn stand_for_escort(&mut self, now: Instant) -> bool {
        let Some(at) = self.squad_stand() else {
            return false;
        };
        let here = self
            .my_position()
            .is_some_and(|me| reached(me, at.at, crate::travel::ARRIVE));
        if here {
            self.stop_going(Some(self.step_owner()), "at the squad's lifestone");
            self.autoplay
                .say(Doing::Idle, "waiting at the lifestone for the escort");
            return true;
        }
        if !self.journey_to(at, crate::travel::ARRIVE) {
            self.autoplay.note("no way to the squad's lifestone", now);
            return false;
        }
        self.autoplay
            .say(Doing::Following, "to the lifestone to wait for the escort");
        true
    }

    /// Housekeeping, every tick: the escort's job is pursued once sworn (rule 9) and let go when
    /// it ends, parks or halts. Never acts.
    pub(crate) fn autoplay_take_job(&mut self, now: Instant) {
        let sworn = self.is_sworn();
        let wanted = self
            .escorted_job()
            .filter(|j| j.stage.is_together() && !j.quest.is_empty())
            .map(|j| j.quest.clone())
            .filter(|_| sworn);
        let taken = self.autoplay.job_taken.clone();
        if wanted == taken {
            return;
        }
        let quests = &mut self.autoplay.config.quests;
        if let Some(old) = taken {
            quests.stop_pursuing(&old);
        }
        if let Some(new) = &wanted {
            tracing::info!("escorted: taking up {new}");
            quests.pursue_quest(new, false, crate::holdings::unix_now());
        }
        self.autoplay.job_taken_at = wanted.is_some().then_some(now);
        self.autoplay.job_taken = wanted;
    }
}

#[cfg(test)]
mod tests;
