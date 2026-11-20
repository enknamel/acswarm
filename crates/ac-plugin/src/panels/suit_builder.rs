//! The Suit Builder window (docs/suit-builder-design.md §8): a brief on the left (the wearer,
//! spell families at a tier, rating minimums, set counts, the allowed slots), on the right the
//! best suits or the requirements that block every suit. The search runs on its own thread over
//! a copy of the holdings store; the window opens from the Items window and the menu.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ac_client::holdings::{self, unix_now};
use ac_client::suit::{holder_of, snapshot_gear, spell_facts};
use ac_formats::spell_table::SpellTable;
use ac_suit::slots::{slot_names, GROUPS};
use ac_suit::{
    build_suits, Brief, Cut, Excluded, Gear, Rating, RatingGoal, Requirement, SetGoal, Slots,
    SpellFacts, SpellGoal, SuitAnswer, Wearer,
};

use super::{caption, title_bar, window};
use crate::{egui, Ctx, Plugin, Settings};

/// The window's action id (its key and open requests) and window name.
pub(crate) const ID: &str = "suit_builder";
/// A snapshot older than this is marked stale: a day, in seconds (design §11, item 9).
const STALE_AFTER: u64 = 24 * 3600;
/// Spell-family matches shown under the search line.
const SHOWN_FAMILIES: usize = 8;
/// Words a cantrip's name starts with, weakest first.
const TIER_WORDS: [&str; 4] = ["Minor", "Major", "Epic", "Legendary"];

/// Whose gear a suit may use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Sources {
    /// The wearer's own gear only.
    Wearer,
    /// Every character on this world but the mules.
    Characters,
    /// Every character, mules included.
    #[default]
    Everyone,
}

impl Sources {
    const ALL: [Sources; 3] = [Sources::Wearer, Sources::Characters, Sources::Everyone];

    fn label(self) -> &'static str {
        match self {
            Sources::Wearer => "the wearer's own",
            Sources::Characters => "every character but mules",
            Sources::Everyone => "every character and mule",
        }
    }
}

/// The window's state; the brief survives a restart, the inputs being typed do not.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct State {
    pub brief: Brief,
    pub sources: Sources,
    /// (account, character) to dress; `None` is the character at the window.
    pub wearer: Option<(String, String)>,
    #[serde(skip)]
    pub spell_search: String,
    #[serde(skip)]
    pub rating_pick: usize,
    #[serde(skip)]
    pub rating_min: i32,
    #[serde(skip)]
    pub set_pick: u32,
    #[serde(skip)]
    pub set_count: u32,
    #[serde(skip)]
    pub tab: usize,
}

/// A spell family the picker offers: a category and its strengths, weakest first.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Family {
    pub category: u32,
    pub name: String,
    /// (power, the spell's name at that power).
    pub tiers: Vec<(u32, String)>,
}

/// The spell families worth asking for: every category a cantrip or a set bonus gives the
/// wearer, each with all of its strengths.
pub(crate) fn families_of(table: &SpellTable, facts: &SpellFacts) -> Vec<Family> {
    let is_cantrip = |name: &str| {
        TIER_WORDS
            .iter()
            .any(|w| name.starts_with(&format!("{w} ")))
    };
    let mut wanted: Vec<u32> = table
        .spells
        .iter()
        .filter(|(id, sp)| {
            is_cantrip(&sp.name) && facts.spells.get(id).is_some_and(|f| f.on_wearer)
        })
        .map(|(_, sp)| sp.category)
        .collect();
    for tiers in facts.sets.values() {
        for (_, spells) in tiers {
            wanted.extend(
                spells
                    .iter()
                    .filter_map(|s| facts.spells.get(s))
                    .map(|f| f.category),
            );
        }
    }
    wanted.sort_unstable();
    wanted.dedup();
    let mut out: Vec<Family> = wanted
        .into_iter()
        .map(|category| {
            let mut spells: Vec<(u32, u32, &str)> = table
                .spells
                .iter()
                .filter(|(id, sp)| {
                    sp.category == category && facts.spells.get(id).is_some_and(|f| f.on_wearer)
                })
                .map(|(id, sp)| (sp.power, *id, sp.name.as_str()))
                .collect();
            spells.sort_unstable();
            spells.dedup_by_key(|s| s.0);
            let named = spells.iter().find(|s| is_cantrip(s.2)).or(spells.first());
            let name = named.map_or(String::new(), |s| {
                let word = s.2.split(' ').next().unwrap_or("");
                if TIER_WORDS.contains(&word) {
                    s.2[word.len() + 1..].to_string()
                } else {
                    s.2.to_string()
                }
            });
            Family {
                category,
                name,
                tiers: spells.iter().map(|s| (s.0, s.2.to_string())).collect(),
            }
        })
        .filter(|f| !f.name.is_empty())
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// A set's name in the window: its id and the first spell its top tier grants.
fn set_label(facts: &SpellFacts, table: Option<&SpellTable>, set: u32) -> String {
    let spell = facts
        .sets
        .get(&set)
        .and_then(|tiers| tiers.last())
        .and_then(|(_, spells)| spells.first())
        .and_then(|&id| table.and_then(|t| t.get(id)))
        .map(|sp| sp.name.clone());
    match spell {
        Some(name) => format!("set {set} ({name})"),
        None => format!("set {set}"),
    }
}

/// Where one gear sits, for the result table.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Place {
    pub account: String,
    pub character: String,
    /// "worn", "pack" or the side pack's name.
    pub at: String,
    pub mule: bool,
    /// Seconds since its snapshot was taken.
    pub age: u64,
}

/// A finished search with the inputs it ran on, so the result can name every gear.
pub(crate) struct Built {
    pub answer: SuitAnswer,
    pub gear: Vec<Gear>,
    pub places: Vec<Place>,
    /// The wearer's account and character.
    pub wearer: (String, String),
    pub took: Duration,
}

/// A search on its thread.
struct Job {
    rx: Receiver<(SuitAnswer, Duration)>,
    stop: Arc<AtomicBool>,
    started: Instant,
    gear: Vec<Gear>,
    places: Vec<Place>,
    wearer: (String, String),
}

/// The spell table's facts, read once.
struct Tables {
    table: std::rc::Rc<SpellTable>,
    facts: Arc<SpellFacts>,
    families: Vec<Family>,
}

/// The Suit Builder window.
#[derive(Default)]
pub(crate) struct SuitBuilder {
    show: bool,
    state: State,
    tables: Option<Tables>,
    job: Option<Job>,
    built: Option<Built>,
    /// Why the last Build did not start.
    problem: Option<String>,
}

/// A requirement in words.
fn requirement_label(
    req: &Requirement,
    families: &[Family],
    facts: &SpellFacts,
    table: Option<&SpellTable>,
) -> String {
    match req {
        Requirement::Spell(goal) => spell_goal_label(goal, families),
        Requirement::Rating(r) => format!("{} Rating ≥ {}", r.rating.name(), r.min),
        Requirement::Set(s) => format!("{} ≥ {} pieces", set_label(facts, table, s.set), s.count),
    }
}

/// A spell goal as the weakest spell of its family at or above the asked power.
fn spell_goal_label(goal: &SpellGoal, families: &[Family]) -> String {
    families
        .iter()
        .find(|f| f.category == goal.category)
        .and_then(|f| f.tiers.iter().find(|(p, _)| *p >= goal.power))
        .map_or(
            format!("category {} at power {}", goal.category, goal.power),
            |(_, name)| name.clone(),
        )
}

/// Why a gear was left out, in words.
fn excluded_label(why: Excluded) -> String {
    match why {
        Excluded::NotAppraised => "not appraised (Refresh in the Items window)".into(),
        Excluded::CoverageUnknown => "coverage unknown".into(),
        Excluded::PartialCoverage => "underclothes without full coverage".into(),
        Excluded::ExtremityClothing => "cloth on head, hands or feet (choice off)".into(),
        Excluded::Robe => "robe or other outer clothing (choice off)".into(),
        Excluded::Hands => "weapon or shield (choice off)".into(),
        Excluded::SigilLocked => "aetheria slot not unlocked".into(),
        Excluded::Unwearable => "not wearable".into(),
        Excluded::Wield(7, _, level) => format!("needs level {level}"),
        Excluded::Wield(kind, what, at) => format!("wield requirement {kind}/{what} ≥ {at}"),
        Excluded::HeritageArmor => "armour for another heritage".into(),
        Excluded::AttunedElsewhere => "attuned on another character".into(),
        Excluded::NoAllowedSlot => "fits no allowed slot".into(),
    }
}

/// How old a snapshot is, in words.
fn age_label(age: u64) -> String {
    match age {
        0..=89 => "now".into(),
        90..=3599 => format!("{}m ago", age / 60),
        3600..=86_399 => format!("{}h ago", age / 3600),
        _ => format!("{}d ago", age / 86_400),
    }
}

/// The best suit as lines of text, for the clipboard.
fn suit_text(built: &Built, at: usize, label: &dyn Fn(&Requirement) -> String) -> String {
    let Some(suit) = built.answer.suits.get(at) else {
        return String::new();
    };
    let mut out = format!(
        "Suit for {}: armour {}, {} cuts, {} gives\n",
        built.wearer.1, suit.armor, suit.steps, suit.gives
    );
    for p in &suit.pieces {
        let g = &built.gear[p.gear];
        let place = &built.places[p.gear];
        let cuts: Vec<&str> = p.cuts.iter().map(|c| c.name()).collect();
        let brings: Vec<String> = p.brings.iter().map(label).collect();
        out.push_str(&format!(
            "{}: {} ({}, {}){}{}\n",
            slot_names(p.slots).join(", "),
            g.name,
            place.character,
            place.at,
            if cuts.is_empty() {
                String::new()
            } else {
                format!(" cut with {}", cuts.join(" then "))
            },
            if brings.is_empty() {
                String::new()
            } else {
                format!(" -- {}", brings.join(", "))
            },
        ));
    }
    out
}

impl SuitBuilder {
    /// The spell facts, read from the session's archives the first time they are needed.
    fn ensure_tables(&mut self, cx: &mut Ctx) {
        if self.tables.is_some() {
            return;
        }
        let Some(table) = cx.try_client().and_then(|c| c.assets.spell_table().ok()) else {
            return;
        };
        let facts = Arc::new(spell_facts(&table));
        let families = families_of(&table, &facts);
        self.tables = Some(Tables {
            table,
            facts,
            families,
        });
    }

    /// Who the brief dresses: its choice, else the character at the window.
    fn wearer_key(&self, cx: &mut Ctx) -> Option<(String, String)> {
        self.state.wearer.clone().or_else(|| {
            cx.try_client()
                .map(|c| {
                    (
                        c.config.account.clone(),
                        c.world.stats.name.trim().to_string(),
                    )
                })
                .filter(|(_, n)| !n.is_empty())
        })
    }

    /// Start a search over the store's gear on this world.
    fn start(&mut self, cx: &mut Ctx) {
        self.problem = None;
        let Some(tables) = &self.tables else {
            self.problem = Some("The spell table is not loaded: log a character in.".into());
            return;
        };
        let Some((account, character)) = self.wearer_key(cx) else {
            self.problem = Some("Choose whom to dress.".into());
            return;
        };
        let here = cx
            .try_client()
            .map(|c| c.config.host.clone())
            .unwrap_or_default();
        let mules = super::holdings::mule_accounts(cx.board, &here);
        let live = cx.try_client().filter(|c| {
            c.config.account.eq_ignore_ascii_case(&account)
                && c.world.stats.name.trim() == character
        });
        let live_sheet = live.and_then(|c| c.suit_wearer());
        let now = unix_now();
        let store = holdings::store();
        let mut sheet: Option<Wearer> = live_sheet;
        let mut gear = Vec::new();
        let mut places = Vec::new();
        for h in store.on_server(&here) {
            let is_wearer = h.account.eq_ignore_ascii_case(&account) && h.character == character;
            if is_wearer && sheet.is_none() {
                sheet = h.sheet.clone();
            }
            let mule = mules.iter().any(|m| m.eq_ignore_ascii_case(&h.account));
            let take = match self.state.sources {
                Sources::Wearer => is_wearer,
                Sources::Characters => is_wearer || !mule,
                Sources::Everyone => true,
            };
            if !take {
                continue;
            }
            for (g, record) in snapshot_gear(h)
                .into_iter()
                .zip(h.items.iter().filter(|r| r.valid_locations != 0))
            {
                places.push(Place {
                    account: h.account.clone(),
                    character: h.character.clone(),
                    at: h.place_of(record),
                    mule,
                    age: now.saturating_sub(h.taken_at),
                });
                gear.push(g);
            }
        }
        drop(store);
        let Some(mut wearer) = sheet else {
            self.problem = Some(format!("No sheet for {character} yet: log it in once."));
            return;
        };
        wearer.holder = holder_of(&account, &character);
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (facts, brief, flag, inputs) = (
            tables.facts.clone(),
            self.state.brief.clone(),
            stop.clone(),
            gear.clone(),
        );
        let spawned = std::thread::Builder::new()
            .name("suit builder".into())
            .spawn(move || {
                let started = Instant::now();
                let answer = build_suits(&inputs, &wearer, &facts, &brief, &flag);
                let _ = tx.send((answer, started.elapsed()));
            });
        if spawned.is_err() {
            self.problem = Some("Could not start the search thread.".into());
            return;
        }
        self.job = Some(Job {
            rx,
            stop,
            started: Instant::now(),
            gear,
            places,
            wearer: (account, character),
        });
    }

    /// Take a finished search's answer.
    fn poll(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        match job.rx.try_recv() {
            Ok((answer, took)) => {
                let job = self.job.take().expect("checked above");
                self.state.tab = 0;
                self.built = Some(Built {
                    answer,
                    gear: job.gear,
                    places: job.places,
                    wearer: job.wearer,
                    took,
                });
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.job = None;
                self.problem = Some("The search stopped without an answer.".into());
            }
        }
    }
}

/// What the player did in the window this frame.
#[derive(Debug, Default, PartialEq)]
struct Actions {
    build: bool,
    cancel: bool,
    /// Bring these (mule account, guid) to the wearer's account.
    deliver: Vec<(String, u32)>,
    copy: Option<String>,
}

/// The characters on this world, for the wearer picker.
fn characters_here(here: &str) -> Vec<(String, String)> {
    let store = holdings::store();
    let mut out: Vec<(String, String)> = store
        .on_server(here)
        .map(|h| (h.account.clone(), h.character.clone()))
        .collect();
    out.sort();
    out
}

/// The sets the world's gear carries, with how many pieces of each are held.
fn sets_held(here: &str) -> BTreeMap<u32, u32> {
    let store = holdings::store();
    let mut out = BTreeMap::new();
    for h in store.on_server(here) {
        for r in &h.items {
            if r.set_id != 0 {
                *out.entry(r.set_id).or_default() += 1;
            }
        }
    }
    out
}

fn brief_panel(
    ui: &mut egui::Ui,
    st: &mut State,
    tables: Option<&Tables>,
    chars: &[(String, String)],
    sets: &BTreeMap<u32, u32>,
) {
    let wearer_text = st
        .wearer
        .as_ref()
        .map_or("the character at the window".to_string(), |(_, c)| {
            c.clone()
        });
    ui.horizontal(|ui| {
        ui.label("Dress");
        egui::ComboBox::from_id_salt("suit.wearer")
            .selected_text(wearer_text)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut st.wearer, None, "the character at the window");
                for (account, character) in chars {
                    let key = Some((account.clone(), character.clone()));
                    ui.selectable_value(&mut st.wearer, key, format!("{character} ({account})"));
                }
            });
    });
    ui.horizontal(|ui| {
        ui.label("From");
        egui::ComboBox::from_id_salt("suit.sources")
            .selected_text(st.sources.label())
            .show_ui(ui, |ui| {
                for s in Sources::ALL {
                    ui.selectable_value(&mut st.sources, s, s.label());
                }
            });
    });
    ui.separator();
    ui.label(egui::RichText::new("Spells").strong());
    let Some(tables) = tables else {
        caption(ui, "The spell table loads with a character in the world.");
        return;
    };
    ui.add(
        egui::TextEdit::singleline(&mut st.spell_search)
            .id_salt("suit.spell_search")
            .hint_text("family: strength, invulnerability, war magic")
            .desired_width(300.0),
    );
    let needle = st.spell_search.trim().to_lowercase();
    if !needle.is_empty() {
        for family in tables
            .families
            .iter()
            .filter(|f| f.name.to_lowercase().contains(&needle))
            .take(SHOWN_FAMILIES)
        {
            ui.horizontal_wrapped(|ui| {
                ui.label(&family.name);
                for (power, name) in &family.tiers {
                    let word = name.split(' ').next().unwrap_or("");
                    let short = if TIER_WORDS.contains(&word) {
                        word.to_string()
                    } else {
                        format!("{power}")
                    };
                    let goal = SpellGoal {
                        category: family.category,
                        power: *power,
                    };
                    if ui.small_button(short).on_hover_text(name).clicked()
                        && !st.brief.spells.contains(&goal)
                    {
                        st.brief.spells.retain(|g| g.category != family.category);
                        st.brief.spells.push(goal);
                    }
                }
            });
        }
    }
    let mut drop_spell = None;
    for (at, goal) in st.brief.spells.iter().enumerate() {
        ui.horizontal(|ui| {
            if ui.small_button("x").clicked() {
                drop_spell = Some(at);
            }
            ui.label(spell_goal_label(goal, &tables.families));
        });
    }
    if let Some(at) = drop_spell {
        st.brief.spells.remove(at);
    }
    ui.separator();
    ui.label(egui::RichText::new("Ratings").strong());
    ui.horizontal(|ui| {
        let pick = Rating::ALL[st.rating_pick.min(Rating::ALL.len() - 1)];
        egui::ComboBox::from_id_salt("suit.rating")
            .selected_text(pick.name())
            .show_ui(ui, |ui| {
                for (at, r) in Rating::ALL.iter().enumerate() {
                    ui.selectable_value(&mut st.rating_pick, at, r.name());
                }
            });
        ui.label("≥");
        ui.add(egui::DragValue::new(&mut st.rating_min).range(1..=200));
        if ui.small_button("Add").clicked() {
            st.brief.ratings.retain(|g| g.rating != pick);
            st.brief.ratings.push(RatingGoal {
                rating: pick,
                min: st.rating_min.max(1),
            });
        }
    });
    let mut drop_rating = None;
    for (at, goal) in st.brief.ratings.iter().enumerate() {
        ui.horizontal(|ui| {
            if ui.small_button("x").clicked() {
                drop_rating = Some(at);
            }
            ui.label(format!("{} Rating ≥ {}", goal.rating.name(), goal.min));
        });
    }
    if let Some(at) = drop_rating {
        st.brief.ratings.remove(at);
    }
    ui.separator();
    ui.label(egui::RichText::new("Sets").strong());
    if sets.is_empty() {
        caption(ui, "No set pieces known on this world.");
    } else {
        ui.horizontal(|ui| {
            if !sets.contains_key(&st.set_pick) {
                st.set_pick = *sets.keys().next().expect("not empty");
            }
            let label = |set: u32| {
                format!(
                    "{} · {} held",
                    set_label(&tables.facts, Some(&tables.table), set),
                    sets[&set]
                )
            };
            egui::ComboBox::from_id_salt("suit.set")
                .selected_text(label(st.set_pick))
                .width(220.0)
                .show_ui(ui, |ui| {
                    for &set in sets.keys() {
                        ui.selectable_value(&mut st.set_pick, set, label(set));
                    }
                });
            ui.label("≥");
            ui.add(egui::DragValue::new(&mut st.set_count).range(1..=10));
            if ui.small_button("Add").clicked() {
                let set = st.set_pick;
                st.brief.sets.retain(|g| g.set != set);
                st.brief.sets.push(SetGoal {
                    set,
                    count: st.set_count.max(1),
                });
            }
        });
    }
    let mut drop_set = None;
    for (at, goal) in st.brief.sets.iter().enumerate() {
        ui.horizontal(|ui| {
            if ui.small_button("x").clicked() {
                drop_set = Some(at);
            }
            ui.label(format!(
                "{} ≥ {} pieces",
                set_label(&tables.facts, Some(&tables.table), goal.set),
                goal.count
            ));
        });
    }
    if let Some(at) = drop_set {
        st.brief.sets.remove(at);
    }
    ui.separator();
    ui.label(egui::RichText::new("Slots it may use").strong());
    egui::Grid::new("suit.slots").num_columns(3).show(ui, |ui| {
        let groups = GROUPS.iter().filter(|(_, slots)| {
            st.brief.choices.hands || !slots.meets(Slots::MAIN_HAND.union(Slots::OFF_HAND))
        });
        for (at, (name, slots)) in groups.enumerate() {
            let mut on = st.brief.allowed.has(*slots);
            if ui.checkbox(&mut on, *name).changed() {
                st.brief.allowed = if on {
                    st.brief.allowed.union(*slots)
                } else {
                    Slots(st.brief.allowed.0 & !slots.0)
                };
            }
            if at % 3 == 2 {
                ui.end_row();
            }
        }
    });
    let c = &mut st.brief.choices;
    ui.checkbox(
        &mut c.tailoring,
        "Cut multi-slot armour with reduction tools",
    );
    ui.checkbox(&mut c.extremity_clothing, "Cloth caps, gloves and shoes");
    ui.checkbox(&mut c.robes, "Robes and other outer clothing");
    ui.checkbox(&mut c.hands, "Weapons and shields");
    ui.horizontal(|ui| {
        ui.label("Suits to show");
        ui.add(egui::DragValue::new(&mut c.alternatives).range(1..=10));
    });
}

fn result_panel(
    ui: &mut egui::Ui,
    built: &Built,
    tab: &mut usize,
    label: &dyn Fn(&Requirement) -> String,
    a: &mut Actions,
) {
    let answer = &built.answer;
    let proof = if answer.proven {
        "proven"
    } else {
        "not proven: the budget ran out"
    };
    caption(
        ui,
        format!(
            "{} nodes in {:.1} s, {proof}",
            answer.nodes,
            built.took.as_secs_f32()
        ),
    );
    if answer.suits.is_empty() {
        ui.colored_label(
            egui::Color32::from_rgb(255, 160, 120),
            "No suit meets every requirement.",
        );
        let lead = if answer.blocking.len() == 1 {
            "Nothing can meet:"
        } else {
            "These cannot all be met together:"
        };
        ui.label(lead);
        for req in &answer.blocking {
            ui.label(format!("  • {}", label(req)));
        }
    } else {
        ui.horizontal(|ui| {
            for at in 0..answer.suits.len() {
                ui.selectable_value(tab, at, format!("Suit {}", at + 1));
            }
        });
        *tab = (*tab).min(answer.suits.len() - 1);
        suit_table(ui, built, *tab, label, a);
    }
    if !answer.excluded.is_empty() {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for (_, why) in &answer.excluded {
            *counts.entry(excluded_label(*why)).or_default() += 1;
        }
        egui::CollapsingHeader::new(format!("Not considered: {}", answer.excluded.len()))
            .id_salt("suit.excluded")
            .show(ui, |ui| {
                for (why, n) in counts {
                    ui.label(format!("{n} · {why}"));
                }
            });
    }
}

fn suit_table(
    ui: &mut egui::Ui,
    built: &Built,
    at: usize,
    label: &dyn Fn(&Requirement) -> String,
    a: &mut Actions,
) {
    let suit = &built.answer.suits[at];
    caption(
        ui,
        format!(
            "Armour {} · {} cut{} · {} give{}",
            suit.armor,
            suit.steps,
            if suit.steps == 1 { "" } else { "s" },
            suit.gives,
            if suit.gives == 1 { "" } else { "s" }
        ),
    );
    egui::ScrollArea::vertical()
        .id_salt("suit.pieces")
        .max_height(330.0)
        .show(ui, |ui| {
            egui::Grid::new("suit.table")
                .striped(true)
                .spacing([8.0, 3.0])
                .show(ui, |ui| {
                    for head in ["Slots", "Item", "Held by", "Tailoring", "Brings", "AL"] {
                        ui.label(egui::RichText::new(head).strong());
                    }
                    ui.end_row();
                    for p in &suit.pieces {
                        let g = &built.gear[p.gear];
                        let place = &built.places[p.gear];
                        ui.label(slot_names(p.slots).join(", "));
                        let mut name = egui::RichText::new(&g.name);
                        if p.inactive {
                            name = name.color(egui::Color32::from_gray(150));
                        }
                        let marks = [
                            (p.needs_buffs, " (needs buffs)"),
                            (p.inactive, " (magic inactive)"),
                        ];
                        let extra: String = marks.iter().filter(|m| m.0).map(|m| m.1).collect();
                        ui.label(name).on_hover_text(extra);
                        let stale = if place.age > STALE_AFTER {
                            ", stale"
                        } else {
                            ""
                        };
                        let mule = if place.mule { " [mule]" } else { "" };
                        ui.label(format!(
                            "{}{mule} · {} · {}{stale}",
                            place.character,
                            place.at,
                            age_label(place.age)
                        ));
                        let cuts: Vec<&str> = p.cuts.iter().map(|c| c.name()).collect();
                        ui.label(if cuts.is_empty() {
                            "-".to_string()
                        } else {
                            cuts.join(", then ")
                        });
                        let brings: Vec<String> = p.brings.iter().map(label).collect();
                        ui.label(brings.join(", "));
                        ui.label(if g.armor_level > 0 {
                            g.armor_level.to_string()
                        } else {
                            String::new()
                        });
                        ui.end_row();
                    }
                });
        });
    let ratings: Vec<String> = suit
        .ratings
        .iter()
        .map(|(r, v)| format!("{} {v}", r.name()))
        .collect();
    if !ratings.is_empty() {
        caption(ui, format!("Ratings: {}", ratings.join(", ")));
    }
    let mut tools: BTreeMap<&str, usize> = BTreeMap::new();
    for cut in suit.pieces.iter().flat_map(|p| &p.cuts) {
        *tools.entry(Cut::name(*cut)).or_default() += 1;
    }
    if !tools.is_empty() {
        let list: Vec<String> = tools.iter().map(|(t, n)| format!("{n} × {t}")).collect();
        caption(ui, format!("Tools: {}", list.join(", ")));
    }
    let on_mules: Vec<(String, u32)> = suit
        .pieces
        .iter()
        .filter(|p| built.places[p.gear].mule)
        .map(|p| {
            (
                built.places[p.gear].account.clone(),
                built.gear[p.gear].guid,
            )
        })
        .collect();
    let others: Vec<String> = suit
        .pieces
        .iter()
        .filter(|p| !built.places[p.gear].mule && built.places[p.gear].character != built.wearer.1)
        .map(|p| {
            format!(
                "{} from {}",
                built.gear[p.gear].name, built.places[p.gear].character
            )
        })
        .collect();
    if !others.is_empty() {
        caption(ui, format!("Hand over by hand: {}", others.join(", ")));
    }
    ui.horizontal(|ui| {
        if !on_mules.is_empty()
            && ui
                .button(format!("Deliver {} from mules", on_mules.len()))
                .on_hover_text(
                    "Log in the mules holding them, and have each hand its share to the wearer",
                )
                .clicked()
        {
            a.deliver = on_mules.clone();
        }
        if ui.button("Copy as text").clicked() {
            a.copy = Some(suit_text(built, at, label));
        }
    });
}

impl SuitBuilder {
    fn draw(
        &mut self,
        egui: &egui::Context,
        chars: &[(String, String)],
        sets: &BTreeMap<u32, u32>,
    ) -> Actions {
        let mut a = Actions::default();
        let w = egui.viewport_rect().width();
        let h = egui.viewport_rect().height();
        let width = 1060.0_f32.min(w - 16.0);
        let height = 640.0_f32.min(h - 16.0);
        let tables = self.tables.as_ref();
        let st = &mut self.state;
        let built = self.built.as_ref();
        let job = self.job.as_ref();
        let problem = self.problem.clone();
        window(
            ID,
            egui::pos2((w - width) * 0.5, 40.0),
            egui::vec2(width, height),
            245,
            8,
        )
        .show(egui, |ui| {
            ui.set_min_size(egui::vec2(width - 16.0, height - 16.0));
            title_bar(ui, ID, "Suit Builder");
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(380.0);
                    egui::ScrollArea::vertical()
                        .id_salt("suit.brief")
                        .max_height(height - 90.0)
                        .show(ui, |ui| {
                            brief_panel(ui, st, tables, chars, sets);
                        });
                    ui.horizontal(|ui| {
                        if let Some(job) = job {
                            ui.spinner();
                            caption(
                                ui,
                                format!("searching, {:.0} s", job.started.elapsed().as_secs_f32()),
                            );
                            if ui.button("Cancel").clicked() {
                                a.cancel = true;
                            }
                        } else if ui.button("Build").clicked() {
                            a.build = true;
                        }
                    });
                    if let Some(p) = &problem {
                        ui.colored_label(egui::Color32::from_rgb(255, 160, 120), p);
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    let Some(built) = built else {
                        caption(ui, "Ask for spell families, ratings and sets, then Build.");
                        return;
                    };
                    let label = |req: &Requirement| match tables {
                        Some(t) => requirement_label(req, &t.families, &t.facts, Some(&t.table)),
                        None => format!("{req:?}"),
                    };
                    result_panel(ui, built, &mut st.tab, &label, &mut a);
                });
            });
        });
        a
    }
}

impl Plugin for SuitBuilder {
    fn name(&self) -> &str {
        ID
    }

    fn load(&mut self, settings: &Settings) {
        if let Some(v) = settings.get::<State>("suit_builder.state") {
            self.state = v;
        }
    }

    fn save(&self, settings: &mut Settings) {
        settings.set("suit_builder.state", &self.state);
    }

    fn ui(&mut self, cx: &mut Ctx, egui: &egui::Context) {
        if let Some(ask) = super::take_open(cx.board, ID) {
            self.show = ask.apply(self.show);
        }
        self.poll();
        if !self.show {
            return;
        }
        self.ensure_tables(cx);
        let here = cx
            .try_client()
            .map(|c| c.config.host.clone())
            .unwrap_or_default();
        let chars = characters_here(&here);
        let sets = sets_held(&here);
        let a = self.draw(egui, &chars, &sets);
        if super::closed(ID) {
            self.show = false;
        }
        if self.job.is_some() {
            egui.request_repaint_after(Duration::from_millis(200));
        }
        if a.cancel {
            if let Some(job) = &self.job {
                job.stop.store(true, Ordering::Relaxed);
            }
        }
        if a.build && self.job.is_none() {
            self.start(cx);
        }
        if !a.deliver.is_empty() {
            if let Some(built) = &self.built {
                super::holdings::ask_delivery(cx.board, &built.wearer.0, &a.deliver);
            }
        }
        if let Some(text) = a.copy {
            egui.copy_text(text);
        }
    }

    fn key(&mut self, _cx: &mut Ctx, key: egui::Key, pressed: bool) -> bool {
        if pressed && crate::keys::bound(ID, key) {
            self.show = !self.show;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ac_formats::spell_table::Spell;
    use ac_suit::SpellFact;

    fn table() -> SpellTable {
        let spell = |name: &str, category: u32, power: u32| Spell {
            name: name.into(),
            category,
            power,
            school: 4,
            ..Spell::default()
        };
        SpellTable {
            id: SpellTable::ID,
            spells: vec![
                (2583, spell("Minor Strength", 261, 5)),
                (2576, spell("Major Strength", 261, 15)),
                (1332, spell("Strength Self VI", 1, 250)),
                (6107, spell("Legendary Strength", 261, 35)),
            ],
            spell_sets: Vec::new(),
        }
    }

    #[test]
    fn cantrip_families_carry_every_tier_weakest_first() {
        let t = table();
        let facts = spell_facts(&t);
        let families = families_of(&t, &facts);
        assert_eq!(families.len(), 1, "{families:?}");
        assert_eq!(families[0].name, "Strength");
        let powers: Vec<u32> = families[0].tiers.iter().map(|t| t.0).collect();
        assert_eq!(powers, vec![5, 15, 35]);
        let goal = SpellGoal {
            category: 261,
            power: 15,
        };
        assert_eq!(spell_goal_label(&goal, &families), "Major Strength");
    }

    #[test]
    fn a_set_is_named_by_its_top_tier_spell() {
        let t = table();
        let mut facts = SpellFacts::default();
        facts.spells.insert(
            6107,
            SpellFact {
                category: 261,
                power: 35,
                on_wearer: true,
            },
        );
        facts
            .sets
            .insert(19, vec![(2, vec![2583]), (5, vec![6107])]);
        assert_eq!(
            set_label(&facts, Some(&t), 19),
            "set 19 (Legendary Strength)"
        );
        assert_eq!(set_label(&facts, None, 20), "set 20");
    }

    /// A window holding the spell facts of [`table`] and an answer built over two pieces.
    fn built_window(spell: &[SpellGoal]) -> SuitBuilder {
        let t = table();
        let facts = Arc::new(spell_facts(&t));
        let families = families_of(&t, &facts);
        let gear = vec![
            Gear {
                name: "Leggings".into(),
                holder: "acct/Bryn".into(),
                item_type: 2,
                valid_locations: 0x6400,
                coverage: 0xB00,
                armor_level: 600,
                spells: vec![6107],
                loot: true,
                appraised: true,
                ..Gear::default()
            },
            Gear {
                name: "Tunic".into(),
                holder: "mule/Pack".into(),
                item_type: 4,
                valid_locations: 0xE,
                coverage: 0x28,
                appraised: true,
                ..Gear::default()
            },
        ];
        let wearer = Wearer {
            holder: "acct/Bryn".into(),
            level: 200,
            ..Wearer::default()
        };
        let brief = Brief {
            spells: spell.to_vec(),
            ..Brief::default()
        };
        let answer = build_suits(&gear, &wearer, &facts, &brief, &AtomicBool::new(false));
        let places = vec![
            Place {
                account: "acct".into(),
                character: "Bryn".into(),
                at: "pack".into(),
                ..Place::default()
            },
            Place {
                account: "mule".into(),
                character: "Pack".into(),
                at: "pack".into(),
                mule: true,
                age: 2 * STALE_AFTER,
            },
        ];
        SuitBuilder {
            show: true,
            tables: Some(Tables {
                table: std::rc::Rc::new(t),
                facts,
                families,
            }),
            built: Some(Built {
                answer,
                gear,
                places,
                wearer: ("acct".into(), "Bryn".into()),
                took: Duration::from_millis(3),
            }),
            ..SuitBuilder::default()
        }
    }

    fn draw_twice(window: &mut SuitBuilder) -> Actions {
        let ctx = egui::Context::default();
        let mut last = Actions::default();
        for _ in 0..2 {
            let mut out = ctx.run_ui(Default::default(), |_| {
                last = window.draw(&ctx, &[("acct".into(), "Bryn".into())], &BTreeMap::new());
            });
            out.textures_delta.clear();
        }
        last
    }

    #[test]
    fn a_frame_of_a_suit_and_of_no_suit_draws_and_clicks_nothing() {
        let mut found = built_window(&[SpellGoal {
            category: 261,
            power: 35,
        }]);
        let suit = &found.built.as_ref().unwrap().answer.suits;
        assert_eq!(suit[0].pieces.len(), 1, "the leggings alone");
        assert_eq!(draw_twice(&mut found), Actions::default());
        let mut none = built_window(&[SpellGoal {
            category: 999,
            power: 1,
        }]);
        assert!(none.built.as_ref().unwrap().answer.suits.is_empty());
        assert_eq!(draw_twice(&mut none), Actions::default());
        let text = suit_text(found.built.as_ref().unwrap(), 0, &|r| format!("{r:?}"));
        assert!(text.starts_with("Suit for Bryn"), "{text}");
        assert!(text.contains("Leggings (Bryn, pack)"), "{text}");
    }

    #[test]
    fn the_brief_survives_a_restart() {
        let mut st = State::default();
        st.brief.spells.push(SpellGoal {
            category: 261,
            power: 35,
        });
        st.brief.sets.push(SetGoal { set: 19, count: 4 });
        st.spell_search = "str".into();
        let back: State = serde_json::from_value(serde_json::to_value(&st).unwrap()).unwrap();
        assert_eq!(back.brief, st.brief);
        assert!(back.spell_search.is_empty());
    }
}
