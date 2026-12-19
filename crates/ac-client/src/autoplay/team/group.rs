//! Groups: the top-level list of who plays together and as what (docs/squad-design.md section
//! 14). A character seated in one has its team settings derived from its row and sees only its
//! own group on the board ([`TeamView::seen_by`](super::view::TeamView::seen_by)); one in none
//! keeps its own settings.

use serde::{Deserialize, Serialize};

use crate::autoplay::{Role, SquadIdle, Team};
use crate::Client;

/// What a character is in its group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupPart {
    /// Leads the group and kills for its leeches; a second one hunts ([`Groups::seat_of`]).
    Escort,
    /// Follows the escort as his squad: escorted on his jobs, hidden or in town while he hunts.
    Leech,
    /// Hunts on the group's board, following nobody.
    #[default]
    Hunter,
}

impl GroupPart {
    pub const ALL: [GroupPart; 3] = [GroupPart::Escort, GroupPart::Leech, GroupPart::Hunter];

    pub fn label(self) -> &'static str {
        match self {
            GroupPart::Escort => "escort",
            GroupPart::Leech => "leech",
            GroupPart::Hunter => "hunter",
        }
    }
}

/// One character of a group, by name: no account, no password.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupMember {
    pub name: String,
    pub part: GroupPart,
}

/// Characters that play together, apart from every other group.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub name: String,
    pub members: Vec<GroupMember>,
    /// What its leeches do while its escort hunts alone between jobs.
    pub leeches: SquadIdle,
    /// Its escort's jobs, best first: `None` his own list, an empty one none (he only hunts).
    pub jobs: Option<Vec<String>>,
    /// Who is in its one fellowship, by name, its escort or not: `None` the best XP share.
    pub fellows: Option<Vec<String>>,
}

/// Every group, as `groups.json` in the config directory holds them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Groups {
    pub groups: Vec<Group>,
}

/// A character's place in its group: what its team settings are derived from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    pub group: String,
    /// The part it plays: a group's second escort sits as a hunter.
    pub part: GroupPart,
    pub leeches: SquadIdle,
    /// The group's jobs for its escort, `None` his own.
    pub jobs: Option<Vec<String>>,
    /// The group's fellowship, `None` the best XP share.
    pub fellows: Option<Vec<String>>,
}

/// The jobs a group may be given, best first, each with its quest's title.
pub fn job_titles() -> Vec<(&'static str, &'static str)> {
    let title = |id: &str| ac_world::quests::rows_of(id).next().map_or("", |r| r.title);
    (super::escort::JOBS.iter())
        .map(|id| (*id, title(id)))
        .collect()
}

/// A seat held, with the team settings the character goes back to on leaving it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Seated {
    pub seat: Seat,
    /// The character's own team settings, under the seat's.
    pub own: Team,
    /// What the seat last made of them: a setting found otherwise was written by another hand.
    pub forced: Team,
}

/// Whether two names are one character's: the server's case and an admin's `+` set aside.
pub fn is_same_character(a: &str, b: &str) -> bool {
    let bare = |s: &str| s.trim().trim_start_matches('+').to_ascii_lowercase();
    !bare(a).is_empty() && bare(a) == bare(b)
}

impl Group {
    /// The escort that leads: the first by name, one answer on every session from the file alone.
    pub fn leader(&self) -> Option<&str> {
        (self.members.iter())
            .filter(|m| m.part == GroupPart::Escort)
            .map(|m| m.name.as_str())
            .min_by_key(|n| n.trim().trim_start_matches('+').to_ascii_lowercase())
    }
}

impl Groups {
    /// The group `character` is in, and its row there.
    pub fn row_of(&self, character: &str) -> Option<(&Group, &GroupMember)> {
        self.groups.iter().find_map(|g| {
            let m = (g.members.iter()).find(|m| is_same_character(&m.name, character))?;
            Some((g, m))
        })
    }

    /// `character`'s seat, `None` in no group. An escort that is not its group's
    /// [`leader`](Group::leader) sits as a hunter: one escort runs the jobs and stages.
    pub fn seat_of(&self, character: &str) -> Option<Seat> {
        let (group, row) = self.row_of(character)?;
        let leads = (group.leader()).is_some_and(|l| is_same_character(l, character));
        let part = match row.part {
            GroupPart::Escort if !leads => GroupPart::Hunter,
            part => part,
        };
        Some(Seat {
            group: group.name.clone(),
            part,
            leeches: group.leeches,
            jobs: group.jobs.clone(),
            fellows: group.fellows.clone(),
        })
    }

    /// Put `character` in group `index` as `part`, out of any other: one group a character.
    pub fn place(&mut self, index: usize, character: &str, part: GroupPart) {
        let name = character.trim();
        if name.is_empty() || index >= self.groups.len() {
            return;
        }
        self.remove(name);
        self.groups[index].members.push(GroupMember {
            name: name.to_string(),
            part,
        });
    }

    /// Take `character` out of whatever group lists it.
    pub fn remove(&mut self, character: &str) {
        for g in &mut self.groups {
            g.members.retain(|m| !is_same_character(&m.name, character));
        }
    }

    /// The list made fit to seat from: names trimmed, each group named apart (a blank or taken
    /// name numbered), nameless members dropped and a character kept only where first listed.
    pub fn tidy(&mut self) {
        let mut names: Vec<String> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for (i, g) in self.groups.iter_mut().enumerate() {
            let mut name = g.name.trim().to_string();
            if name.is_empty() || names.contains(&name) {
                name = (i + 1..)
                    .map(|n| format!("group {n}"))
                    .find(|n| !names.contains(n))
                    .unwrap_or_default();
            }
            names.push(name.clone());
            g.name = name;
            g.members.retain_mut(|m| {
                m.name = m.name.trim().to_string();
                let taken = seen.iter().any(|s| is_same_character(s, &m.name));
                if m.name.is_empty() || taken {
                    return false;
                }
                seen.push(m.name.clone());
                true
            });
        }
    }
}

impl Seat {
    /// The team settings this seat makes of a character's `own`: an escort leads as one, a
    /// leech follows as his squad does, a hunter fights on the board and follows nobody.
    pub fn derive(&self, own: &Team) -> Team {
        let mut team = own.clone();
        team.enabled = true;
        team.fellows = self.fellows.clone();
        match self.part {
            GroupPart::Escort => {
                team.role = Role::Escort;
                team.lead = true;
                team.follow = false;
                team.while_hunting = self.leeches;
                team.restock.together = false;
                if let Some(jobs) = &self.jobs {
                    team.jobs = jobs.clone();
                }
            }
            GroupPart::Leech => {
                // An escort part would found no fellowship and say no oath (`squad_word`).
                team.role = Role::Fighter;
                team.lead = false;
                team.follow = true;
                team.fellowship = true;
                team.restock.together = false;
            }
            GroupPart::Hunter => {
                team.role = Role::Fighter;
                team.lead = false;
                // One following an escort is his squad (`Client::squad`): a hunter follows nobody.
                team.follow = false;
            }
        }
        team
    }
}

/// `now` with each setting a seat may derive put back to `own`'s, unless it was changed from
/// what the seat `forced`: a change made under the seat (a fleet role, a script) is its own.
fn own_under(own: &Team, forced: &Team, now: &Team) -> Team {
    let mut team = now.clone();
    if now.enabled == forced.enabled {
        team.enabled = own.enabled;
    }
    if now.role == forced.role {
        team.role = own.role;
    }
    if now.lead == forced.lead {
        team.lead = own.lead;
    }
    if now.follow == forced.follow {
        team.follow = own.follow;
    }
    if now.fellowship == forced.fellowship {
        team.fellowship = own.fellowship;
    }
    if now.while_hunting == forced.while_hunting {
        team.while_hunting = own.while_hunting;
    }
    if now.fellows == forced.fellows {
        team.fellows = own.fellows.clone();
    }
    if now.jobs == forced.jobs {
        team.jobs = own.jobs.clone();
    }
    if now.restock.together == forced.restock.together {
        team.restock.together = own.restock.together;
    }
    team
}

impl Client {
    /// The seat this character holds in a group, `None` in none.
    pub fn group_seat(&self) -> Option<&Seat> {
        self.autoplay.seated.as_ref().map(|s| &s.seat)
    }

    /// Seat this character as the groups file has it, every tick: its team settings are the
    /// seat's while it holds one, and its own again (`Seated::own`) once it holds none.
    pub fn take_seat(&mut self, seat: Option<Seat>) {
        let team = &mut self.autoplay.config.team;
        let own = match self.autoplay.seated.take() {
            Some(held) if *team == held.forced => held.own,
            Some(held) => own_under(&held.own, &held.forced, team),
            None => team.clone(),
        };
        let Some(seat) = seat else {
            *team = own;
            return;
        };
        let forced = seat.derive(&own);
        // A job taken off his list is put down at once (a_job_taken_off_the_list_is_put_down).
        let unlisted = |q: &String| team.jobs.contains(q) && !forced.jobs.contains(q);
        let job = &mut self.autoplay.job;
        if (job.as_ref()).is_some_and(|j| j.stage.is_together() && unlisted(&j.quest)) {
            *job = None;
        }
        *team = forced.clone();
        self.autoplay.seated = Some(Seated { seat, own, forced });
    }
}

#[cfg(test)]
mod tests;
