//! Quests from one character's side: its log (kills counted, quests done, waits running), kept
//! between sessions because the server never sends the registry; the board of each quest's
//! state ([`quest_board`]), worked out every [`QUEST_BOARD_EVERY`]; and what a giver's answer
//! came to (`Client::watch_quest_answer`). The visit to a giver is the town run's to make.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use ac_loot::quest_wants::QuestWant;
use ac_world::quests::{Kind, Repeat, Row, Want, Yield};
use ac_world::Place;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::autoplay::{LootAction, Quests};
use crate::Client;

/// How often the board is worked out again (design §2.3, guess).
pub const QUEST_BOARD_EVERY: Duration = Duration::from_secs(2);
/// A leg this short joins a run without its XP paying for it (seconds, design §5.3, guess).
pub const SHORT_LEG: f32 = 60.0;
/// Hand-ins of a quest repeated any time kept at once: each takes a slot, and a giver is met
/// only on a run that passes (guess).
pub const ANY_HAND_INS: u32 = 5;
/// Keys of chests holding keys looked through, as `quests_walk.py`'s `KEY_DEPTH`.
pub const KEY_DEPTH: usize = 3;
/// Links of a quest item's chain kept for, as the pursuit follows them (its `OBTAIN_DEPTH`).
pub const CHAIN_ITEMS_DEPTH: usize = 6;
/// A giver's reward is waited for this long after the use or give (design §4.3, guess).
pub const XP_WATCH: Duration = Duration::from_secs(10);
/// The server's quest log is waited for this long after asking before calls go ahead (guess).
const SERVER_QUESTS_WAIT: Duration = Duration::from_secs(10);

/// How long after the last line of the server's quest log it counts as all said: ACE sends it
/// in one burst with no end line (PlayerCommands.cs:52-67).
const LISTING_QUIET: Duration = Duration::from_secs(1);

/// One quest done: when last (Unix seconds) and how many times.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Solved {
    pub at: u64,
    pub times: u32,
}

/// What this character has done of its quests, as far as the client saw it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuestLog {
    /// Kills so far, by the counter of a kill task taken up.
    pub kills: BTreeMap<String, u32>,
    /// Quests done, by id.
    pub done: BTreeMap<String, Solved>,
    /// Unix seconds a quest may be done again, by its timer.
    pub waits: BTreeMap<String, u64>,
    /// The server's solves of each quest a `solves:` need asks, by name: a counter no row is.
    pub solves: BTreeMap<String, u32>,
}

impl QuestLog {
    /// A kill task taken up: its counter starts at nothing (ACE's SetQuestCompletions 0).
    pub fn note_taken(&mut self, counter: &str) {
        self.kills.entry(counter.to_string()).or_insert(0);
    }

    /// The server's count for `counter` ("You have killed 7 ...").
    pub fn note_kills(&mut self, counter: &str, done: u32) {
        self.kills.insert(counter.to_string(), done);
    }

    /// `row` was completed at `now`: its wait starts and a kill counter is forgotten (ACE erased it).
    pub fn note_done(&mut self, row: &Row, now: u64) {
        let d = self.done.entry(row.id.to_string()).or_default();
        d.at = now;
        d.times += 1;
        if let (Repeat::After(s), false) = (row.repeat, row.timer.is_empty()) {
            self.waits.insert(row.timer.to_string(), now + u64::from(s));
        }
        if let Want::Kill(counter) = &row.want {
            self.kills.remove(counter);
        }
    }

    /// The giver said the quest under `timer` may be done again at `until` (Unix seconds).
    pub fn note_wait(&mut self, timer: &str, until: u64) {
        self.waits.insert(timer.to_string(), until);
    }

    /// When a quest kept under `timer` may be done again, if that is after `now`.
    pub fn wait_until(&self, timer: &str, now: u64) -> Option<u64> {
        self.waits.get(timer).copied().filter(|&t| t > now)
    }

    /// When an item of class `wcid` may be picked up again, if its pickup stamp waits past `now`:
    /// the server turns the pickup down till then.
    pub fn pickup_wait(&self, wcid: u32, now: u64) -> Option<u64> {
        ac_world::quests::pickup_limit(wcid).and_then(|p| self.wait_until(p.stamp, now))
    }
}

/// Why a quest can't be done yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// No giver's band holds the character's level.
    Level { min: u32, max: u32 },
    /// Every giver stands behind a portal asking this flag.
    Locked { flag: String },
    /// Another quest, not a start talk, stamps what this one needs.
    NeedsFirst { title: String },
    /// The character's fellowship must hold `quest` first (a `fellow:` need): a creature's death
    /// stamps it on its killer's fellowship.
    Fellow { quest: String },
    /// A scroll whose spell this character cannot learn: its school untrained, or short of skill.
    CantLearn,
}

/// Where one quest stands for one character.
#[derive(Clone, Debug, PartialEq)]
pub enum QuestState {
    /// Switched off, or quests off.
    Off,
    /// Hand in now: items carried, kills done, or a talk open.
    Ready,
    /// `more` to go of `of` (an item or a creature, by name).
    Needs {
        more: u32,
        of: String,
    },
    /// Not taken up yet: talk to `from` first, whose talk stamps `flag`.
    NotTaken {
        from: String,
        flag: String,
    },
    /// A loot rule above the quest rule does this to the item.
    WontComplete {
        rule: String,
        does: LootAction,
    },
    CantYet(Blocked),
    /// Done; may be done again at this Unix second.
    Waiting {
        until: u64,
    },
    /// A once-quest done.
    Done,
}

/// One line of the board: a quest and its state for this character.
#[derive(Clone, Debug, PartialEq)]
pub struct QuestLine {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub state: QuestState,
    /// The reward at the character's level.
    pub xp: u64,
    /// The most XP it pays: at the top of its givers' level bands.
    pub xp_most: u64,
    /// Giver placements that complete it.
    pub givers: usize,
    /// The nearest giver's name, by straight distance.
    pub giver: String,
    pub on: bool,
    /// Chosen by hand or pursued: every way to complete it is worked, not only those paying XP
    /// that ask nothing unread ([`worked_rows`]).
    pub every_way: bool,
}

/// What a board was worked out for: a change to any of it works the board out at once.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BoardFor {
    pub(crate) quests: Quests,
    pub(crate) level: u32,
    pub(crate) log: QuestLog,
    /// Quest flags held.
    pub(crate) held: Vec<String>,
    pub(crate) name: String,
    /// Spells known and learnable: a scroll read is done at once.
    pub(crate) spells: (usize, usize),
    /// Packed counts of the pursued quests' items and the pursuit's gems, by weenie class.
    pub(crate) carried: Vec<(u32, u32)>,
}

/// What the board is worked out from, so [`quest_board`] runs with no `Client`.
#[derive(Clone, Debug, Default)]
pub struct QuestFacts {
    pub level: u32,
    /// XP from the character's level to the next (`XpTable::xp_to_next_level`).
    pub to_next: u64,
    /// XP from each level to the next, by level, up to the last level with a next.
    pub to_next_by_level: Vec<u64>,
    /// Quest flags held (`Travel::quests_done`).
    pub held: Vec<String>,
    /// The character's own PropertyInts, which an `intSTAT=VALUE` need asks (AetheriaBitfield).
    pub ints: BTreeMap<u32, i32>,
    /// Quests the fellowship it is in holds, lower case, which a `fellow:QUEST` need asks.
    pub fellow: Vec<String>,
    pub log: QuestLog,
    /// Items carried, by weenie class.
    pub carried: BTreeMap<u32, u32>,
    pub config: Quests,
    /// Unix seconds.
    pub now: u64,
    /// Where the character stands, for the nearest giver.
    pub me: Option<Vec3>,
    pub profile: Option<std::sync::Arc<crate::profile::Profile>>,
    pub wielder: crate::weapons::Wielder,
    pub name: String,
    /// The spellbook, and the spells a scroll would teach now (`Client::learnable_spells`).
    pub spells: BTreeSet<u32>,
    pub learnable: std::sync::Arc<BTreeSet<u32>>,
}

/// The most `row` pays: its reward at the highest level its giver's band takes, the XP to the
/// next level growing with level (Player_Xp.cs:441-455).
fn most_xp(row: &Row, to_next_by_level: &[u64]) -> u64 {
    let top = to_next_by_level.len().saturating_sub(1);
    let level = match row.max_level as usize {
        0 => top,
        band => band.min(top),
    };
    row.reward
        .xp_at(to_next_by_level.get(level).copied().unwrap_or(0))
}

/// Whether autoplay works `row` on its own: a talk that takes a quest up, or a way to complete one
/// that pays XP and asks nothing the client cannot check. Any other waits to be chosen.
pub fn is_automatic(row: &Row) -> bool {
    row.kind == Kind::Start || (row.has_xp() && !row.has_unread())
}

/// Whether quest `id` has a way to complete it autoplay works on its own: it starts on.
pub fn is_automatic_quest(id: &str) -> bool {
    static IDS: OnceLock<BTreeSet<&'static str>> = OnceLock::new();
    let ids = IDS.get_or_init(|| {
        let rows = ac_world::quests::all().iter();
        rows.filter(|r| r.kind != Kind::Start && is_automatic(r))
            .map(|r| r.id)
            .collect()
    });
    ids.contains(id)
}

/// The rows of `line`'s quest autoplay works: every one when it was chosen, else its own.
pub fn worked_rows(line: &QuestLine) -> impl Iterator<Item = &'static Row> + '_ {
    ac_world::quests::rows_of(&line.id).filter(|r| line.every_way || is_automatic(r))
}

/// The rows autoplay works for the quests it considers, in id order: each quest starting on has
/// its automatic rows, a chosen or pursued one every row. The board is worked out over these alone.
pub fn considered_rows(cfg: &Quests) -> Vec<&'static Row> {
    static AUTOMATIC: OnceLock<Vec<&'static Row>> = OnceLock::new();
    let automatic = AUTOMATIC.get_or_init(|| {
        let rows = ac_world::quests::all().iter();
        rows.filter(|r| is_automatic(r) && is_automatic_quest(r.id))
            .collect()
    });
    if cfg.chosen.is_empty() && cfg.pursue.is_empty() {
        return automatic.clone();
    }
    let pursued = cfg.pursue.iter().map(|p| p.id.as_str());
    let chosen: BTreeSet<&str> = cfg
        .chosen
        .iter()
        .map(String::as_str)
        .chain(pursued)
        .collect();
    let mut rows: Vec<&'static Row> = automatic
        .iter()
        .copied()
        .filter(|r| !chosen.contains(r.id))
        .collect();
    for id in &chosen {
        rows.extend(ac_world::quests::rows_of(id));
    }
    rows.sort_by_key(|r| r.id);
    rows
}

/// The state of every quest in `rows`, one line per id, in the data's order.
pub fn quest_board<'r>(
    rows: impl IntoIterator<Item = &'r Row>,
    facts: &QuestFacts,
) -> Vec<QuestLine> {
    board_of(rows, facts, &Pick::of(&facts.config)).0
}

/// Every quest in the data as if chosen: each on and every way worked, whatever the config. The
/// Quests window's list, worked out only while it is open.
pub fn browse_board(facts: &QuestFacts) -> Vec<QuestLine> {
    let mut pick = Pick::of(&facts.config);
    pick.every = true;
    board_of(ac_world::quests::all(), facts, &pick).0
}

/// The quests in `rows` no giver's band or easiest source suits at the character's level,
/// whether switched on or not: what the list's "for my level" leaves out.
pub fn unsuited_quests<'r>(
    rows: impl IntoIterator<Item = &'r Row>,
    facts: &QuestFacts,
) -> BTreeSet<String> {
    board_of(rows, facts, &Pick::of(&facts.config)).1
}

/// [`Quests`]' switches read once for a board: which quests are on and which rows are worked.
struct Pick<'f> {
    on: bool,
    only_chosen: bool,
    off: BTreeSet<&'f str>,
    chosen: BTreeSet<&'f str>,
    pursued: BTreeSet<&'f str>,
    /// Every quest on and every row worked: the browse board.
    every: bool,
}

impl<'f> Pick<'f> {
    fn of(cfg: &'f Quests) -> Self {
        Pick {
            on: cfg.on,
            only_chosen: cfg.only_chosen,
            off: cfg.off.iter().map(String::as_str).collect(),
            chosen: cfg.chosen.iter().map(String::as_str).collect(),
            pursued: cfg.pursue.iter().map(|p| p.id.as_str()).collect(),
            every: false,
        }
    }

    /// As [`Quests::is_on`].
    fn is_on(&self, id: &str) -> bool {
        self.every
            || self.pursued.contains(id)
            || (self.on
                && (self.chosen.contains(id)
                    || (!self.only_chosen && is_automatic_quest(id) && !self.off.contains(id))))
    }

    /// As [`Quests::is_worked`].
    fn is_worked(&self, row: &Row) -> bool {
        self.every || is_automatic(row) || self.is_every_way(row.id)
    }

    /// Chosen or pursued: every way to complete it is worked.
    fn is_every_way(&self, id: &str) -> bool {
        self.chosen.contains(id) || self.pursued.contains(id)
    }
}

/// [`quest_board`] and [`unsuited_quests`] in one pass over the rows.
fn board_of<'r>(
    rows: impl IntoIterator<Item = &'r Row>,
    facts: &QuestFacts,
    pick: &Pick,
) -> (Vec<QuestLine>, BTreeSet<String>) {
    let mut locks = Locks::default();
    let mut unsuited = BTreeSet::new();
    let mut board = Vec::new();
    for (id, doing) in by_quest(rows, pick) {
        let (Some(first), Some(giver)) = (doing.first(), nearest(&doing, facts.me)) else {
            continue;
        };
        if beyond_level(&doing, facts).is_some() {
            unsuited.insert(id.to_string());
        }
        let on = pick.is_on(id);
        board.push(QuestLine {
            id: id.to_string(),
            title: first.title.to_string(),
            kind: first.kind,
            state: if on {
                state_of(&doing, facts, &mut locks)
            } else {
                QuestState::Off
            },
            xp: doing
                .iter()
                .map(|r| r.reward.xp_at(facts.to_next))
                .max()
                .unwrap_or(0),
            xp_most: doing
                .iter()
                .map(|r| most_xp(r, &facts.to_next_by_level))
                .max()
                .unwrap_or(0),
            givers: doing.iter().map(|r| r.places.len()).sum(),
            giver: giver.giver.to_string(),
            on,
            every_way: pick.every || pick.is_every_way(id),
        });
    }
    (board, unsuited)
}

/// Each quest's rows autoplay works that complete it (start rows left out), by id in the data's
/// order.
fn by_quest<'r>(
    rows: impl IntoIterator<Item = &'r Row>,
    pick: &Pick,
) -> Vec<(&'r str, Vec<&'r Row>)> {
    let mut quests: Vec<(&'r str, Vec<&'r Row>)> = Vec::new();
    // Rows come in id order (the data's, `considered_rows`'), so most join the last quest.
    let mut at: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for r in rows.into_iter().filter(|r| pick.is_worked(r)) {
        let i = match quests.last() {
            Some((id, _)) if *id == r.id => quests.len() - 1,
            _ => *at.entry(r.id).or_insert_with(|| {
                quests.push((r.id, Vec::new()));
                quests.len() - 1
            }),
        };
        if r.kind != Kind::Start {
            quests[i].1.push(r);
        }
    }
    quests
}

/// The row whose giver stands nearest `me` by straight distance; the first with no position.
fn nearest<'r>(rows: &[&'r Row], me: Option<Vec3>) -> Option<&'r Row> {
    let near = |r: &&Row| me.map_or(0.0, |m| r.distance_to(m));
    rows.iter()
        .copied()
        .min_by(|a, b| near(a).total_cmp(&near(b)))
}

/// The flag each dungeon landblock's givers are locked behind, worked out once a board.
#[derive(Default)]
struct Locks(BTreeMap<u32, Option<&'static str>>);

impl Locks {
    /// The flag every placement of `row`'s giver is locked behind; `None` when one is open.
    fn of(&mut self, row: &Row, held: &[String]) -> Option<&'static str> {
        let mut flag = None;
        for p in row.places {
            let f = self.at(p, held)?;
            flag.get_or_insert(f);
        }
        flag
    }

    /// Only a landblock locked with no flag held can be locked with some held, so the few of
    /// those, found once, are all `quests::locked_at` is asked about.
    fn at(&mut self, place: &Place, held: &[String]) -> Option<&'static str> {
        static MAYBE: OnceLock<BTreeSet<u32>> = OnceLock::new();
        let maybe = MAYBE.get_or_init(|| {
            // One indoor placement per landblock: the lock is the landblock's.
            let mut blocks: BTreeMap<u32, Place> = BTreeMap::new();
            let places = ac_world::quests::all().iter().flat_map(|r| r.places);
            for p in places.filter(|p| p.is_indoors()) {
                blocks.entry(p.cell >> 16).or_insert(*p);
            }
            blocks
                .into_iter()
                .filter(|(_, p)| ac_world::quests::locked_at(p, &[]).is_some())
                .map(|(block, _)| block)
                .collect()
        });
        let block = place.cell >> 16;
        if !place.is_indoors() || !maybe.contains(&block) {
            return None;
        }
        *self
            .0
            .entry(block)
            .or_insert_with(|| ac_world::quests::locked_at(place, held))
    }
}

/// The rows of every quest stamping a flag, by the flag lowercased.
fn stampers(flag: &str) -> &'static [&'static Row] {
    static STAMPERS: OnceLock<BTreeMap<String, Vec<&'static Row>>> = OnceLock::new();
    let map = STAMPERS.get_or_init(|| {
        let mut m: BTreeMap<String, Vec<&'static Row>> = BTreeMap::new();
        for r in ac_world::quests::all() {
            for s in &r.stamps {
                m.entry(s.to_ascii_lowercase()).or_default().push(r);
            }
        }
        m
    });
    map.get(&flag.to_ascii_lowercase())
        .map_or(&[], Vec::as_slice)
}

/// The kill counter `flag` is, as a kill row names it, when it is one.
fn kill_counter(flag: &str) -> Option<&'static str> {
    ac_world::quests::all().iter().find_map(|r| match &r.want {
        Want::Kill(c) if c.eq_ignore_ascii_case(flag) => Some(c.as_str()),
        _ => None,
    })
}

/// Whether the character holds `flag`: a quest flag, a kill task's counter taken up, or a stamp
/// of a quest the log has done; a stat's `intSTAT=VALUE` only from the stat as the server has it
/// now (enlightenment clears 322: Enlightenment.cs:195-196).
pub(crate) fn holds(facts: &QuestFacts, flag: &str) -> bool {
    if let Some((stat, value)) = ac_world::quests::stat_need(flag) {
        return facts.ints.get(&stat) == Some(&value);
    }
    if let Some(quest) = ac_world::quests::fellow_need(flag) {
        return facts.fellow.iter().any(|f| f.eq_ignore_ascii_case(quest));
    }
    if let Some(need) = ac_world::quests::Solves::of(flag) {
        let log = &facts.log;
        let done = log.done.get(need.quest).map(|d| d.times);
        return need.is_met(log.solves.get(need.quest).copied().or(done).unwrap_or(0));
    }
    facts.held.iter().any(|h| h.eq_ignore_ascii_case(flag))
        || facts.log.kills.contains_key(&flag.to_ascii_lowercase())
        || stampers(flag)
            .iter()
            .any(|r| r.kind != Kind::Start && facts.log.done.contains_key(r.id))
}

/// The band `rows` cover between them: the lowest minimum, the highest maximum (0 for open).
fn band(rows: &[&Row]) -> Blocked {
    let min = rows.iter().map(|r| r.min_level).min().unwrap_or(0);
    let max = if rows.iter().any(|r| r.max_level == 0) {
        0
    } else {
        rows.iter().map(|r| r.max_level).max().unwrap_or(0)
    };
    Blocked::Level { min, max }
}

/// Why the character's level rules the quest out: no giver's band holds it. Only the game's
/// rules decide what can be done; how hard its creatures are is never one.
fn beyond_level(doing: &[&Row], facts: &QuestFacts) -> Option<Blocked> {
    (!doing.iter().any(|r| r.fits_level(facts.level))).then(|| band(doing))
}

/// The giver to talk to first for `flag`, nearest first, or why the character can't yet.
fn see_first(flag: &str, facts: &QuestFacts, locks: &mut Locks, depth: u32) -> QuestState {
    if let Some(quest) = ac_world::quests::fellow_need(flag) {
        let quest = quest.to_string();
        return QuestState::CantYet(Blocked::Fellow { quest });
    }
    let by = stampers(flag);
    let starts: Vec<&Row> = by
        .iter()
        .copied()
        .filter(|r| r.kind == Kind::Start)
        .collect();
    if starts.is_empty() {
        let title = by.first().map_or(flag, |r| r.title);
        return QuestState::CantYet(Blocked::NeedsFirst {
            title: title.to_string(),
        });
    }
    let fit: Vec<&Row> = starts
        .iter()
        .copied()
        .filter(|r| r.fits_level(facts.level))
        .collect();
    if fit.is_empty() {
        return QuestState::CantYet(band(&starts));
    }
    let mut open: Vec<&Row> = fit
        .iter()
        .copied()
        .filter(|r| locks.of(r, &facts.held).is_none())
        .collect();
    if open.is_empty() {
        return QuestState::CantYet(Blocked::Locked {
            flag: locks
                .of(fit[0], &facts.held)
                .unwrap_or_default()
                .to_string(),
        });
    }
    let near = |r: &&Row| facts.me.map_or(0.0, |m| r.distance_to(m));
    open.sort_by(|a, b| near(a).total_cmp(&near(b)));
    let unmet = |r: &Row| r.needs.iter().find(|n| !holds(facts, n)).cloned();
    if let Some(r) = open.iter().find(|r| unmet(r).is_none()) {
        return QuestState::NotTaken {
            from: r.giver.to_string(),
            flag: flag.to_string(),
        };
    }
    match unmet(open[0]) {
        Some(need) if depth < 3 => see_first(&need, facts, locks, depth + 1),
        _ => QuestState::CantYet(Blocked::NeedsFirst {
            title: open[0].title.to_string(),
        }),
    }
}

/// One switched-on quest's state: done or waiting, then what rules it out, then what is left.
fn state_of(doing: &[&Row], facts: &QuestFacts, locks: &mut Locks) -> QuestState {
    let first = doing[0];
    // A scroll read: done once the spell is known, never begun while it cannot be learned.
    if let Some(spell) = first.teaches() {
        if facts.spells.contains(&spell) {
            return QuestState::Done;
        }
        if !facts.learnable.contains(&spell) {
            return QuestState::CantYet(Blocked::CantLearn);
        }
    }
    // A wait under the wanted item's own pickup stamp (the Log Book's) turns down the next pickup
    // only: the one carried is still handed in (Player_Inventory.cs:1249-1262).
    let stamped_carried = match first.want {
        Want::Item(w) => {
            ac_world::quests::pickup_limit(w).is_some_and(|p| p.stamp == first.timer)
                && facts.carried.get(&w).is_some_and(|&n| n >= first.count)
        }
        _ => false,
    };
    if let Some(until) = facts.log.wait_until(first.timer, facts.now) {
        if !stamped_carried {
            return QuestState::Waiting { until };
        }
    }
    // A once-quest's own flag held is done too: stamped before the log was kept.
    let flagged = !first.timer.is_empty() && holds(facts, first.timer);
    if first.repeat == Repeat::Once && (facts.log.done.contains_key(first.id) || flagged) {
        return QuestState::Done;
    }
    if let Some(why) = beyond_level(doing, facts) {
        return QuestState::CantYet(why);
    }
    let fit: Vec<&Row> = doing
        .iter()
        .copied()
        .filter(|r| r.fits_level(facts.level))
        .collect();
    let open: Vec<&Row> = fit
        .iter()
        .copied()
        .filter(|r| locks.of(r, &facts.held).is_none())
        .collect();
    if open.is_empty() {
        let flag = locks.of(fit[0], &facts.held).unwrap_or_default();
        return QuestState::CantYet(Blocked::Locked {
            flag: flag.to_string(),
        });
    }
    // A way that only casts (Kivik Lir's sarcophagus cursing whoever comes alone) completes
    // nothing while another does more: that one's need is had first.
    let casts_only = |r: &&Row| r.does == ["spell"];
    let open: Vec<&Row> = match open.iter().all(casts_only) {
        true => open,
        false => open.into_iter().filter(|r| !casts_only(r)).collect(),
    };
    let taken: Vec<&Row> = open
        .iter()
        .copied()
        .filter(|r| r.needs.iter().all(|n| holds(facts, n)))
        .collect();
    let Some(&row) = taken.first() else {
        let need = open[0].needs.iter().find(|n| !holds(facts, n));
        return see_first(need.map_or("", String::as_str), facts, locks, 0);
    };
    match &row.want {
        Want::Kill(counter) => match facts.log.kills.get(counter) {
            None => see_first(counter, facts, locks, 0),
            Some(&n) if n < row.count => QuestState::Needs {
                more: row.count - n,
                of: ac_world::quests::sources_of(&row.want)
                    .next()
                    .map_or_else(|| counter.clone(), |s| s.name.clone()),
            },
            Some(_) => QuestState::Ready,
        },
        Want::Item(_) => item_state(&taken, facts),
        // No quest row asks an event, a flag or a fellowship's quest; only a source does.
        Want::Event(_) | Want::Flag(_) | Want::Fellow(_) | Want::Nothing => QuestState::Ready,
    }
}

/// Each item the rows take, once, in the rows' order: any one handed in completes the quest.
fn items_of<'r>(rows: impl IntoIterator<Item = &'r Row>) -> Vec<u32> {
    let mut wcids = Vec::new();
    for r in rows {
        if let Want::Item(w) = r.want {
            if !wcids.contains(&w) {
                wcids.push(w);
            }
        }
    }
    wcids
}

/// An item quest's state: ready with any one item carried, else the item nearest done, else the
/// rule that blocks the first.
fn item_state(taken: &[&Row], facts: &QuestFacts) -> QuestState {
    let mut nearest: Option<(u32, String)> = None;
    let mut blocked: Option<(String, LootAction)> = None;
    for wcid in items_of(taken.iter().copied()) {
        let rows = || taken.iter().filter(move |r| r.want == Want::Item(wcid));
        let need = rows().map(|r| r.count).min().unwrap_or(1);
        let held = facts.carried.get(&wcid).copied().unwrap_or(0);
        let item = rows().find_map(|r| r.item.as_ref());
        let block = item.and_then(|i| {
            crate::autoplay::quest_item_blocked(
                facts.profile.as_deref(),
                i,
                &facts.wielder,
                &facts.name,
                held,
            )
        });
        match block {
            Some(b) => {
                blocked.get_or_insert(b);
            }
            None if held >= need => return QuestState::Ready,
            None if nearest.as_ref().is_some_and(|(m, _)| *m <= need - held) => {}
            None => {
                nearest = Some((
                    need - held,
                    item.map_or_else(String::new, |i| i.name.to_string()),
                ))
            }
        }
    }
    match (nearest, blocked) {
        (Some((more, of)), _) => QuestState::Needs { more, of },
        (None, Some((rule, does))) => QuestState::WontComplete { rule, does },
        (None, None) => QuestState::Needs {
            more: 1,
            of: String::new(),
        },
    }
}

/// What the board's item quests want carried, for the loot rule: a quest ready, needing more,
/// or blocked by a rule (which may be moved) wants each of its items; [`ANY_HAND_INS`] at most.
/// One needing more wants a key of each chest holding an item, and of each chest holding a key.
pub fn quest_wants(board: &[QuestLine]) -> Vec<QuestWant> {
    let mut wants: BTreeMap<u32, u32> = BTreeMap::new();
    for line in board {
        let wanting = matches!(
            line.state,
            QuestState::Ready | QuestState::Needs { .. } | QuestState::WontComplete { .. }
        );
        if !wanting || line.kind != Kind::Item {
            continue;
        }
        let rows: Vec<&Row> = worked_rows(line).filter(|r| r.kind == Kind::Item).collect();
        for wcid in items_of(rows.iter().copied()) {
            let of = rows.iter().filter(|r| r.want == Want::Item(wcid));
            let count = of.clone().map(|r| r.count.max(1)).max().unwrap_or(1);
            let any = of.clone().any(|r| r.repeat == Repeat::Any);
            *wants.entry(wcid).or_insert(0) += if any { count * ANY_HAND_INS } else { count };
            if matches!(line.state, QuestState::Needs { .. }) {
                for key in keys_to(wcid) {
                    wants.entry(key).or_insert(1);
                }
            }
        }
    }
    wants
        .into_iter()
        .map(|(wcid, need)| QuestWant {
            wcid,
            need: Some(need),
        })
        .collect()
}

/// The keys opening a chest that holds `wcid` or the items used to make it, and those of each of
/// them in turn, [`KEY_DEPTH`] deep.
pub(crate) fn keys_to(wcid: u32) -> Vec<u32> {
    let mut keys: Vec<u32> = Vec::new();
    let mut of = vec![wcid];
    for _ in 0..KEY_DEPTH {
        let mut next = Vec::new();
        for w in of {
            let want = Want::Item(w);
            for (key, _) in ac_world::quests::sources_of(&want).flat_map(|s| s.keys.iter()) {
                if !keys.contains(key) && *key != wcid {
                    keys.push(*key);
                    next.push(*key);
                }
            }
        }
        of = next;
    }
    keys
}

/// Every item `wcid`'s chain can need, [`CHAIN_ITEMS_DEPTH`] links deep, with its name: chest keys
/// and items used to make one (`keys_to`'s), and what a quest giving one as its reward takes.
pub(crate) fn chain_items(wcid: u32) -> Vec<(u32, String)> {
    use ac_world::quests::Handing;
    let mut out: Vec<(u32, String)> = Vec::new();
    let mut of = vec![wcid];
    for _ in 0..CHAIN_ITEMS_DEPTH {
        let mut next = Vec::new();
        let mut add = |w: u32, name: &str, next: &mut Vec<u32>| {
            if w != wcid && !out.iter().any(|(o, _)| *o == w) {
                out.push((w, name.to_string()));
                next.push(w);
            }
        };
        for w in of {
            let want = Want::Item(w);
            for (key, name) in ac_world::quests::sources_of(&want).flat_map(|s| s.keys.iter()) {
                add(*key, name, &mut next);
            }
            let gives = |r: &&ac_world::quests::Row| {
                r.hand == Handing::Give && r.gives.iter().any(|(g, _)| *g == w) && r.want != want
            };
            for r in ac_world::quests::all().iter().filter(gives) {
                if let Want::Item(input) = r.want {
                    let name = r.item.as_ref().map_or("", |i| i.name);
                    add(input, name, &mut next);
                }
            }
        }
        of = next;
    }
    out
}

/// The kill task a count is for: counters whose creature's name, less its last letter ("Harpies"),
/// begins the plural, longest only, then those asking the count, then taken up; else the one taken.
fn counter_for(k: &crate::refusals::KillCount, log: &QuestLog) -> Option<String> {
    let mut named: Vec<(&str, usize)> = Vec::new();
    for s in ac_world::quests::sources() {
        let (Yield::Kill, Want::Kill(counter)) = (s.kind, &s.want) else {
            continue;
        };
        let mut stem = s.name.chars();
        stem.next_back();
        let stem = stem.as_str();
        if !stem.is_empty() && k.plural.starts_with(stem) {
            named.push((counter, stem.len()));
        }
    }
    let longest = named.iter().map(|&(_, n)| n).max().unwrap_or(0);
    let mut counters: Vec<&str> = named
        .into_iter()
        .filter(|&(_, n)| n == longest)
        .map(|(c, _)| c)
        .collect();
    counters.sort_unstable();
    counters.dedup();
    if counters.is_empty() && log.kills.len() == 1 {
        return log.kills.keys().next().cloned();
    }
    let asks = k.of.unwrap_or(k.done);
    let asking =
        |c: &&str| ac_world::quests::rows_of(c).any(|r| r.kind == Kind::Kill && r.count == asks);
    if counters.len() > 1 && counters.iter().any(asking) {
        counters.retain(asking);
    }
    if counters.len() > 1 {
        counters.retain(|c| log.kills.contains_key(*c));
    }
    match counters.as_slice() {
        [one] => Some(one.to_string()),
        _ => None,
    }
}

/// Whether a call whose detour costs `detour` seconds pays for itself at `xp_per_hour` (design
/// §5.3's second rule). Unmeasured, it never does: only the short-leg rule applies.
pub fn worth_detour(xp: u64, detour: f32, xp_per_hour: Option<f32>) -> bool {
    xp_per_hour.is_some_and(|rate| xp as f32 >= detour.max(0.0) * rate / 3600.0)
}

/// A giver the client asked, waiting for the answer (design §4.3).
#[derive(Clone, Debug)]
pub struct Asked {
    pub row: &'static Row,
    /// The giver's placement asked at.
    pub place: Place,
    pub at: Instant,
    /// Total XP when asked: a rise is the reward.
    pub xp_before: i64,
    /// The wanted item carried when asked, 0 for a talk: fewer after is a give taken.
    pub carried: u32,
    /// The reward's items held when asked: more after is the reward, as a rise in XP is.
    pub gifts: u32,
}

impl Client {
    /// Whether the board was worked out for this character, its saved log read: before then a
    /// pack judged would lose its quest items' tags.
    pub(crate) fn is_board_current(&self) -> bool {
        let name = self.world.stats.name.trim();
        self.quest_board_for
            .as_ref()
            .is_some_and(|f| f.name == name)
    }

    /// The quest ids autoplay considers: pursued, or quests on and chosen or paying XP and not off.
    pub fn quests_on(&self) -> Vec<&'static str> {
        let cfg = &self.autoplay.config.quests;
        let pick = Pick::of(cfg);
        let mut ids: Vec<&'static str> = Vec::new();
        for r in considered_rows(cfg) {
            if r.kind != Kind::Start && pick.is_on(r.id) && ids.last() != Some(&r.id) {
                ids.push(r.id);
            }
        }
        ids
    }

    /// The server says `flag` is not held: the quests logged done that stamp it are not done
    /// either, else [`holds`] would read it held from them.
    pub(crate) fn forget_stampers(&mut self, flag: &str) {
        let done = &mut self.quest_log.done;
        let before = done.len();
        done.retain(|id, _| {
            !stampers(flag)
                .iter()
                .any(|r| r.kind != Kind::Start && r.id == id)
        });
        if done.len() != before {
            self.save_quest_log();
        }
    }

    /// The board's inputs, as this character stands now.
    pub fn quest_facts(&self) -> QuestFacts {
        let stats = &self.world.stats;
        let level = stats.level.max(0) as u32;
        let mut carried = BTreeMap::new();
        for o in self.world.inventory() {
            *carried.entry(o.weenie_class_id).or_insert(0) += o.stack_size.max(1);
        }
        let table = self.assets.xp_table().ok();
        QuestFacts {
            level,
            to_next: table
                .as_ref()
                .and_then(|t| t.xp_to_next_level(level))
                .unwrap_or(0),
            to_next_by_level: table.as_ref().map_or_else(Vec::new, |t| {
                (0..t.max_level())
                    .map(|l| t.xp_to_next_level(l).unwrap_or(0))
                    .collect()
            }),
            held: self.travel.quests_done.clone(),
            ints: stats.ints.iter().copied().collect(),
            fellow: self.fellow_quests(),
            log: self.quest_log.clone(),
            carried,
            config: self.autoplay.config.quests.clone(),
            now: crate::holdings::unix_now(),
            me: self.my_position(),
            profile: self.loot_profile(),
            wielder: self.wielder(),
            name: stats.name.clone(),
            spells: stats.spells.iter().copied().collect(),
            learnable: self.learnable_spells(),
        }
    }

    /// Work the board out again when [`QUEST_BOARD_EVERY`] has passed, or at once when what it
    /// was worked out for changed, into `quest_board`. A character named waits for its log.
    pub fn refresh_quests(&mut self, now: Instant) {
        self.forget_fellow_quests();
        let name = self.world.stats.name.trim();
        if !self.ledger_loaded && !name.is_empty() {
            return;
        }
        self.refresh_learnable();
        self.finish_pursuits(now);
        let name = self.world.stats.name.trim();
        let cfg = &self.autoplay.config.quests;
        let level = self.world.stats.level.max(0) as u32;
        let spells = (
            self.world.stats.spells.len(),
            self.autoplay.learnable.spells.len(),
        );
        let changed = self.quest_board_for.as_ref().is_none_or(|f| {
            f.quests != *cfg
                || f.level != level
                || f.log != self.quest_log
                || f.held != self.travel.quests_done
                || f.name != name
                || f.spells != spells
                || self.packed_counts(f.carried.iter().map(|c| c.0)) != f.carried
        });
        // Its journeys planned off the frame all answered: worked out again with them at once.
        let answered = self.autoplay.growth.journeys.is_planning()
            && !self.trip_planner.is_in_place()
            && self.trip_planner.routing(Instant::now()).is_none();
        let due = answered
            || self
                .quest_board_at
                .is_none_or(|at| now.duration_since(at) >= QUEST_BOARD_EVERY);
        let settled = !self.quest_board.is_empty() && !self.quest_board.iter().any(|l| l.on);
        let cfg = &self.autoplay.config.quests;
        if !changed && (!due || (!cfg.on && cfg.pursue.is_empty() && settled)) {
            return;
        }
        self.quest_board_for = Some(BoardFor {
            quests: cfg.clone(),
            level,
            log: self.quest_log.clone(),
            held: self.travel.quests_done.clone(),
            name: name.to_string(),
            spells,
            carried: Vec::new(),
        });
        self.quest_board_at = Some(now);
        let mut facts = self.quest_facts();
        // The quests stamping a flag a pursued one asks are worked first, as if pursued too.
        let chains = crate::autoplay::growth::pursuit::ChainData;
        let holds_flag = |flag: &str| holds(&facts, flag);
        let chained = crate::autoplay::growth::pursuit::with_chain(
            &facts.config.pursue,
            &holds_flag,
            &chains,
        );
        facts.config.pursue = chained.iter().map(|c| c.pursuit.clone()).collect();
        let pick = Pick::of(&facts.config);
        (self.quest_board, self.quests_unsuited) =
            board_of(considered_rows(&facts.config), &facts, &pick);
        self.refresh_pursuit(&facts, &chained, now);
        // Watched from here: a pursued quest's item or a wanted gem come or gone works the board
        // out at once. Pursued only: the quests on would ask a thousand classes a frame.
        let pursued: Vec<QuestLine> = (self.quest_board.iter())
            .filter(|l| self.pursuit.iter().any(|p| p.id == l.id))
            .cloned()
            .collect();
        let items = quest_wants(&pursued).into_iter().map(|w| w.wcid);
        let carried = self.packed_counts(items.chain(self.wanted_gems()));
        if let Some(f) = self.quest_board_for.as_mut() {
            f.carried = carried;
        }
    }

    /// How many of each of `wcids` the packs hold, as the board counts them, by class, in one pass.
    fn packed_counts(&self, wcids: impl IntoIterator<Item = u32>) -> Vec<(u32, u32)> {
        let mut counts: Vec<(u32, u32)> = wcids.into_iter().map(|w| (w, 0)).collect();
        if counts.is_empty() {
            return counts;
        }
        counts.sort_unstable();
        counts.dedup();
        for o in self.world.inventory() {
            if let Ok(i) = counts.binary_search_by_key(&o.weenie_class_id, |c| c.0) {
                counts[i].1 += o.stack_size.max(1);
            }
        }
        counts
    }

    /// A pursuit asked for once whose quest the log has done since, or kept with its item carried, is
    /// taken off the list: else it would keep the quest on, every way to it worked, "do quests" off.
    fn finish_pursuits(&mut self, now: Instant) {
        self.finish_kept(now);
        let done = &self.quest_log.done;
        let finished: Vec<String> = self
            .autoplay
            .config
            .quests
            .pursue
            .iter()
            .filter(|p| !p.again && done.get(&p.id).is_some_and(|d| d.at >= p.since))
            .map(|p| p.id.clone())
            .collect();
        // A scroll read is done with its spell known: no giver records it in the log.
        let spells = &self.world.stats.spells;
        let learnt = self.autoplay.config.quests.pursue.iter().filter(|p| {
            ac_world::quests::rows_of(&p.id)
                .find_map(Row::teaches)
                .is_some_and(|s| spells.contains(&s))
        });
        let finished: Vec<String> = finished
            .into_iter()
            .chain(learnt.map(|p| p.id.clone()))
            .collect();
        for id in finished {
            tracing::info!("pursuit: {id} finished");
            self.autoplay.note(format!("pursuit finished: {id}"), now);
            self.autoplay.config.quests.stop_pursuing(&id);
        }
    }

    /// `row`'s giver at `place` was asked: its answer is watched for, and one asked before is
    /// answered now.
    pub(crate) fn ask_giver(&mut self, row: &'static Row, place: Place, now: Instant) {
        let mut xp_before = self.world.stats.total_xp;
        let mut carried = match row.want {
            Want::Item(wcid) => self.carried_count(wcid),
            _ => 0,
        };
        let mut gifts = self.gifts_held(row);
        if let Some(old) = self.quest_asked.take() {
            let paid = self.is_paid(&old);
            if paid || !std::ptr::eq(old.row, row) {
                self.quest_answered(&old, paid, now);
            } else {
                // Asked again unanswered: what left the pack since the first ask still counts
                // (a_quest_asked_again_after_its_hand_in_is_done).
                (xp_before, carried, gifts) = (old.xp_before, old.carried, old.gifts);
            }
        }
        self.quest_asked = Some(Asked {
            row,
            place,
            at: now,
            xp_before,
            carried,
            gifts,
        });
    }

    /// The talk taking a quest up just made is heard now: it pays no XP to wait for, and asked
    /// again before [`XP_WATCH`] it would never be answered.
    pub(crate) fn answer_take_up(&mut self, now: Instant) {
        if let Some(asked) = self.quest_asked.take_if(|a| a.row.kind == Kind::Start) {
            self.quest_answered(&asked, false, now);
        }
    }

    /// The answer to the giver asked: XP came, or [`XP_WATCH`] passed without it.
    pub(crate) fn watch_quest_answer(&mut self, now: Instant) {
        let Some(asked) = &self.quest_asked else {
            return;
        };
        let paid = self.is_paid(asked);
        if !paid && now.duration_since(asked.at) < XP_WATCH {
            return;
        }
        if let Some(asked) = self.quest_asked.take() {
            self.quest_answered(&asked, paid, now);
        }
    }

    /// Whether the giver `asked` paid: XP rose, or an item of its reward came (the Seasoned
    /// Explorer Boots pay no XP, and were handed in for twice).
    fn is_paid(&self, asked: &Asked) -> bool {
        self.world.stats.total_xp > asked.xp_before || self.gifts_held(asked.row) > asked.gifts
    }

    /// How many of `row`'s reward items the character holds, packed or worn.
    fn gifts_held(&self, row: &Row) -> u32 {
        let gift = |w: u32| row.gives.iter().any(|(g, _)| *g == w);
        self.world
            .inventory()
            .chain(self.world.wielded())
            .filter(|o| gift(o.weenie_class_id))
            .map(|o| o.stack_size.max(1))
            .sum()
    }

    /// Whether a giver's answer to quest `id` is awaited: nothing more is done for it till then.
    pub(crate) fn is_awaiting_answer(&self, id: &str) -> bool {
        self.quest_asked.as_ref().is_some_and(|a| a.row.id == id)
    }

    /// Paid, or unpaid with the item taken or the talk heard (the giver's own "done" reply, the
    /// safe side): done, its wait begun and its flags held. Else the giver is let be a while.
    fn quest_answered(&mut self, asked: &Asked, paid: bool, now: Instant) {
        let row = asked.row;
        // A talk that takes a quest up pays nothing: heard, its flags are held, the quest begun.
        if row.kind == Kind::Start {
            tracing::info!("quest: took up {} at {}", row.id, row.giver);
            self.autoplay
                .note(format!("took up {} from {}", row.title, row.giver), now);
            self.hold_quest_flags(&row.stamps);
            // A kill task's counter starts at nothing: the board reads it from the log.
            for counter in row.stamps.iter().filter_map(|s| kill_counter(s)) {
                self.quest_log.note_taken(counter);
            }
            self.save_quest_log();
            return;
        }
        // Unpaid, a talk asking what the client cannot read, or one whose reward is XP, took the
        // server's other branch (a kill task handed in short): it is not counted done.
        let taken = match row.want {
            Want::Item(wcid) => self.carried_count(wcid) < asked.carried,
            _ => !row.has_unread() && !row.has_xp(),
        };
        if !paid && (!taken || row.repeat == Repeat::Any) {
            let key = (row.giver_wcid, asked.place.cell);
            self.autoplay.growth.givers_refused.mark(key, now);
            self.autoplay.growth.givers_means.remove(&key);
            let why = format!("{} gave nothing for {}", row.giver, row.title);
            self.autoplay.note(why, now);
            self.server_quests_due = true;
            return;
        }
        tracing::info!("quest: {} done at {} (paid: {paid})", row.id, row.giver);
        self.quest_log.note_done(row, crate::holdings::unix_now());
        self.save_quest_log();
        self.hold_quest_flags(&row.stamps);
        self.server_quests_due = true;
    }

    /// The board's wants less what is carried: what a mate may take for this character.
    pub fn quest_wants_left(&self) -> Vec<QuestWant> {
        let left = |w: &QuestWant| w.need.map(|n| n.saturating_sub(self.carried_count(w.wcid)));
        self.quest_wants
            .iter()
            .map(|w| QuestWant {
                wcid: w.wcid,
                need: left(w),
            })
            .filter(|w| w.need != Some(0))
            .collect()
    }

    /// How many of the items of weenie class `wcid` the packs hold, worn ones left out.
    pub(crate) fn carried_count(&self, wcid: u32) -> u32 {
        self.world
            .inventory()
            .filter(|o| o.weenie_class_id == wcid && o.wielder.is_none())
            .map(|o| o.stack_size.max(1))
            .sum()
    }

    /// Go and see `row`'s giver at `place`: a visit, journey and all. False when there is no way.
    pub fn visit_giver(&mut self, row: &Row, place: Place) -> bool {
        let l = ac_world::landmarks::Landmark {
            kind: ac_world::landmarks::Kind::Npc,
            name: row.giver.to_string(),
            cell: place.cell,
            at: place.at,
        };
        let ok = self.visit_landmark(&l);
        tracing::info!("quest: to {} for {} ({ok})", row.giver, row.id);
        ok
    }

    /// The character's XP per hour lately; `None` until measured (not built: design §5.3).
    pub fn xp_per_hour(&self) -> Option<f32> {
        None
    }

    /// A kill task's count heard (the server sends it only for a task held): into the log
    /// under its counter, and saved. It only observes.
    pub(crate) fn hear_kill_count(&mut self, text: &str) {
        let Some(k) = crate::refusals::kill_count(text) else {
            return;
        };
        let Some(counter) = counter_for(&k, &self.quest_log) else {
            tracing::info!("quest: no one kill task counts {}", k.plural);
            return;
        };
        if self.quest_log.kills.get(&counter) != Some(&k.done) {
            tracing::info!("quest: {counter} at {} kills", k.done);
            self.quest_log.note_kills(&counter, k.done);
            self.save_quest_log();
        }
    }

    /// Ask the server for its quest log once in the world and after each giver's answer
    /// (ACE's `@myquests`, PlayerCommands.cs:35): its solves and waits are what the log keeps.
    pub(crate) fn ask_server_quests(&mut self) {
        let ready = self.player.is_some() && self.world.player_guid.is_some();
        let quests = &self.autoplay.config.quests;
        if !self.server_quests_due || !ready || (!quests.on && quests.pursue.is_empty()) {
            return;
        }
        self.server_quests_due = false;
        self.server_quests_asked = Some(self.frame_at.max(Instant::now()));
        if let Err(e) = self.act(crate::action::Action::ServerCommand("myquests".into())) {
            tracing::info!("quest: asking the server's quest log: {e}");
        }
    }

    /// A line of the server's quest log: a kill task's count, a quest's solves, a timer's wait
    /// and the flag held, into the log and saved when anything changed.
    pub(crate) fn hear_server_quest(&mut self, text: &str) {
        let Some(q) = crate::refusals::quest_record(text) else {
            return;
        };
        self.server_quests_read = true;
        let name = q.name.to_ascii_lowercase();
        self.server_quests_listed.insert(name.clone());
        self.server_quests_heard = Some(self.frame_at.max(Instant::now()));
        let before = self.quest_log.clone();
        if let Some(counter) = kill_counter(&name) {
            self.quest_log.note_kills(counter, q.solves);
        } else if ac_world::quests::is_solves_asked(&name) {
            self.quest_log.solves.insert(name.clone(), q.solves);
        }
        if kill_counter(&name).is_none() && ac_world::quests::rows_of(&name).next().is_some() {
            let solved = Solved {
                at: q.last,
                times: q.solves,
            };
            self.quest_log.done.insert(name.clone(), solved);
        }
        let until = q.last.saturating_add(q.min_delta);
        // The server's wait stands over the one kept here, over or not.
        if q.min_delta > 0 && until > crate::holdings::unix_now() {
            self.quest_log.note_wait(&name, until);
        } else {
            self.quest_log.waits.remove(&name);
        }
        self.hold_quest_flags(std::slice::from_ref(&name));
        if self.quest_log != before {
            tracing::info!("quest: the server's log has {name}: {} solves", q.solves);
            self.save_quest_log();
            self.quest_board_at = None;
        }
    }

    /// The server's quest log said in full: a kill counter, flag or wait it did not list is not
    /// held. ACE lists every quest record the character has (PlayerCommands.cs:44-67).
    pub(crate) fn settle_server_quests(&mut self, now: Instant) {
        if !self
            .server_quests_heard
            .is_some_and(|t| now.saturating_duration_since(t) >= LISTING_QUIET)
        {
            return;
        }
        self.server_quests_heard = None;
        let listed = std::mem::take(&mut self.server_quests_listed);
        let before = self.quest_log.clone();
        let is_listed = |k: &String| listed.contains(&k.to_ascii_lowercase());
        self.quest_log.kills.retain(|c, _| is_listed(c));
        self.quest_log.waits.retain(|t, _| is_listed(t));
        self.quest_log.solves.retain(|q, _| is_listed(q));
        let gone: Vec<String> = self
            .travel
            .quests_done
            .iter()
            .filter(|f| !is_listed(f))
            .cloned()
            .collect();
        if !gone.is_empty() {
            tracing::info!("quest: the server's log has none of {gone:?}");
            self.travel.quests_done.retain(|f| is_listed(f));
            self.save_quest_flags();
            self.quest_board_at = None;
        }
        if self.quest_log != before {
            tracing::info!(
                "quest: dropped the kill counters and waits the server's log does not have"
            );
            self.save_quest_log();
            self.quest_board_at = None;
        }
    }

    /// Whether the server's quest log has had its say this session: read, or asked
    /// [`SERVER_QUESTS_WAIT`] ago with no answer (a server with `@myquests` off).
    pub(crate) fn quests_synced(&self, now: Instant) -> bool {
        self.server_quests_read
            || self
                .server_quests_asked
                .is_some_and(|t| now.saturating_duration_since(t) >= SERVER_QUESTS_WAIT)
    }

    /// Read back the quest log of earlier sessions, at login.
    pub(crate) fn load_quest_log(&mut self) {
        let Some(path) = self.quest_file(".log.json") else {
            return;
        };
        match ac_store::read_json::<QuestLog>(&path) {
            Ok(Some(log)) => self.quest_log = log,
            Ok(None) => {}
            Err(e) => tracing::warn!("quest: reading {}: {e}", path.display()),
        }
    }

    /// Write the quest log out, after a change to it.
    pub fn save_quest_log(&self) {
        let Some(path) = self.quest_file(".log.json") else {
            return;
        };
        let visible = ac_store::Visibility::Normal;
        if let Err(e) = ac_store::write_json_atomic(&path, &self.quest_log, visible) {
            tracing::warn!("quest: writing {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
mod tests;
