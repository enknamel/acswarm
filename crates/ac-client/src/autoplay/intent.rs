//! What each group, team and character is committed to: the intent tree (docs/intent-tree.md).
//! Derived when asked from the roles and stages autoplay already keeps; only telemetry reads it
//! so far, so a live log names what every character thinks it is for.

use std::fmt;
use std::time::Instant;

use super::team::escort::{EscortJob, JobStage};
use super::Role;
use crate::Client;

/// What one node of the tree is committed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    /// A group: an escort's job, its escorts and its squad; `quest` empty while parked or halted.
    EscortJob { quest: String },
    /// The escort job's team that clears and leads.
    Escorts,
    /// The escort job's team that follows and does the errands.
    Squad,
    /// A group hunting behind the leader named.
    HuntTogether { leader: String },
    /// A character leading its squad through a job.
    Escort,
    /// A character of a squad.
    SquadMember,
    /// A character following the leader named.
    Follow { leader: String },
    /// A character working the pursued quest with this `ac_world::quests` id.
    Quest { id: String },
    /// A character hunting in the area named, else on a ground of its own choosing.
    Hunt { area: Option<String> },
    /// A mule: holds what it is given.
    Mule,
    /// Autoplay off: played by hand.
    ByHand,
}

impl fmt::Display for Intent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Intent::EscortJob { quest } if quest.is_empty() => write!(f, "escort job"),
            Intent::EscortJob { quest } => write!(f, "escort job {quest}"),
            Intent::Escorts => write!(f, "escorts"),
            Intent::Squad => write!(f, "squad"),
            Intent::HuntTogether { leader } => write!(f, "hunt with {leader}"),
            Intent::Escort => write!(f, "escort"),
            Intent::SquadMember => write!(f, "squad member"),
            Intent::Follow { leader } => write!(f, "follow {leader}"),
            Intent::Quest { id } => write!(f, "quest {id}"),
            Intent::Hunt { area: Some(a) } => write!(f, "hunt {a}"),
            Intent::Hunt { area: None } => write!(f, "hunt"),
            Intent::Mule => write!(f, "mule"),
            Intent::ByHand => write!(f, "by hand"),
        }
    }
}

/// One node on a character's path: whose (empty for a group or team), its intent, its stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntentNode {
    pub who: String,
    pub intent: Intent,
    pub stage: String,
}

impl fmt::Display for IntentNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.who.is_empty() {
            write!(f, "{}: ", self.who)?;
        }
        write!(f, "{}", self.intent)?;
        if !self.stage.is_empty() {
            write!(f, " ({})", self.stage)?;
        }
        Ok(())
    }
}

/// A character's path down the tree: its group first, the character itself last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntentPath(pub Vec<IntentNode>);

impl fmt::Display for IntentPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, node) in self.0.iter().enumerate() {
            if i > 0 {
                write!(f, " / ")?;
            }
            write!(f, "{node}")?;
        }
        Ok(())
    }
}

/// A group or team node: nobody's in particular.
fn unit(intent: Intent, stage: &str) -> IntentNode {
    IntentNode {
        who: String::new(),
        intent,
        stage: stage.to_string(),
    }
}

/// The escort job's group node, its stage the job's.
fn job_node(job: &EscortJob) -> IntentNode {
    let quest = job.quest.clone();
    unit(Intent::EscortJob { quest }, &job_stage(&job.stage))
}

/// A job stage in words.
fn job_stage(stage: &JobStage) -> String {
    match stage {
        JobStage::Gather { .. } => "gather".into(),
        JobStage::Work => "work".into(),
        JobStage::Fetch { who } => format!("fetch {who}"),
        JobStage::Park { .. } => "park".into(),
        JobStage::Halt { why, .. } => format!("halt: {why}"),
    }
}

/// The goal rows an escort may run leading his squad: gathering, on the road, fetching, halted
/// (docs/squad-design.md 12.2); his journey is the intent's, never resumed by another row.
const ESCORT_LEADING: &[&str] = &["escort", "team", "buffs"];
/// The goal rows an escort may run standing idle at his stage's place: the fight row, of what
/// attacks him only (`is_escort_standing`).
const ESCORT_STANDING: &[&str] = &["escort", "fight", "team", "buffs"];
/// The goal rows an escort may run on the errand's landblock, clearing it or standing by it.
const ESCORT_AT_ERRAND: &[&str] = &["escort", "fight", "summon", "loot", "team", "buffs"];
/// The goal rows a squad member may run standing at the stone, parked or halted (12.3): the follow
/// rows stand it there, and a town run between jobs when needed.
const MEMBER_STANDING: &[&str] = &[
    "catch up",
    "follow",
    "team",
    "buffs",
    "read scrolls",
    "town run",
];
/// The goal rows a squad member may run waiting, following or hovering; the follow rows do each.
const MEMBER_FOLLOWING: &[&str] = &["catch up", "follow", "team", "buffs"];
/// The goal rows a squad member may run at a hunt errand: it loots the bodies he opens.
const MEMBER_AT_HUNT: &[&str] = &["catch up", "follow", "loot", "team", "buffs"];
/// The goal rows a squad member may run let go to its own errand: its pursuit (`grow`) and the
/// giver's call (`town run`) do it; a visit to a giver, no row's, is resumed after a corpse.
const MEMBER_ON_ERRAND: &[&str] = &[
    "catch up",
    "follow",
    "loot",
    "grow",
    "town run",
    "resume the journey",
    "team",
    "buffs",
];

/// What a character's intent lets it do now: the goal rows that may act (the reflexes and
/// housekeeping always run). A row left out never falls to another intent's work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duty {
    /// Nothing narrows the rows: a hunt, a follow, a quest, an escort hunting alone while parked.
    Free,
    /// An escort with his squad: going to the stone, gathering, on the road, fetching, halted.
    EscortLeading,
    /// An escort standing idle at his stage's place for the squad: gathering, parking, halted.
    EscortStanding,
    /// An escort on the errand's landblock, clearing it or standing by it.
    EscortAtErrand,
    /// A squad member standing at the stone, parked or halted.
    MemberStanding,
    /// A squad member waiting, following or hovering.
    MemberFollowing,
    /// A squad member at a hunt errand.
    MemberAtHunt,
    /// A squad member let go to its own errand.
    MemberOnErrand,
}

impl Duty {
    /// The goal rows this duty lets act, `None` for every one.
    pub fn rows(self) -> Option<&'static [&'static str]> {
        match self {
            Duty::Free => None,
            Duty::EscortLeading => Some(ESCORT_LEADING),
            Duty::EscortStanding => Some(ESCORT_STANDING),
            Duty::EscortAtErrand => Some(ESCORT_AT_ERRAND),
            Duty::MemberStanding => Some(MEMBER_STANDING),
            Duty::MemberFollowing => Some(MEMBER_FOLLOWING),
            Duty::MemberAtHunt => Some(MEMBER_AT_HUNT),
            Duty::MemberOnErrand => Some(MEMBER_ON_ERRAND),
        }
    }

    /// Whether the goal row called `row` may act under this duty.
    pub fn allows(self, row: &str) -> bool {
        self.rows().is_none_or(|rows| rows.contains(&row))
    }
}

impl Client {
    /// The goals of this tick, worth most first, less the rows its duty leaves out.
    pub(crate) fn weigh_duties(&self, now: Instant) -> crate::steps::Weighed {
        let duty = self.duty(now);
        let mut goals = crate::steps::weigh(self, now);
        goals.retain(|row| duty.allows(row));
        goals
    }

    /// Whether the journey `row` set off is its intent's: a row the character's duty allows, under
    /// a duty; it walks on when no row acts (docs/movement-plan.md, a journey under a duty).
    pub(crate) fn is_intent_journey(&self, row: &str) -> bool {
        let rows = self.duty(self.frame_at).rows();
        rows.is_some_and(|rows| rows.contains(&row))
    }

    /// This character's duty under its intent now (docs/squad-design.md section 12).
    pub fn duty(&self, now: Instant) -> Duty {
        let team = &self.autoplay.config.team;
        if team.enabled && team.role == Role::Escort {
            return self.escort_duty(now);
        }
        self.member_duty()
    }

    /// An escort's duty: free with no job and hunting alone while parked, else leading his squad,
    /// standing for it or, on the errand's landblock, fighting there.
    fn escort_duty(&self, now: Instant) -> Duty {
        let Some(job) = &self.autoplay.job else {
            return Duty::Free;
        };
        match job.stage {
            JobStage::Park { .. } if !self.escort_due(now) => Duty::Free,
            JobStage::Work if self.is_at_source() || self.errand_to_clear().is_some() => {
                Duty::EscortAtErrand
            }
            _ if self.is_escort_standing() => Duty::EscortStanding,
            _ => Duty::EscortLeading,
        }
    }

    /// A squad member's duty from its escort's job: free with no escort or no job.
    fn member_duty(&self) -> Duty {
        let Some(leader) = self.escort_leader() else {
            return Duty::Free;
        };
        let Some(job) = &leader.squad.job else {
            return Duty::Free;
        };
        match job.stage {
            JobStage::Park { .. } | JobStage::Halt { .. } => Duty::MemberStanding,
            JobStage::Gather { .. } | JobStage::Fetch { .. } => Duty::MemberFollowing,
            JobStage::Work if self.is_released() => Duty::MemberOnErrand,
            JobStage::Work => {
                let at_hunt = self.errand().is_some_and(|e| {
                    !e.hunt.is_empty() && leader.cell & 0xFFFF_0000 == e.cell & 0xFFFF_0000
                });
                if at_hunt && leader.squad.clearing.is_none() {
                    Duty::MemberAtHunt
                } else {
                    Duty::MemberFollowing
                }
            }
        }
    }

    /// This character's path down the intent tree, as its roles and stages stand now.
    pub fn intent_path(&self) -> IntentPath {
        let team = &self.autoplay.config.team;
        let escorting = team.enabled && team.role == Role::Escort;
        let mut path = Vec::new();
        if escorting {
            if let Some(job) = &self.autoplay.job {
                path.extend([job_node(job), unit(Intent::Escorts, "")]);
            }
        } else if let Some(escort) = self.escort_leader() {
            path.extend(escort.squad.job.as_ref().map(job_node));
            path.push(unit(Intent::Squad, ""));
        } else if let Some(leader) = self.followed_leader() {
            let leader = leader.name.clone();
            path.push(unit(Intent::HuntTogether { leader }, ""));
        } else if team.enabled && self.autoplay.team.leader && self.has_followers() {
            let leader = self.world.stats.name.clone();
            path.push(unit(Intent::HuntTogether { leader }, ""));
        }
        let (intent, stage) = self.own_intent(escorting);
        path.push(IntentNode {
            who: self.world.stats.name.clone(),
            intent,
            stage,
        });
        IntentPath(path)
    }

    /// Whether a mate on the board follows this character.
    fn has_followers(&self) -> bool {
        self.autoplay.team.mates.iter().any(|m| m.following)
    }

    /// The character's own node: its intent and the stage reached, a death or town run first.
    fn own_intent(&self, escorting: bool) -> (Intent, String) {
        let cfg = &self.autoplay.config;
        if !cfg.enabled {
            return (Intent::ByHand, String::new());
        }
        if cfg.mule {
            let stage = if self.is_mule_holding() {
                "hold"
            } else {
                "leave the academy"
            };
            return (Intent::Mule, stage.into());
        }
        let interrupted = if self.is_dead() {
            Some("dead")
        } else if self.autoplay.growth.town_run_under_way() {
            Some("town run")
        } else {
            None
        };
        let (intent, stage) = if escorting {
            (Intent::Escort, self.escort_stage())
        } else if self.escort_leader().is_some() {
            (Intent::SquadMember, self.member_stage().into())
        } else if let Some(leader) = self.followed_leader() {
            let leader = leader.name.clone();
            (Intent::Follow { leader }, "follow".into())
        } else if let Some(line) = self.working_pursuit() {
            (
                Intent::Quest {
                    id: line.id.clone(),
                },
                String::new(),
            )
        } else {
            let area = self.hunting_area().map(|a| a.name.clone());
            let bound = self.autoplay.growth.bound_landblock().is_some();
            let stage = if bound { "on the way" } else { "hunt" };
            (Intent::Hunt { area }, stage.into())
        };
        (intent, interrupted.map_or(stage, str::to_string))
    }

    /// The escort's own stage: the job's, Work told apart by where he stands.
    fn escort_stage(&self) -> String {
        let Some(job) = &self.autoplay.job else {
            return "no job".into();
        };
        if job.stage != JobStage::Work {
            return job_stage(&job.stage);
        }
        if self.errand_to_clear().is_some() {
            "clear the errand".into()
        } else if self.is_at_source() {
            "at the errand".into()
        } else {
            "on the road".into()
        }
    }

    /// A squad member's own stage under its escort.
    fn member_stage(&self) -> &'static str {
        if self.is_released() {
            "do the errand"
        } else if self.autoplay.hover.is_some() {
            "hover"
        } else {
            "follow"
        }
    }
}

#[cfg(test)]
mod tests;
