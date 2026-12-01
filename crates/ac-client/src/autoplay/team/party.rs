//! A party travelling together plans one journey, with only what every one of it can use (the
//! user, 2026-12-01: "the lowest common denominator ... once the squad and escorts have gathered";
//! docs/movement-plan.md, a follower walks its leader's route): the planner is asked once, by the
//! leader, and the rest walk his route. Before they gather each plans with its own.

use ac_world::portals::{NpcWay, Traveller};

use super::escort::JobStage;
use super::view::Mate;
use crate::autoplay::Role;
use crate::Client;

/// What a journey of this character's may use, narrowed to what its whole party can (`party_means`).
#[derive(Clone, Debug, Default, Hash, PartialEq)]
pub(crate) struct PartyMeans {
    /// The party's lowest level: the level the planner is asked with.
    pub low: u32,
    /// The party's highest level, 0 travelling alone (`Prefs::top_level`).
    pub high: u32,
    /// The quest flags every one of it holds.
    pub quests: Vec<String>,
    /// Every one of it, as a portal's bitmask reads them.
    pub who: Traveller,
    /// Every one of it may fly.
    pub can_fly: bool,
}

impl PartyMeans {
    /// Whether an NPC's way takes the whole party: its level range and the flags it asks.
    pub(crate) fn takes(&self, way: &NpcWay) -> bool {
        way.usable_by(self.low, &self.quests)
            && (self.high == 0 || way.usable_by(self.high, &self.quests))
    }
}

impl Client {
    /// The mates that travel with this character on its journeys: those following it as it leads;
    /// an escort's squad only once gathered (Work, Fetch), never while he goes to it or it waits.
    pub(crate) fn party_mates(&self) -> Vec<&Mate> {
        let team = &self.autoplay.team;
        if !team.leader || !self.autoplay.config.team.lead {
            return Vec::new();
        }
        let gathered = |s: &JobStage| matches!(s, JobStage::Work | JobStage::Fetch { .. });
        if self.autoplay.config.team.role == Role::Escort
            && !self
                .autoplay
                .job
                .as_ref()
                .is_some_and(|j| gathered(&j.stage))
        {
            return Vec::new();
        }
        (team.mates.iter())
            .filter(|m| m.guid != 0 && m.following)
            .collect()
    }

    /// Its own level, flags, bars and flight, narrowed to what every one of
    /// [`party_mates`](Self::party_mates) has; one heard only on the board holds no flags.
    pub(crate) fn party_means(&self) -> PartyMeans {
        let level = self.world.stats.level.max(1) as u32;
        let mut means = PartyMeans {
            low: level,
            high: 0,
            quests: self.travel.quests_done.clone(),
            who: self.traveller(),
            can_fly: self.movement_rules.limits().noclip,
        };
        let mates = self.party_mates();
        if mates.is_empty() {
            return means;
        }
        means.high = level;
        for m in mates {
            let theirs = m.level.max(1) as u32;
            means.low = means.low.min(theirs);
            means.high = means.high.max(theirs);
            let live = m.live.as_ref();
            let held = |q: &String| {
                live.is_some_and(|l| l.quests_done.iter().any(|h| h.eq_ignore_ascii_case(q)))
            };
            means.quests.retain(held);
            means.who = means
                .who
                .with(live.map(|l| l.traveller).unwrap_or_default());
        }
        means.can_fly = self.can_party_fly();
        means
    }

    /// Whether its journeys may be flown: it and its whole party may fly, one heard only on the
    /// board not. Asked every frame, so nothing is copied.
    pub(crate) fn can_party_fly(&self) -> bool {
        let theirs = |m: &&Mate| m.live.as_ref().is_some_and(|l| l.can_fly);
        self.movement_rules.limits().noclip && self.party_mates().iter().all(theirs)
    }
}

#[cfg(test)]
mod tests;
