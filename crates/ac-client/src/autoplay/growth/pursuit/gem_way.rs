//! A portal gem had first when only its exit leads on to a pursued ground: Ithaenc's island has
//! no portal from the mainland (the Wedding Planner sells the invitation), and Corcima Castle's
//! wards are reached only by the gems their captains drop. So too what an NPC is handed to open
//! a way (`portals::npc_ways`: a 10,000 note for Faladha's portal to Aerlinthe). Either is a
//! wanted item like any other: bought, hunted or fetched; carried, the trip planner takes it.

use ac_world::quests::{Want, Yield};
use ac_world::trip::Prefs;
use ac_world::Place;

use super::super::State;
use super::section::buy_line;
use super::ChainData;
use crate::items::{NumKey, Op, Term};
use crate::profile::{Ask, Buy, LootAction, Mine, Rule, QUESTS};
use crate::Client;

/// How long an onward plan from a gem's exit is kept (guess): the map does not change.
const ONWARD_KEEP: std::time::Duration = std::time::Duration::from_secs(600);
/// Onward plans made a call, the rest on the next: 300 at once froze the window 7.6 s (Hizk Ri,
/// live); 6-24 ms each (release, measured), so a frame waits at most about 100 ms.
pub(crate) const ONWARD_PLANS: u32 = 4;

#[cfg(test)]
thread_local! {
    /// The onward plans a call in this test thread: unbounded unless a test asks for
    /// [`ONWARD_PLANS`], so a test stepping a pursuit has its gem in one board.
    pub(crate) static ONWARD_BUDGET: std::cell::Cell<u32> = const { std::cell::Cell::new(u32::MAX) };
}

/// The onward plans a call may make.
fn onward_budget() -> u32 {
    #[cfg(test)]
    return ONWARD_BUDGET.with(std::cell::Cell::get);
    #[cfg(not(test))]
    ONWARD_PLANS
}

/// What [`Client::gem_way`] found.
#[derive(Debug, PartialEq)]
pub(crate) enum GemWay {
    /// This item opens the way, had first.
    Found(GemWanted),
    /// None does.
    Nothing,
    /// Its onward plans are not all made yet: asked again, it goes on.
    Working,
}

/// The gem `quest`'s pursuit has first, since only its exit leads on to the ground.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GemWanted {
    pub quest: String,
    pub wcid: u32,
    pub name: String,
    /// Seen carried: once gone from the pack it was used, and is wanted no more.
    pub had: bool,
}

impl Client {
    /// The gem, or item an NPC way takes, not carried, whose exit a journey goes on from to one
    /// of `grounds` and that something gives: one a shop this character reaches sells first, then
    /// one hunted or fetched, each the one landing nearest in time; `None` when none does. An NPC
    /// way's time counts the journey to its NPC too.
    pub(super) fn gem_way(&mut self, grounds: &[(u32, Place)], quests: &[String]) -> GemWay {
        let Some(here) = self.my_position().map(|p| p.truncate()) else {
            return GemWay::Nothing;
        };
        let mut fresh = 0;
        let mut unplanned = false;
        // The onward plans walk between buildings (`trip::shut_in`) before any journey is planned.
        self.tell_building_cells();
        let level = self.world.stats.level.max(1) as u32;
        let goals: Vec<Place> = grounds.iter().map(|g| self.planning_place(g.1)).collect();
        // Each way an item opens: the item, its name, where it lands, and the NPC it is handed to.
        let mut ways: Vec<(u32, String, Place, Option<Place>)> = ac_world::gems::all()
            .iter()
            .map(|g| {
                let exit = Place {
                    at: g.at,
                    cell: g.cell,
                };
                (g.wcid, g.name.clone(), exit, None)
            })
            .collect();
        let all = ac_world::portals::npc_ways();
        let npcs = all
            .iter()
            .filter(|w| w.usable_by(level, &w.needs) && !self.is_npc_way_refused(w.npc));
        for w in npcs.collect::<Vec<_>>() {
            let Some((item, name)) = w.item.zip(w.item.and_then(item_name)) else {
                continue;
            };
            let exit = Place {
                at: w.to,
                cell: w.to_cell,
            };
            let npc = Place {
                at: w.at,
                cell: w.cell,
            };
            ways.push((item, name, exit, Some(npc)));
        }
        // (hunted or fetched, seconds on from the exit), the item
        let mut best: Option<((bool, f32), GemWanted)> = None;
        let unix = crate::holdings::unix_now();
        // On past NPC ways taking nothing; none found, past ways taking what a source gives, for an
        // NPC way's item: Hizk Ri's plate before its Phial (hizk_ris_plate_is_wanted_first...).
        for chained in [false, true] {
            if best.is_some() {
                break;
            }
            // The onward ways, sifted once a pass: sifted per way, every shop and source was read
            // for every NPC way's item, and the board froze the window 7.6 s (Hizk Ri, live).
            let open: Vec<&ac_world::portals::NpcWay> = all
                .iter()
                .filter(|w| w.item.is_none_or(|i| chained && can_be_had(i)))
                .filter(|w| w.usable_by(level, quests))
                .filter(|w| !self.is_npc_way_refused(w.npc))
                .collect();
            // The cheap checks and the onward plan come before the journey to an NPC: planned for
            // every NPC way first, a quest board took 15 s and froze the window.
            for (wcid, name, exit, npc) in ways.iter().cloned() {
                if chained && npc.is_none() {
                    continue;
                }
                // One whose pickup stamp waits is not wanted: the board's obtain waits on it, which
                // dropped the want and had it wanted again every board (the Adjanite Gem, 72000 s).
                if self.carried_count(wcid) > 0 || self.quest_log.pickup_wait(wcid, unix).is_some()
                {
                    continue;
                }
                let want = Want::Item(wcid);
                // Every shop's stock read only for what some shop sells: read for each of 776
                // ways, every frame, it was the most of a board's 38 ms floor.
                let sold = is_sold(wcid)
                    .then(|| ac_world::shops::selling_wcid(wcid, here).into_iter().next())
                    .flatten();
                let given = ac_world::quests::sources_of(&want).any(|s| s.kind != Yield::Vendor);
                if sold.is_none() && !given {
                    continue;
                }
                let prefs: Prefs = self.travel_prefs().in_dungeon(exit.is_indoors());
                let onward = ac_world::trip::Ways {
                    portals: Vec::new(),
                    npcs: (open.iter())
                        .filter(|w| w.item != Some(wcid))
                        .map(|w| (*w).clone())
                        .collect(),
                };
                let mut on: Option<f32> = None;
                for goal in &goals {
                    match self.onward_seconds(exit, *goal, quests, prefs, &onward, &mut fresh) {
                        Some(Some(s)) => on = Some(on.map_or(s, |o: f32| o.min(s))),
                        Some(None) => {}
                        None => unplanned = true,
                    }
                }
                let Some(on) = on else {
                    continue;
                };
                let bought_beats = best.as_ref().is_some_and(|(b, _)| !b.0 && b.1 <= on);
                if bought_beats {
                    continue;
                }
                // A flag it asks too comes on the way (the Enchanted Dais's OnBrowerkQuest, the
                // Watcher's): the journey to it may pass flags at a day each; `flag_way` has them first.
                let first = match npc {
                    None => 0.0,
                    Some(npc) => {
                        let flags = Some(super::flag_way::FLAG_SECONDS);
                        match self.kept_journey(npc, quests, flags, &mut fresh) {
                            Some(Some(s)) => s,
                            Some(None) => continue,
                            None => {
                                unplanned = true;
                                continue;
                            }
                        }
                    }
                };
                let secs = on + first;
                // A shop reached buys it on a run; else it is hunted or fetched.
                let mut bought = false;
                if let Some(shop) = sold {
                    let counter = Place {
                        at: shop.at,
                        cell: shop.cell,
                    };
                    match self.kept_journey(counter, quests, None, &mut fresh) {
                        Some(s) => bought = s.is_some(),
                        None => {
                            unplanned = true;
                            continue;
                        }
                    }
                }
                if !bought && !given {
                    continue;
                }
                let key = (!bought, secs);
                if best
                    .as_ref()
                    .is_some_and(|(b, _)| (b.0, b.1) <= (key.0, key.1))
                {
                    continue;
                }
                let wanted = GemWanted {
                    quest: String::new(),
                    wcid,
                    name,
                    had: false,
                };
                best = Some((key, wanted));
            }
        }
        match best {
            _ if unplanned => GemWay::Working,
            Some((_, g)) => GemWay::Found(g),
            None => GemWay::Nothing,
        }
    }

    /// [`Client::journey_plan_with`]'s seconds to `goal` from this landblock (`Some(None)`: no
    /// way), kept [`ONWARD_KEEP`]; `None` when not kept and a plan was made this call. One from
    /// here takes 150-450 ms (sampled live: three a frame, made again every frame, froze it).
    fn kept_journey(
        &mut self,
        goal: Place,
        quests: &[String],
        flags: Option<f32>,
        fresh: &mut u32,
    ) -> Option<Option<f32>> {
        use std::hash::{Hash, Hasher};
        let level = self.world.stats.level.max(1) as u32;
        let here = self.player.as_ref().map_or(0, |p| p.cell >> 16);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            "from here",
            here,
            goal.cell,
            goal.at.to_array().map(f32::to_bits),
        )
            .hash(&mut h);
        (level, quests, flags.map(f32::to_bits)).hash(&mut h);
        // What the planner reads that can change: gems, recalls and level (`journey_means`), and
        // what an NPC way takes, carried (the plate the Pillar takes).
        self.journey_means().hash(&mut h);
        let mut taken: Vec<u32> = (ac_world::portals::npc_ways().iter())
            .filter_map(|w| w.item)
            .filter(|i| self.carried_count(*i) > 0)
            .collect();
        taken.sort_unstable();
        taken.dedup();
        taken.hash(&mut h);
        let key = h.finish();
        let now = self.frame_at;
        let memo = &self.autoplay.growth.onward_memo;
        if let Some((secs, at)) = memo.get(&key) {
            if now.saturating_duration_since(*at) < ONWARD_KEEP {
                return Some(*secs);
            }
        }
        // Alone in its call: it weighs as a whole call's onward plans.
        let budget = onward_budget();
        if *fresh > 0 && budget != u32::MAX {
            return None;
        }
        *fresh = fresh.saturating_add(ONWARD_PLANS);
        let secs = self
            .journey_plan_with(goal, quests, flags)
            .map(|t| t.seconds);
        let memo = &mut self.autoplay.growth.onward_memo;
        memo.insert(key, (secs, now));
        Some(secs)
    }

    /// Seconds from `exit` to `goal` by walking and `onward` (`Some(None)`: no way), kept
    /// [`ONWARD_KEEP`] for the same level, flags, preferences and NPC ways; `None` when not kept
    /// and `fresh` plans have been made, [`ONWARD_PLANS`] a call.
    fn onward_seconds(
        &mut self,
        exit: Place,
        goal: Place,
        quests: &[String],
        prefs: Prefs,
        onward: &ac_world::trip::Ways,
        fresh: &mut u32,
    ) -> Option<Option<f32>> {
        use std::hash::{Hash, Hasher};
        let level = self.world.stats.level.max(1) as u32;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for p in [exit, goal] {
            (p.cell, p.at.to_array().map(f32::to_bits)).hash(&mut h);
        }
        let npcs: Vec<u32> = onward.npcs.iter().map(|w| w.npc).collect();
        (level, quests, format!("{prefs:?}"), npcs).hash(&mut h);
        let key = h.finish();
        let now = self.frame_at;
        let memo = &mut self.autoplay.growth.onward_memo;
        if let Some((secs, at)) = memo.get(&key) {
            if now.saturating_duration_since(*at) < ONWARD_KEEP {
                return Some(*secs);
            }
        }
        if *fresh >= onward_budget() {
            return None;
        }
        *fresh += 1;
        let secs = ac_world::trip::plan_with_ways(
            exit,
            goal,
            level,
            quests,
            &[],
            &[],
            &[],
            &[],
            prefs,
            onward,
        )
        .map(|t| t.seconds);
        let memo = &mut self.autoplay.growth.onward_memo;
        memo.retain(|_, (_, at)| now.saturating_duration_since(*at) < ONWARD_KEEP);
        memo.insert(key, (secs, now));
        Some(secs)
    }

    /// The weenie classes of the gems the pursuit wants, had or not.
    pub(crate) fn wanted_gems(&self) -> Vec<u32> {
        let gems = &self.autoplay.growth.pursuit_gems;
        gems.iter().map(|g| g.wcid).collect()
    }

    /// Mark each wanted gem carried as had, and let one had and gone from the pack go: used. A
    /// gem come to hand opens ways: every ground, and its quest, passed over for want of one is
    /// tried again (the plate landed a packet after its pickup's board passed Hizk Ri over).
    pub(super) fn keep_gem_ways(&mut self) {
        self.recall_gem_ways();
        let carried: Vec<bool> = self
            .autoplay
            .growth
            .pursuit_gems
            .iter()
            .map(|g| self.carried_count(g.wcid) > 0)
            .collect();
        let st = &mut self.autoplay.growth;
        let mut came = Vec::new();
        let mut i = 0;
        st.pursuit_gems.retain_mut(|g| {
            let now_carried = carried[i];
            i += 1;
            if g.had && !now_carried {
                tracing::info!("pursuit: {}: {} used", g.quest, g.name);
                return false;
            }
            if now_carried && !g.had {
                came.push(g.quest.clone());
            }
            g.had |= now_carried;
            true
        });
        if !came.is_empty() {
            st.skip.retain(|_| false);
            st.pursuit_held.retain(|id, _| !came.contains(id));
            self.quest_board_at = None;
        }
    }
}

impl Client {
    /// The gems the profile's Quests section still keeps for a pursued quest, wanted again: the
    /// wanted gems are not kept between sessions, the section is, and rewritten without them its
    /// buy line went from under a run set off for it.
    fn recall_gem_ways(&mut self) {
        let who = self.world.stats.name.trim().to_string();
        let Some(profile) = self.loot_profile() else {
            return;
        };
        let pursued: Vec<String> = self
            .autoplay
            .config
            .quests
            .pursue
            .iter()
            .map(|p| p.id.clone())
            .collect();
        for r in profile
            .rules
            .iter()
            .filter(|r| r.is_quest_entry(&who) && pursued.contains(&r.quest))
        {
            let class = r.all.iter().find_map(|a| match a {
                Ask::Item(Term::Num(NumKey::Class, Op::Eq, w)) => Some(*w as u32),
                _ => None,
            });
            let Some(gem) = class.and_then(ac_world::gems::of) else {
                continue;
            };
            let st = &self.autoplay.growth;
            let wanted = |g: &GemWanted| g.quest == r.quest && g.wcid == gem.wcid;
            if r.name != format!("{}: {}", r.quest, gem.name) || st.pursuit_gems.iter().any(wanted)
            {
                continue;
            }
            let had = self.carried_count(gem.wcid) > 0;
            tracing::info!("pursuit: {}: {} wanted still", r.quest, gem.name);
            self.autoplay.growth.pursuit_gems.push(GemWanted {
                quest: r.quest.clone(),
                wcid: gem.wcid,
                name: gem.name.clone(),
                had,
            });
        }
    }
}

impl State {
    /// Have `quest`'s pursuit get `gem` first, in place of any gem it wanted and has not had: one
    /// had stays wanted, kept until its way takes it.
    pub(super) fn want_gem(&mut self, quest: &str, gem: GemWanted) {
        self.pursuit_gems.retain(|g| g.quest != quest || g.had);
        self.pursuit_gems.push(GemWanted {
            quest: quest.to_string(),
            ..gem
        });
    }
}

/// `who`'s Quests section entries for `gem`: kept, one at a time, and bought when a shop sells it.
pub(super) fn gem_entries(gem: &GemWanted, who: &str) -> (Vec<Rule>, Option<Buy>) {
    // And what its chain needs, the gem not yet had: the Caulnalain Key its gate makes it from,
    // left on a Shadow Lieutenant while he hunted on for one (a_wanted_gems_key_is_kept).
    let mut items = vec![(gem.wcid, gem.name.clone())];
    if !gem.had {
        items.extend(crate::quest_log::chain_items(gem.wcid));
    }
    let rules = items
        .into_iter()
        .map(|(wcid, name)| Rule {
            name: format!("{}: {name}", gem.quest),
            group: QUESTS.into(),
            action: LootAction::Keep,
            all: vec![
                Ask::Me(Mine::Name(who.to_string())),
                Ask::Item(Term::Num(NumKey::Class, Op::Eq, wcid as f64)),
            ],
            keep_up_to: Some(1),
            quest: gem.quest.clone(),
            ..Default::default()
        })
        .collect();
    let buy = buy_line(gem.wcid, &gem.name, 1, &ChainData).map(|b| Buy {
        when: vec![Mine::Name(who.to_string())],
        group: QUESTS.into(),
        quest: gem.quest.clone(),
        ..b
    });
    (rules, buy)
}

/// Whether some shop sells `wcid`.
fn is_sold(wcid: u32) -> bool {
    static SOLD: std::sync::OnceLock<std::collections::HashSet<u32>> = std::sync::OnceLock::new();
    let sold = SOLD.get_or_init(|| {
        let shops = ac_world::shops::all().iter();
        shops.flat_map(|s| &s.sells).map(|w| w.wcid).collect()
    });
    sold.contains(&wcid)
}

/// Whether some shop sells `wcid` or some quest source gives it.
fn can_be_had(wcid: u32) -> bool {
    is_sold(wcid)
        || ac_world::quests::sources_of(&Want::Item(wcid))
            .next()
            .is_some()
}

/// An item's name, as a shop or a quest source has it, read once.
fn item_name(wcid: u32) -> Option<String> {
    static NAMES: std::sync::OnceLock<std::collections::HashMap<u32, String>> =
        std::sync::OnceLock::new();
    let names = NAMES.get_or_init(|| {
        // The first shop's name, else the first quest row's.
        let mut m = std::collections::HashMap::new();
        for w in ac_world::shops::all().iter().flat_map(|s| &s.sells) {
            m.entry(w.wcid).or_insert_with(|| w.name.clone());
        }
        for r in ac_world::quests::all() {
            if let (Want::Item(w), Some(i)) = (&r.want, r.item.as_ref()) {
                m.entry(*w).or_insert_with(|| i.name.to_string());
            }
        }
        m
    });
    names.get(&wcid).cloned()
}
