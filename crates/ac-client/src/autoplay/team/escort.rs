//! An escort's jobs (docs/squad-design.md section 10): one quest at a time, taken when it is due for
//! every member of the squad, which goes everywhere together, so their timers stay in step. The
//! escort leads to each member's errand, kills only at a hunt's source, fetches a member that died
//! or lost the way, and halts at a town lifestone when one cannot be fetched. Between jobs the
//! squad parks at a town lifestone or hides in his dungeon (`hide`). Members' side: `escorted`.

use std::time::{Duration, Instant};

use ac_world::buffs::kind;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::view::Mate;
use crate::autoplay::{Doing, Role};
use crate::body::server_walk::reached;
use crate::plan::Behind;
use crate::Client;

/// Metres a watched member (`watch_squad`) must gain on the escort to show headway: a follower at
/// run pace gains it in well under a second.
const HEADWAY: f32 = 1.0;
/// A watched member with no `HEADWAY` in this long is stuck and fetched: ten board rows (0.5 s each).
const STUCK_FOR: Duration = Duration::from_secs(5);

/// A cell's space: its landblock, and whether indoors. Distances across two spaces say nothing.
fn space_of(cell: u32) -> u32 {
    (cell & 0xFFFF_0000) | u32::from(cell & 0xFFFF >= 0x100)
}

/// What an escort tells its squad: the job's quest, who is in the squad, and the stage.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EscortJob {
    /// The `ac_world::quests` id; empty while parked or halted with no job.
    pub quest: String,
    /// The squad by name, as it stood when the job began: one gone from the board halts it.
    pub squad: Vec<String>,
    pub stage: JobStage,
}

/// Where a job stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum JobStage {
    /// The escort goes to the squad; it follows him.
    Gather { cell: u32, at: Vec3 },
    /// The squad follows him to each errand in turn.
    #[default]
    Work,
    /// The squad goes back with him for `who`: dead, or with no way to him.
    Fetch { who: String },
    /// The squad waits at a town lifestone, or hides in the dungeon he hunts (`Assignment::Hide`).
    Park { cell: u32, at: Vec3 },
    /// Everyone waits at a town lifestone for a human: `why` names the member.
    Halt { cell: u32, at: Vec3, why: String },
}

impl JobStage {
    /// Whether the squad travels with him now: a job's road, where he fights nothing he passes.
    pub fn is_together(&self) -> bool {
        matches!(
            self,
            JobStage::Gather { .. } | JobStage::Work | JobStage::Fetch { .. }
        )
    }
}

/// A member's working pursuit, as it tells its escort: where it must be, the creatures sought
/// there when that is a hunt (else none), and whether it is a hand-in or its own corpse.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JobPlace {
    pub cell: u32,
    pub at: Vec3,
    pub hunt: Vec<u32>,
    pub hand_in: bool,
    /// Its own body out, gone back for only once he has it safe (the user, 2026-11-28).
    pub corpse: bool,
    /// The way into the dungeon its squad hides in: its own to take, led to it buffed (section 13).
    pub hide: bool,
}

impl JobPlace {
    /// A pickup or a hand-in outdoors: the kind of errand a squad hovers over and he clears.
    pub fn is_pickup_outdoors(&self) -> bool {
        self.hunt.is_empty() && self.cell & 0xFFFF < 0x100
    }

    pub fn place(&self) -> ac_world::Place {
        ac_world::Place {
            at: self.at,
            cell: self.cell,
        }
    }
}

/// What a squad member and its escort say on the board beside the rest of the row.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SquadWord {
    /// An escort's job.
    pub job: Option<EscortJob>,
    /// A member's quest timers still running: timer name and the unix second it ends.
    pub waits: Vec<(String, u64)>,
    /// A member has sworn to a patron: a job is taken up only then (rule 9).
    pub sworn: bool,
    /// A member's working pursuit, while it has one.
    pub errand: Option<JobPlace>,
    /// A member's enchantments: category, and seconds left as it spoke.
    pub buffs: Vec<(u32, f32)>,
    /// A member found no way to its escort (`follow`'s refusal): it is fetched.
    pub lost: bool,
    /// A member's level: a job is taken only when every member may reach its source (`can_reach`).
    pub level: u32,
    /// The flags a member holds that open a way to a source (`is_gate_flag`), lower case.
    pub flags: Vec<String>,
    /// A member's lockpicking, 0 untrained: one in the party opens a door for all.
    pub lockpick: u32,
    /// A member's pursuit of the job cannot go on, and why: the job halts for a human.
    pub stuck: Option<String>,
    /// An escort's errand he clears of creatures: the squad hovers above it till it is none.
    pub clearing: Option<JobPlace>,
    /// An escort's goal for each member, by name (`assign`): what each does for the job.
    pub assigned: Vec<(String, super::assign::Assignment)>,
    /// A member hovers out of reach above the errand its escort clears: not behind him.
    pub hovering: bool,
    /// The member an escort names to found the squad's fellowship: the first by name.
    pub founder: Option<String>,
    /// An escort fights, his stage letting him (rule 6): a squad following him holds meanwhile.
    pub fighting: bool,
    /// An escort's dungeon (landblock) his squad hides in: one outside says its way in as errand.
    pub hide: Option<u32>,
}

/// The timers of quest `id`'s rows.
fn timers_of(id: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = ac_world::quests::rows_of(id)
        .map(|r| r.timer)
        .filter(|t| !t.is_empty())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether `waits` has one of quest `id`'s timers running at `now` (unix seconds).
pub(crate) fn is_waiting(id: &str, waits: &[(String, u64)], now: u64) -> bool {
    timers_of(id)
        .iter()
        .any(|t| waits.iter().any(|(w, until)| w == t && *until > now))
}

/// An escort's jobs by default, best first: the section-3 rows proven on local ACE with a level 1
/// (docs/squad-design.md), by XP at level 1. Each is taken only when every member can reach its
/// source (`can_reach`); the level-scaled ones (Sword, Log Book) last, when levels are highest.
pub(crate) const JOBS: [&str; 13] = [
    "give:40090",
    "gottamiannote4award",
    "gottamianjournalaward",
    "give:42111",
    "goldknightmedallion",
    "silverknightmedallion",
    "copperknightmedallion",
    "give:31725",
    "give:24259",
    "olthoihunting6",
    "olthoihunting2",
    "give:32832:32769",
    "give:32847",
];

/// Portals into a source's landblock that the data does not list, and the level each asks: the
/// Corcima Castle wards, opened only by Portal Gems (ace_world weenies 29429, 29432, 29430, int 86).
const WARDS: [(u32, u32); 3] = [(0x3FE7, 50), (0x41E7, 65), (0x40E6, 80)];

/// Locked doors before a source, by landblock, and their ResistLockpick: the Radiant Mana
/// Infusion's Reinforced Door (ace_world weenie 40270, int 38).
const DOORS: [(u32, u32); 1] = [(0xC4F2, 700)];

/// Flags a source asks that no portal or giver row says, by landblock: the Insignia Badge lies in
/// the Icy Hideout's part of 0x0033, whose portal asks IcyHideout (Coral Caves' part not known to join).
const FLAGS: [(u32, &str); 1] = [(0x0033, "icyhideout")];

/// Who goes to a source: a member's level and flags held (lower case), and the party's best
/// lockpicking, trained (Lock.cs:125-131).
pub(crate) struct Reach<'a> {
    pub level: u32,
    pub held: &'a [String],
    pub lockpick: u32,
}

/// Whether `who` may get to a source of what quest `id` wants, by the game's rules: every portal
/// on the way lets its level and flags by (`quest_chain::can_enter`), a ward's level, a door it
/// picks at even odds or better (skill at its resistance, SkillCheck.cs:7), and an NPC that gives
/// the item asks only flags it holds. A quest wanting no item, or one with no source known, is open.
pub(crate) fn can_reach(id: &str, who: &Reach) -> bool {
    let holds = |f: &str| who.held.iter().any(|h| h.eq_ignore_ascii_case(f));
    let admits = |at: u32| {
        let lb = if at > 0xFFFF { at >> 16 } else { at };
        let outdoors = at > 0xFFFF && at & 0xFFFF < 0x100;
        let ward = WARDS.iter().find(|(w, _)| *w == lb);
        let door = DOORS.iter().find(|(d, _)| *d == lb);
        ward.is_none_or(|(_, min)| who.level >= *min)
            && door.is_none_or(|(_, resist)| who.lockpick >= *resist)
            && FLAGS
                .iter()
                .filter(|(b, _)| *b == lb)
                .all(|(_, f)| holds(f))
            && (outdoors || ac_world::quest_chain::can_enter(lb, who.level, who.held))
    };
    // An NPC's rows that give the item: one asking only flags held will do.
    let asks_met = |s: &ac_world::quests::Source, want: &ac_world::quests::Want| {
        let ac_world::quests::Want::Item(w) = want else {
            return true;
        };
        let giving: Vec<&ac_world::quests::Row> = (ac_world::quests::all().iter())
            .filter(|r| r.giver_wcid == s.wcid && r.gives.iter().any(|(g, _)| g == w))
            .collect();
        giving.is_empty() || giving.iter().any(|r| r.needs.iter().all(|n| holds(n)))
    };
    // A quest handed an item is had by its item: its talk rows (Astara's "another quest's wait")
    // are not ways to its reward.
    let rows: Vec<&ac_world::quests::Row> = ac_world::quests::rows_of(id).collect();
    let item = |r: &&&ac_world::quests::Row| matches!(r.want, ac_world::quests::Want::Item(_));
    let items: Vec<&&ac_world::quests::Row> = rows.iter().filter(item).collect();
    let ways: Vec<&&ac_world::quests::Row> = match items.is_empty() {
        true => rows.iter().collect(),
        false => items,
    };
    ways.into_iter().any(|r| {
        let mut sources = ac_world::quests::sources_of(&r.want).peekable();
        sources.peek().is_none()
            || sources.any(|s| {
                let npc = s.kind == ac_world::quests::Yield::Npc;
                (!npc || asks_met(s, &r.want)) && s.landblocks.iter().any(|(at, _)| admits(*at))
            })
    })
}

/// The flags that open a way to a source (portals' and givers'): those a member says it holds.
pub(crate) fn is_gate_flag(flag: &str) -> bool {
    static GATES: std::sync::OnceLock<std::collections::BTreeSet<String>> =
        std::sync::OnceLock::new();
    let gates = GATES.get_or_init(|| {
        let portals = ac_world::portals::all().iter().map(|p| p.quest.clone());
        let needs = ac_world::quests::all()
            .iter()
            .flat_map(|r| r.needs.iter().cloned());
        let own = FLAGS.iter().map(|(_, f)| f.to_string());
        portals
            .chain(needs)
            .chain(own)
            .map(|f| f.to_ascii_lowercase())
            .filter(|f| !f.is_empty())
            .collect()
    });
    gates.contains(&flag.to_ascii_lowercase())
}

/// The first of `jobs` some members have done and others not, so those finish it before anything
/// new; else the first due for every member (`waits` each), so all do it together.
pub(crate) fn choose_job<'j>(
    jobs: &'j [String],
    waits: &[&[(String, u64)]],
    now: u64,
) -> Option<&'j str> {
    let done = |q: &str| waits.iter().filter(|w| is_waiting(q, w, now)).count();
    let part_done = |q: &&String| (1..waits.len()).contains(&done(q));
    (jobs.iter().find(part_done))
        .or_else(|| jobs.iter().find(|q| done(q) == 0))
        .map(String::as_str)
}

/// The errand the escort leads to: a member's corpse (the group recovers its dead first, the
/// user's rule), else a hunt or fetch on the landblock he stands on (`here`), else a hand-in, else a
/// hunt, else a fetch; the first member's by name. An item held is handed in before the rest set
/// off for theirs; at a source, all take theirs there first (section 1 item 7).
pub(crate) fn errand_of<'m>(errands: &[(&str, &'m JobPlace)], here: u32) -> Option<&'m JobPlace> {
    let mut by_name: Vec<&(&str, &JobPlace)> = errands.iter().collect();
    by_name.sort_by(|a, b| a.0.cmp(b.0));
    let at_hand = |e: &JobPlace| !e.hand_in && e.cell >> 16 == here >> 16;
    // A body on the landblock he stands on before one elsewhere: a spot is done before the next.
    (by_name.iter().find(|(_, e)| e.corpse && at_hand(e)))
        .or_else(|| by_name.iter().find(|(_, e)| e.corpse))
        .or_else(|| by_name.iter().find(|(_, e)| at_hand(e)))
        .or_else(|| by_name.iter().find(|(_, e)| e.hand_in))
        .or_else(|| by_name.iter().find(|(_, e)| !e.hunt.is_empty()))
        .or_else(|| by_name.first())
        .map(|(_, e)| *e)
}

/// Whether member `m` has a body out to go back for: its errand is its corpse.
fn has_body_out(m: &Mate) -> bool {
    m.squad.errand.as_ref().is_some_and(|e| e.corpse)
}

/// Whether `m` stands outside the dungeon its squad hides in: its errand is the way in.
fn is_out_of_hiding(m: &Mate) -> bool {
    m.squad.errand.as_ref().is_some_and(|e| e.hide)
}

/// Where the squad gathers for a job: the stone it stands parked at, every member there; else
/// where most of it stands, him counted, his own spot on a tie (a_squad_gathers_where_most_stand).
pub(crate) fn gather_spot(
    mine: ac_world::Place,
    squad: &[Mate],
    parked: Option<ac_world::Place>,
) -> ac_world::Place {
    let flat = |a: Vec3, b: Vec3| a.truncate().distance(b.truncate());
    let at_it = |p: &ac_world::Place| (squad.iter()).all(|m| flat(m.world, p.at) <= ESCORT_PARKED);
    if let Some(stone) = parked.filter(at_it) {
        return stone;
    }
    // Counted flat: one hovering above a spot stands at it. Gathered on the ground, never in the air.
    let count = |p: &ac_world::Place| {
        let them = squad
            .iter()
            .filter(|m| flat(m.world, p.at) <= ESCORT_PARKED);
        them.count() + usize::from(flat(mine.at, p.at) <= ESCORT_PARKED)
    };
    let grounded = (squad.iter()).filter(|m| !m.flying && !m.squad.hovering);
    let spots = grounded.map(|m| ac_world::Place {
        at: m.world,
        cell: m.cell,
    });
    let mut best = (count(&mine), mine);
    for p in spots {
        let n = count(&p);
        if n > best.0 {
            best = (n, p);
        }
    }
    best.1
}

impl Client {
    /// The escort's job while its squad travels with it (`JobStage::is_together`).
    pub(crate) fn escort_job(&self) -> Option<&EscortJob> {
        let team = &self.autoplay.config.team;
        if !team.enabled || team.role != Role::Escort {
            return None;
        }
        self.autoplay.job.as_ref().filter(|j| j.stage.is_together())
    }

    /// The squad members played here still carried after him by a recall or gem of their own.
    fn squad_coming_through(&self) -> Vec<String> {
        let live = |m: &&Mate| m.live.as_ref().filter(|l| l.hopping)?.hop.clone();
        (self.squad().into_iter())
            .filter(|m| live(m).is_some_and(|h| is_cast_hop(&h)))
            .map(|m| m.name.clone())
            .collect()
    }

    /// The squad on the board: the mates following this escort.
    pub(crate) fn squad(&self) -> Vec<&Mate> {
        let mut squad: Vec<&Mate> = (self.autoplay.team.mates.iter())
            .filter(|m| m.guid != 0 && m.following)
            .collect();
        squad.sort_by(|a, b| a.name.cmp(&b.name));
        squad
    }

    /// The escort's jobs that every member of `squad` may reach the source of (`can_reach`), the
    /// party's best lockpicking counted for each. One with no timer is never taken: nothing would
    /// show it done, and Work would never end.
    fn jobs_open(&self, squad: &[Mate]) -> Vec<String> {
        let lockpick = (squad.iter().map(|m| m.squad.lockpick))
            .chain([self.lockpick()])
            .max()
            .unwrap_or(0);
        let reaches = |q: &str, m: &Mate| {
            let who = Reach {
                level: m.squad.level,
                held: &m.squad.flags,
                lockpick,
            };
            can_reach(q, &who)
        };
        (self.autoplay.config.team.jobs.iter())
            .filter(|q| !timers_of(q).is_empty())
            .filter(|q| squad.iter().all(|m| reaches(q, m)))
            .cloned()
            .collect()
    }

    /// Whether nothing on his buy list is at its urgent level (`supplies_seen`): no job is taken up
    /// till a town run, and one under way breaks off for it (the user, 2026-11-30); unless the last
    /// run came back with nothing (`run_was_futile`).
    pub(crate) fn has_supplies_for_job(&self) -> bool {
        let urgent = (self.supplies_seen(Instant::now()))
            .is_some_and(|(_, lines)| lines.iter().any(|l| l.urgent));
        !urgent || self.autoplay.growth.run_was_futile
    }

    /// Whether his pack leaves room to loot through a job: not low with loot to sell, nor on a
    /// town run or at a mule. One low on keepers alone goes on: no counter would help it.
    pub(crate) fn has_room_for_job(&self) -> bool {
        let cfg = &self.autoplay.config.growth;
        let sells = || !self.salables(cfg).is_empty();
        let low = self.pack_low_on_room() && sells();
        !low && !self.autoplay.growth.town_run_under_way() && !self.is_muling()
    }

    /// Lockpicking as it stands, 0 untrained (Lock.cs:125-131).
    pub(crate) fn lockpick(&self) -> u32 {
        use ac_world::stats::{sac, skill};
        let trained = (self.world.stats.skill(skill::LOCKPICK))
            .is_some_and(|s| s.advancement >= sac::TRAINED);
        if trained {
            self.skill_now(skill::LOCKPICK)
        } else {
            0
        }
    }

    /// The errand the job leads to now, from the squad's own (`errand_of`).
    pub(crate) fn job_errand(&self) -> Option<JobPlace> {
        self.escort_job().filter(|j| j.stage == JobStage::Work)?;
        self.errand_ahead()
    }

    /// The errand the job leads to on Work, and on Gather the one it will lead to first: the
    /// group judges it dangerous from the gathering on (docs/squad-design.md 12.1).
    pub(crate) fn errand_ahead(&self) -> Option<JobPlace> {
        let job = self.escort_job()?;
        if !matches!(job.stage, JobStage::Gather { .. } | JobStage::Work) {
            return None;
        }
        let errands: Vec<(&str, &JobPlace)> = self
            .squad()
            .into_iter()
            .filter_map(|m| Some((m.name.as_str(), m.squad.errand.as_ref()?)))
            .collect();
        let here = self.player.as_ref().map_or(0, |p| p.cell);
        errand_of(&errands, here).cloned()
    }

    /// Whether the escort stands at its job's source: the errand's landblock (a hunt, a floor
    /// pickup, a hand-in), where it kills what is after the squad (rule 1).
    pub(crate) fn is_at_source(&self) -> bool {
        let Some(e) = self.job_errand() else {
            return false;
        };
        let here = self.player.as_ref().map(|p| p.landblock());
        here == Some(e.cell & 0xFFFF_0000)
    }

    /// Housekeeping, every tick: the escort's job moved on by what the squad says. Never acts.
    pub(crate) fn autoplay_escort_job(&mut self, now: Instant) {
        let team = &self.autoplay.config.team;
        if !team.enabled || team.role != Role::Escort || !self.autoplay.team.leader {
            // No escort now, no retreat of his: left set, his heals ran to its end for good.
            self.autoplay.retreating = false;
            self.autoplay.squad_hide = None;
            return;
        }
        let Some(me) = self.my_position() else { return };
        let squad: Vec<Mate> = self.squad().into_iter().cloned().collect();
        let unix = crate::holdings::unix_now();
        self.watch_squad(&squad, me, now);
        self.watch_own_death(me);
        self.watch_retreat();
        self.autoplay.running_in = self.member_let_down();
        let job = self.autoplay.job.clone();
        let next = match job {
            None => self.park_or_gather(&squad, unix, None),
            Some(job) => match &job.stage {
                JobStage::Halt { .. } => None,
                JobStage::Park { cell, at } => {
                    let parked = ac_world::Place {
                        at: *at,
                        cell: *cell,
                    };
                    self.park_or_gather(&squad, unix, Some(parked))
                        .filter(|j| j.stage != job.stage)
                }
                _ => self.job_goes_on(&job, &squad, me, unix, now),
            },
        };
        if let Some(next) = next {
            // A way back heard missing is the stage's it was heard in.
            self.autoplay.no_way_back = None;
            let said = format!("escort: {} {:?}", next.quest, next.stage);
            tracing::info!("{said}");
            if let JobStage::Halt { why, .. } = &next.stage {
                tracing::warn!("escort halted: {why}");
            }
            self.autoplay.note(said, now);
            self.autoplay.job = Some(next);
        }
        self.watch_hide(&squad);
    }

    /// Rule 2's wait, held from one past `ESCORT_BEHIND` until all are inside `squad_inner()`, and
    /// the headway of members on the way: one lost, or waited for in his space, is watched.
    fn watch_squad(&mut self, squad: &[Mate], me: Vec3, now: Instant) {
        let working = (self.autoplay.job.as_ref()).is_some_and(|j| j.stage == JobStage::Work);
        if !working {
            self.autoplay.squad_waiting = false;
            self.autoplay.squad_headway.clear();
            return;
        }
        let behind = self.squad_behind(now);
        self.autoplay.squad_waiting = !behind.is_empty();
        let inner = self.squad_inner();
        let mine = self.player.as_ref().map_or(0, |p| space_of(p.cell));
        let waited =
            |name: &str| (behind.iter()).any(|s| s.name == name && matches!(s.why, Behind::Off(_)));
        let hide = self.squad_hide();
        let watch = &mut self.autoplay.squad_headway;
        watch.retain(|n, _| squad.iter().any(|m| &m.name == n));
        for m in squad {
            let d = m.world.truncate().distance(me.truncate());
            let space = space_of(m.cell);
            let lost = m.squad.lost && d > inner;
            // One hidden in the dungeon he hunts is where it is meant to be, no way to him or not.
            let hidden = hide.is_some_and(|b| super::hide::is_inside(m.cell, b));
            if m.health <= 0.0 || hidden || !(lost || (waited(&m.name) && space == mine)) {
                watch.remove(&m.name);
                continue;
            }
            let gained = (watch.get(&m.name))
                .is_none_or(|&(was, there, _)| there != space || d < was - HEADWAY);
            if gained {
                watch.insert(m.name.clone(), (d, space, now));
            }
        }
    }

    /// Dead on a job, he goes back to the squad, which holds where it is till he is within 20 m of
    /// the member he comes back to (docs/squad-design.md 12.4); the stage gathers the rest.
    fn watch_own_death(&mut self, me: Vec3) {
        let together = (self.autoplay.job.as_ref()).is_some_and(|j| j.stage.is_together());
        if !together {
            self.autoplay.escort_returning = false;
        } else if self.is_dead() {
            self.autoplay.escort_returning = true;
        } else if self.autoplay.escort_returning {
            let to = self.squad_to_return_to();
            self.autoplay.escort_returning =
                to.is_some_and(|to| to.at.distance(me) > crate::plan::ESCORT_BEHIND);
        }
    }

    /// Hit below his heal line at an errand outdoors, he goes up out of reach over it to heal (the
    /// user, 2026-12-02: stay in the air there, never sit and take hits), down again once
    /// [`RETREAT_OVER`] of his health is back.
    fn watch_retreat(&mut self) {
        let at_errand = (self.job_errand()).is_some_and(|e| e.is_pickup_outdoors())
            && self.is_at_source()
            && self.movement_rules.limits().noclip;
        let health = self.health_fraction();
        let line = self.autoplay.config.survive.heal_below;
        // Over at the higher of the two: a heal line above it would start him again each tick.
        self.autoplay.retreating = at_errand
            && !self.is_dead()
            && match self.autoplay.retreating {
                true => health < RETREAT_OVER.max(line),
                false => health < line && self.under_attack(),
            };
    }

    /// Where a returning escort goes: the first member, by name, alive and not hovering out of
    /// reach; `None` with all of them up there, and he goes on to the errand under them.
    fn squad_to_return_to(&self) -> Option<ac_world::Place> {
        let with_him = |m: &&Mate| m.health > 0.0 && !m.squad.hovering && !self.is_hidden(m);
        let m = self.squad().into_iter().find(with_him)?;
        Some(ac_world::Place {
            at: m.world,
            cell: m.cell,
        })
    }

    /// Metres inside which every member stands before a waiting escort walks on: the follow
    /// distance's `follow_break`, inside which a follower counts itself with him (10 m at 4).
    pub(crate) fn squad_inner(&self) -> f32 {
        let keep = self.autoplay.config.team.follow_distance.max(1.5);
        super::follow::follow_break(keep).min(crate::plan::ESCORT_BEHIND / 2.0)
    }

    /// A member stuck on the way: watched (`watch_squad`), with no `HEADWAY` in `STUCK_FOR`.
    fn is_stuck(&self, name: &str, now: Instant) -> bool {
        (self.autoplay.squad_headway.get(name))
            .is_some_and(|&(_, _, since)| now.duration_since(since) >= STUCK_FOR)
    }

    /// Where the squad parks: the lifestone he is bound to, the squad's own town
    /// (the_squad_parks_at_the_lifestone_he_is_bound_to).
    fn park_stone(&self) -> Option<ac_world::Place> {
        let bound = ac_world::recalls::position_type::SANCTUARY;
        (self.world.stats.recall_position(bound)).map(|p| ac_world::Place::of_position(&p))
    }

    /// With no job in hand: one due for the whole squad, all sworn, gathers it where it stands
    /// (`parked` only with every member at it); else it is parked at the lifestone he is bound to.
    fn park_or_gather(
        &self,
        squad: &[Mate],
        unix: u64,
        parked: Option<ac_world::Place>,
    ) -> Option<EscortJob> {
        let names: Vec<String> = squad.iter().map(|m| m.name.clone()).collect();
        // A member's body out is a job of its own, no quest's, before any other or the stone (the
        // user's choice, 2026-11-28): gathered, then led to as its errand; a supply urgent first.
        if squad.iter().any(has_body_out) && self.has_supplies_for_job() {
            let mine = ac_world::Place {
                at: self.my_position()?,
                cell: self.player.as_ref()?.cell,
            };
            let at = gather_spot(mine, squad, parked);
            return Some(EscortJob {
                quest: String::new(),
                squad: names,
                stage: JobStage::Gather {
                    cell: at.cell,
                    at: at.at,
                },
            });
        }
        let ready = !squad.is_empty() && squad.iter().all(|m| m.squad.sworn);
        // One outside the dungeon the squad hides in is no one's to send alone: gathered at the
        // stone, buffed, led to the way in (a_member_out_of_hiding_is_gathered_buffed_and_led_in).
        if ready && squad.iter().any(is_out_of_hiding) && self.has_supplies_for_job() {
            let stone = parked.or_else(|| self.park_stone())?;
            return Some(EscortJob {
                quest: String::new(),
                squad: names,
                stage: JobStage::Gather {
                    cell: stone.cell,
                    at: stone.at,
                },
            });
        }
        let waits: Vec<&[(String, u64)]> = squad.iter().map(|m| m.squad.waits.as_slice()).collect();
        let ready = ready && self.has_room_for_job() && self.has_supplies_for_job();
        let jobs = self.jobs_open(squad);
        if let Some(quest) = choose_job(&jobs, &waits, unix).filter(|_| ready) {
            let mine = ac_world::Place {
                at: self.my_position()?,
                cell: self.player.as_ref()?.cell,
            };
            let at = gather_spot(mine, squad, parked);
            return Some(EscortJob {
                quest: quest.to_string(),
                squad: names,
                stage: JobStage::Gather {
                    cell: at.cell,
                    at: at.at,
                },
            });
        }
        let stone = parked.or_else(|| self.park_stone())?;
        Some(EscortJob {
            quest: String::new(),
            squad: names,
            stage: JobStage::Park {
                cell: stone.cell,
                at: stone.at,
            },
        })
    }

    /// A job under way moved on: one gone from the board halts it, one dead or stuck is fetched
    /// (one on its way is waited for), a gathered squad works, and a job every member has handed in
    /// gives way to the next.
    fn job_goes_on(
        &self,
        job: &EscortJob,
        squad: &[Mate],
        me: Vec3,
        unix: u64,
        now: Instant,
    ) -> Option<EscortJob> {
        let with = |stage: JobStage| {
            Some(EscortJob {
                stage,
                ..job.clone()
            })
        };
        let gone = job
            .squad
            .iter()
            .find(|n| !squad.iter().any(|m| &m.name == *n));
        if let Some(who) = gone {
            let stone = self.park_stone()?;
            return with(JobStage::Halt {
                cell: stone.cell,
                at: stone.at,
                why: format!("{who} left the board"),
            });
        }
        // A supply at its urgent level parks the squad for his town run, the job taken up again after.
        if job.stage.is_together() && !self.has_supplies_for_job() {
            let stone = self.park_stone()?;
            return with(JobStage::Park {
                cell: stone.cell,
                at: stone.at,
            });
        }
        let near = |m: &Mate| m.health > 0.0 && m.world.distance(me) <= crate::plan::ESCORT_BEHIND;
        match &job.stage {
            // One that cannot be gone back for is a human's to see to.
            JobStage::Fetch { who } if self.autoplay.no_way_back.as_ref() == Some(who) => {
                let why = format!("no way back to {who}");
                let stone = self.park_stone()?;
                with(JobStage::Halt {
                    cell: stone.cell,
                    at: stone.at,
                    why,
                })
            }
            JobStage::Fetch { who } => {
                // Back with him and saying it has its way again: a word still lost would send
                // Work straight back to Fetch.
                let found = |m: &Mate| near(m) && !m.squad.lost;
                let fetched = squad.iter().find(|m| &m.name == who).is_none_or(found);
                fetched.then(|| with(JobStage::Work)).flatten()
            }
            // One hovering above the errand he clears is with the job: it waits there, not here.
            // Beside him, it sets off with his protections up (rule 4), cast before the road.
            // Gathered out of reach above him (`gathering_aloft`), it is with him there.
            JobStage::Gather { cell, at } => {
                let up = self.gathering_aloft(*cell, *at);
                let above = |m: &Mate| {
                    up != *at
                        && m.health > 0.0
                        && m.world.distance(up) <= crate::plan::ESCORT_BEHIND
                };
                let beside = |m: &Mate| near(m) && self.protections_short(m).is_empty();
                (squad.iter())
                    .all(|m| beside(m) || above(m) || m.squad.hovering || self.is_hidden(m))
                    .then(|| with(JobStage::Work))
                    .flatten()
            }
            _ => {
                // A dead one comes back to the job by itself, flying (`Client::is_corpse_run_held`):
                // he is not walked back to its lifestone for it.
                let stuck = |m: &&Mate| m.health > 0.0 && self.is_stuck(&m.name, now);
                if let Some(m) = squad.iter().find(stuck) {
                    return with(JobStage::Fetch {
                        who: m.name.clone(),
                    });
                }
                // One that cannot go on with it: the whole group returns and waits for a human
                // (squad-design.md section 10), never another job in its place.
                // A job for bodies alone ends with none out; no quest of its to be stuck on.
                let bodies = job.quest.is_empty();
                let stuck = squad.iter().filter(|_| !bodies).find_map(|m| {
                    let why = m.squad.stuck.as_ref()?;
                    let done = is_waiting(&job.quest, &m.squad.waits, unix);
                    (!done).then(|| format!("{} cannot go on with {}: {why}", m.name, job.quest))
                });
                if let Some(why) = stuck {
                    let stone = self.park_stone()?;
                    return with(JobStage::Halt {
                        cell: stone.cell,
                        at: stone.at,
                        why,
                    });
                }
                // A pickup stamp (the Log Book's) starts the timer before the hand-in: done also
                // asks that no member has an errand left.
                let done = squad.iter().all(|m| match bodies {
                    true => !has_body_out(m) && !is_out_of_hiding(m),
                    false => {
                        is_waiting(&job.quest, &m.squad.waits, unix) && m.squad.errand.is_none()
                    }
                });
                if !done {
                    return None;
                }
                let waits: Vec<&[(String, u64)]> =
                    squad.iter().map(|m| m.squad.waits.as_slice()).collect();
                let open = self.jobs_open(squad);
                let next = choose_job(&open, &waits, unix);
                match next.filter(|_| self.has_room_for_job() && self.has_supplies_for_job()) {
                    Some(quest) => Some(EscortJob {
                        quest: quest.to_string(),
                        ..job.clone()
                    }),
                    None => {
                        let stone = self.park_stone()?;
                        with(JobStage::Park {
                            cell: stone.cell,
                            at: stone.at,
                        })
                    }
                }
            }
        }
    }

    /// What the escort row is worth acting on: a stage that moves him (gathering, fetching, parking
    /// the squad, halting) or a member behind; at a hunt's source, or under attack, nothing.
    pub(crate) fn escort_due(&self, now: Instant) -> bool {
        let Some(job) = self.autoplay.job.as_ref() else {
            return false;
        };
        if self.autoplay.config.team.role != Role::Escort || !self.autoplay.config.team.enabled {
            return false;
        }
        // A fight in hand, or one the fight row will pick, is its: at the source (rule 1), or of
        // what attacks him standing idle at his stage's place (`is_escort_standing`).
        let fight = || {
            self.attack_target.is_some()
                || self.autoplay.casting_at().is_some()
                || self.autoplay.fight_to_pick
        };
        if self.is_escort_standing() && fight() {
            return false;
        }
        match &job.stage {
            JobStage::Halt { .. } => true,
            // He stays at the stone until the squad stands there sworn (rule 9: an oath is sent
            // from beside the patron), then hunts alone; parked for a supply at its urgent level,
            // his town run goes first, wherever he is (`has_supplies_for_job`).
            JobStage::Park { at, .. } => !self.is_squad_parked(*at) && self.has_supplies_for_job(),
            JobStage::Gather { .. } | JobStage::Fetch { .. } => true,
            // Up healing over the errand (`watch_retreat`), the row is his till he is whole.
            JobStage::Work if self.autoplay.retreating => true,
            // Hit at the source with one to hit back, the fight is its, waiting for one behind or
            // off the errand: a Phalanx's lightning went unanswered while he waited (live 2026-12-02).
            JobStage::Work if self.is_at_source() && self.under_attack() && fight() => false,
            // Off the errand he stands on, he flies back onto it before fighting on (section 11).
            JobStage::Work if self.errand_off().is_some() => true,
            // At the errand he stands by for the squad, his own hunting, town runs and grounds
            // left; at the source a fight in hand, or one the fight row will pick, is its (rule 1).
            JobStage::Work => {
                !self.squad_behind(now).is_empty() || !(self.is_at_source() && fight())
            }
        }
    }

    /// Whether the whole squad stands sworn at the stone `at`, parked, or is sent to hide in the
    /// dungeon he hunts (`squad_hide`): he is free to hunt alone.
    fn is_squad_parked(&self, at: Vec3) -> bool {
        let squad = self.squad();
        (self.squad_hide().is_some() && squad.iter().all(|m| self.is_hidden(m)))
            || (squad.iter()).all(|m| m.squad.sworn && m.world.distance(at) <= ESCORT_PARKED)
    }

    /// Whether he stands idle at his stage's place for the squad, within `ESCORT_BEHIND` of it (room
    /// to fight, the user's choice): gathering, parking it or halted. What attacks him there he
    /// fights, nothing else (an_escort_standing_idle_fights_back).
    pub(crate) fn is_escort_standing(&self) -> bool {
        let team = &self.autoplay.config.team;
        let (Some(job), Some(me)) = (self.autoplay.job.as_ref(), self.my_position()) else {
            return false;
        };
        if !team.enabled || team.role != Role::Escort {
            return false;
        }
        let at = match &job.stage {
            JobStage::Gather { at, .. } | JobStage::Halt { at, .. } => *at,
            JobStage::Park { at, .. } if !self.is_squad_parked(*at) => *at,
            _ => return false,
        };
        me.distance(at) <= crate::plan::ESCORT_BEHIND
    }

    /// Whether he is taking the squad to the job's errand, short of its landblock (the source he
    /// fights at): on his way whether or not a journey stands this tick, so loot does not flip it.
    pub(crate) fn is_taking_squad_on(&self) -> bool {
        self.job_errand().is_some() && !self.is_at_source()
    }

    /// Whether he stands at the job's errand: on a hunt's source landblock, else at its place.
    pub(super) fn is_at_errand(&self) -> bool {
        let Some(e) = self.job_errand() else {
            return true;
        };
        if !e.hunt.is_empty() {
            return self.is_at_source();
        }
        let spot = self.errand_spot(e.at);
        self.my_position()
            .is_some_and(|me| reached(me, spot, crate::travel::ARRIVE))
    }

    /// The escort row (rule 2 and section 10): wait for one behind, else take the squad where the
    /// stage says. A journey that cannot be planned to a member halts the job. True while acting.
    pub(crate) fn autoplay_escort(&mut self, now: Instant) -> bool {
        let Some(job) = self.autoplay.job.clone() else {
            return false;
        };
        // Up out of reach over the errand to heal: before any wait or step for the squad.
        if let Some(e) = self.job_errand().filter(|_| self.autoplay.retreating) {
            if self.traveling() {
                self.cancel_travel();
            }
            if self.set_noclip(true) {
                let up = self.errand_spot(e.at) + Vec3::Z * super::hover::HOVER_ABOVE;
                self.fly_leg(up, now);
                self.autoplay
                    .say(Doing::Traveling, "up out of reach to heal");
                return true;
            }
        }
        let behind = self.squad_behind(now);
        let returning = self.autoplay.escort_returning;
        // Only while leading: gathering or fetching, he goes to the one behind; back from a death,
        // to the squad holding where it was.
        if job.stage == JobStage::Work && !behind.is_empty() && !returning {
            // Stood still: a journey under way walks the body on by itself, so it is put down and
            // planned again once the squad is up (an_escort_waiting_for_its_squad_stands_still).
            if self.traveling() {
                self.cancel_travel();
            }
            self.stop_going(None, "the squad is behind");
            // Up on a leg flown high, it hovers where it is: its flying kept, never ended to fall.
            if self.noclip() {
                self.steering.flying = false;
            }
            self.autoplay
                .say(Doing::Idle, crate::plan::waiting_line(&behind));
            return true;
        }
        // Through a recall or gem of his, he stands while the squad's own, each its own length,
        // still carry it after him (docs/movement-plan.md, a follower walks its leader's route).
        let coming = self.squad_coming_through();
        if !coming.is_empty() && !self.travel_step().is_some_and(is_cast_hop) {
            if self.traveling() {
                self.cancel_travel();
            }
            self.stop_going(None, "the squad is coming through");
            let line = format!("waiting for {} to come through", coming.join(", "));
            self.autoplay.say(Doing::Idle, line);
            return true;
        }
        let back = self.squad_to_return_to().filter(|_| returning);
        let (goal, said) = match (&job.stage, back) {
            (_, Some(back)) => (back, "going back to the squad".to_string()),
            (JobStage::Halt { cell, at, why }, _) => (
                ac_world::Place {
                    at: *at,
                    cell: *cell,
                },
                format!("halted for a human: {why}"),
            ),
            (JobStage::Park { cell, at } | JobStage::Gather { cell, at }, _) => (
                ac_world::Place {
                    at: *at,
                    cell: *cell,
                },
                "with the squad at the lifestone".to_string(),
            ),
            (JobStage::Fetch { who }, _) => {
                let Some(m) = self.squad().into_iter().find(|m| &m.name == who) else {
                    return false;
                };
                let at = ac_world::Place {
                    at: m.world,
                    cell: m.cell,
                };
                (at, format!("going back for {who}"))
            }
            (JobStage::Work, _) => {
                // The errand is gone to by the planner's route, its walks flown high
                // (`is_walk_flown_high`), and back onto it the same way when off the one he stands on.
                let errand = (self.errand_off())
                    .or_else(|| self.job_errand().filter(|_| !self.is_at_errand()));
                let Some(e) = errand else {
                    let said = match self.job_errand().filter(|e| e.corpse) {
                        Some(_) => "standing by the squad at its bodies".to_string(),
                        None => format!("standing by the squad for {}", job.quest),
                    };
                    self.autoplay.say(Doing::Idle, said);
                    return true;
                };
                let at = self.errand_stood_on(e.at);
                let road = ac_world::Place { at, cell: e.cell };
                // Planned to the way in outside, his summon was a way only where it beat the road.
                let goal = (self.summon_into_hide().filter(|_| e.hide)).unwrap_or(road);
                let said = match (e.corpse, e.hide) {
                    (true, _) => "taking the squad to a member's body".to_string(),
                    (_, true) => "taking the squad to the dungeon it hides in".to_string(),
                    _ => format!("taking the squad on for {}", job.quest),
                };
                (goal, said)
            }
        };
        let here = self
            .my_position()
            .is_some_and(|me| reached(me, goal.at, crate::travel::ARRIVE));
        if here {
            self.settle_on_spot(goal.at, now);
        }
        if !here && !self.go_to_spot(goal, now) {
            self.autoplay.note(format!("no way: {said}"), now);
            // Heard, not decided here: the job's stage is moved on by its own step (`job_goes_on`).
            if let JobStage::Fetch { who } = &job.stage {
                self.autoplay.no_way_back = Some(who.clone());
            }
            return false;
        }
        self.autoplay.say(Doing::Traveling, said);
        true
    }
}

/// The share of his health back at which an escort up healing over his errand comes down again:
/// well over any heal line, so he is not down and up at every hit.
pub(crate) const RETREAT_OVER: f32 = 0.9;

/// Metres from the lifestone a member stands parked at: rule 2's 20 m (`plan::ESCORT_BEHIND`).
const ESCORT_PARKED: f32 = crate::plan::ESCORT_BEHIND;

/// Rule 4's protections, by what each changes (`ac_world::buffs::kind`, key): armour on the body,
/// then the resistances slash, pierce, bludgeon, fire, cold, acid, lightning (floats 64..70).
const PROTECTIONS: [(u32, u32); 8] = [
    (kind::BODY_ARMOR, 0),
    (kind::FLOAT, 64),
    (kind::FLOAT, 65),
    (kind::FLOAT, 66),
    (kind::FLOAT, 67),
    (kind::FLOAT, 68),
    (kind::FLOAT, 69),
    (kind::FLOAT, 70),
];

impl Client {
    /// Rule 4: a protection with under `top_up_within` left on a member within its reach, by its own
    /// word, if it lands; one sent is not sent again while the board may not have heard it.
    pub(crate) fn autoplay_buff_squad(&mut self, now: Instant) -> bool {
        if self.escort_job().is_none() || self.autoplay.cast_in_flight(now) {
            return false;
        }
        // Nothing of rule 4's to cast on another: his squad travels unprotected, said once.
        let none = PROTECTIONS
            .iter()
            .all(|p| self.best_other_spell(*p).is_none());
        if none != self.autoplay.squad_unprotected_said {
            self.autoplay.squad_unprotected_said = none;
            if none {
                tracing::warn!(
                    "escort: no protection he casts well on another: the squad has none"
                );
            }
        }
        // Not on his way: a cast stands him still, and the squad behind bunches and straggles.
        if self.traveling() {
            return false;
        }
        // Nor while he is attacked: his heals and his fight first (the user, 2026-12-02; live he
        // cast a member's protection at 74 health, a Knight on him, and died).
        if self.under_attack() {
            return false;
        }
        let Some(me) = self.my_position() else {
            return false;
        };
        let grace = crate::plan::ORDERS_LAST;
        self.autoplay
            .squad_buffed
            .retain(|(_, _, at)| now.duration_since(*at) < grace);
        let mut due: Option<(f32, u32, u32, u32, String)> = None;
        for m in self.squad() {
            if m.health <= 0.0 || !self.world.objects.contains_key(&m.guid) {
                continue;
            }
            for (left, spell, category) in self.protections_short(m) {
                let sent = (self.autoplay.squad_buffed.iter())
                    .any(|(g, c, _)| *g == m.guid && *c == category);
                let far = m.world.distance(me) > self.attack_range(crate::dodge::How::Spell(spell));
                if sent || far || due.as_ref().is_some_and(|d| d.0 <= left) {
                    continue;
                }
                due = Some((left, spell, category, m.guid, m.name.clone()));
            }
        }
        let Some((_, spell, category, guid, name)) = due else {
            return false;
        };
        self.select(Some(guid));
        if !self.cast_paced(spell, now) {
            return false;
        }
        self.autoplay.squad_buffed.push((guid, category, now));
        self.autoplay
            .say(Doing::Buffing, format!("protecting {name}"));
        true
    }
}

impl Client {
    /// Rule 4's protections `m` is short of, by its own word: each he casts well with under
    /// `top_up_within` left on it, as (seconds left, spell, category).
    pub(crate) fn protections_short(&self, m: &Mate) -> Vec<(f32, u32, u32)> {
        let lead = self.autoplay.config.buffs.top_up_within;
        let table = self.assets.spell_table().ok();
        let mut short = Vec::new();
        for protects in PROTECTIONS {
            let Some(spell) = self.best_other_spell(protects) else {
                continue;
            };
            let category = table
                .as_ref()
                .and_then(|t| t.get(spell))
                .map(|s| s.category);
            let Some(category) = category else {
                continue;
            };
            let left = (m.squad.buffs.iter())
                .find(|(c, _)| *c == category)
                .map_or(0.0, |(_, l)| *l);
            if left <= lead {
                short.push((left, spell, category));
            }
        }
        short
    }

    /// Metres above his errand member `m` holds at while short of a protection: inside the reach of
    /// every one short from anywhere he stands on it (`ON_ERRAND`); `None` with none short.
    pub(crate) fn protect_height(&self, m: &Mate) -> Option<f32> {
        let reach = (self.protections_short(m).into_iter())
            .map(|(_, spell, _)| self.attack_range(crate::dodge::How::Spell(spell)))
            .reduce(f32::min)?;
        Some((reach - super::hover::ON_ERRAND - 1.0).min(super::hover::HOVER_ABOVE))
    }

    /// The strongest spell he casts well on another that `protects` (kind, key): by its effect and
    /// power, never its name (Armor Other VII is Executor's Boon).
    fn best_other_spell(&self, protects: (u32, u32)) -> Option<u32> {
        let table = self.assets.spell_table().ok()?;
        let is_kin = |id: u32| {
            let (Some(sp), Some(e)) = (table.get(id), ac_world::buffs::effect(id)) else {
                return false;
            };
            (e.kind(), e.key) == protects
                && sp.is_beneficial()
                && !sp.is_self_targeted()
                && !sp.is_fellowship()
                && sp
                    .duration()
                    .is_some_and(|d| d >= crate::buffs::LASTS_AT_LEAST)
        };
        let well = |id: u32| matches!(self.can_cast_well(id), crate::magic::CastCheck::Ok);
        (self.world.stats.spells.iter().copied())
            .filter(|&id| is_kin(id) && well(id))
            .max_by_key(|&id| table.get(id).map_or(0, |s| s.power))
    }
}

/// Whether `step` is a recall or gem: a hop each follower takes on its own, not after him.
fn is_cast_hop(step: &ac_world::trip::Step) -> bool {
    use ac_world::trip::Step;
    matches!(step, Step::Recall { .. } | Step::Gem { .. })
}

#[cfg(test)]
mod tests;
