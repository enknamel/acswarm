//! Playing on its own (key bindable from the menu): the rules the character follows when nobody
//! is at the keyboard, and a line saying what it is doing right now.
//!
//! The rules themselves live in `ac_client::autoplay`; this panel only
//! edits the [`Config`] on the session and reads back `doing` and
//! `status`. Four sections, in the order the engine considers them:
//!
//! * **Stay alive**: the health fractions at which it heals and at which
//!   it breaks off, whether it may spend a healing kit, and the spell it
//!   heals with.
//! * **Buffs**: the spells to keep up, how close to running out they may
//!   get, and whether to bother mid-fight.
//! * **Fight**: how far it looks for something to attack, and the names
//!   it will and will not take on.
//! * **Loot**: ordered rules, each a search in the inventory's own
//!   language (`value>250`, `slot:ring epics>=2`, `"epic life magic"`,
//!   `a or b`, `-c`, parentheses) and what to do with a match (keep,
//!   salvage, sell, skip; the first match decides), plus names always
//!   or never taken, and whether tagged salvage is salvaged here or
//!   carried to the team's best salvager. Each rule shows how many of
//!   the items carried right now it matches, so it can be checked before
//!   it is trusted, and what is wrong with a line that does not parse.
//!
//! The config is saved under `autoplay.config` and handed to every
//! session as it appears, so the rules survive a restart.

use std::collections::{BTreeMap, BTreeSet};

use super::quest_book::{self, BookState, BookView, Me};
use super::{caption, title, title_bar, window, Source};
use crate::{egui, Client, Ctx, Plugin, Settings};
use ac_client::autoplay::{Buffs, Config, Fight, GroupPart, Loot, Role, SquadIdle, Style, Survive};
use ac_client::logistics::Plan;

/// What the panel draws: the rules, what the character is doing, and how
/// many carried items each loot search matches.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AutoplayView {
    pub config: Config,
    /// `autoplay.doing.label()`: "waiting", "fighting", "looting"...
    pub doing: String,
    /// `autoplay.status`: "fighting Drudge Skulker".
    pub status: String,
    /// Who salvages for the team ("" when nobody carries an Ust).
    pub salvager: String,
    /// Where the character stands, so a ground search can put the
    /// nearest first.
    pub at: glam::Vec2,
    /// The loot profiles on the shelf, for the picker.
    pub profiles: Vec<String>,
    /// The character's name, to pick its growth profile by; empty with none in the world.
    pub character: String,
    /// The hunting areas drawn on the map, to hunt in one.
    pub hunt_areas: Vec<ac_client::hunt::HuntArea>,
    /// `autoplay.loot_tally.line()`: "this session: 14 corpse(s) opened,
    /// 22 thing(s) taken".
    pub looting: String,
    /// Each quest's state for the character (`Client.quest_board`).
    pub quests: Vec<ac_client::quest_log::QuestLine>,
    /// Quests its level rules out, switched on or not (`Client.quests_unsuited`).
    pub quests_unsuited: BTreeSet<String>,
    /// Each pursued quest's step (`Client.pursuit`).
    pub pursuit: Vec<ac_client::autoplay::PursuitLine>,
    /// Its seat in a group (`Client::group_seat`): what it derives is shown here, not edited.
    pub group: Option<ac_client::autoplay::Seat>,
}

/// The line under the checkbox: what it is doing and the engine's own
/// words for it. The status usually already begins with the label
/// ("fighting" / "fighting Drudge Skulker"), and then it is not said
/// twice; with no status yet, the label stands alone.
pub(crate) fn status_line(doing: &str, status: &str) -> String {
    let status = status.trim();
    if status.is_empty() {
        doing.to_string()
    } else if status.to_lowercase().starts_with(&doing.to_lowercase()) {
        status.to_string()
    } else {
        format!("{doing}: {status}")
    }
}

/// Add `text` to `list` unless it is blank or already there (names and
/// searches are matched case-insensitively). True when it was added.
pub(crate) fn add_entry(list: &mut Vec<String>, text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || list.iter().any(|e| e.trim().eq_ignore_ascii_case(text)) {
        return false;
    }
    list.push(text.to_string());
    true
}

/// Drop entry `i`. True when there was one.
pub(crate) fn remove_entry(list: &mut Vec<String>, i: usize) -> bool {
    if i >= list.len() {
        return false;
    }
    list.remove(i);
    true
}

/// The half-typed line under each editable list, kept by list name so
/// the text survives between frames.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Drafts(BTreeMap<String, String>);

impl Drafts {
    fn get(&mut self, key: &str) -> &mut String {
        self.0.entry(key.to_string()).or_default()
    }
}

/// One editable list of strings: a row per entry with an `x` to drop it,
/// and a line at the bottom to add one. `counts` (the loot searches) puts
/// the number of matching carried items beside each row.
pub(super) fn string_list(
    ui: &mut egui::Ui,
    key: &str,
    list: &mut Vec<String>,
    drafts: &mut Drafts,
    hint: &str,
    counts: Option<&[usize]>,
) {
    let mut drop = None;
    for (i, entry) in list.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new("x").small()).clicked() {
                drop = Some(i);
            }
            let width = if counts.is_some() { 174.0 } else { 226.0 };
            ui.add(
                egui::TextEdit::singleline(entry)
                    .id_salt(format!("{key}.{i}"))
                    .desired_width(width),
            );
            if let Some(n) = counts.and_then(|c| c.get(i)) {
                let text = format!("{n} carried");
                let colour = if *n > 0 {
                    egui::Color32::from_rgb(140, 200, 140)
                } else {
                    egui::Color32::from_gray(150)
                };
                ui.label(egui::RichText::new(text).small().color(colour))
                    .on_hover_text("Items carried right now that this search matches");
            }
        });
    }
    if let Some(i) = drop {
        remove_entry(list, i);
    }
    ui.horizontal(|ui| {
        let draft = drafts.get(key);
        let entered = ui
            .add(
                egui::TextEdit::singleline(draft)
                    .id_salt(format!("{key}.new"))
                    .hint_text(hint)
                    .desired_width(200.0),
            )
            .lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.add(egui::Button::new("add").small()).clicked() || entered {
            let text = draft.clone();
            if add_entry(list, &text) {
                drafts.get(key).clear();
            }
        }
    });
}

/// A fraction of health as a percentage slider.
fn percent(ui: &mut egui::Ui, label: &str, value: &mut f32, hint: &str) {
    let mut pct = (*value * 100.0).round();
    let resp = ui.add(
        egui::Slider::new(&mut pct, 0.0..=100.0)
            .suffix("%")
            .fixed_decimals(0)
            .text(label),
    );
    if resp.changed() {
        *value = pct / 100.0;
    }
    resp.on_hover_text(hint);
}

/// Draw the panel at `x` (it shares the left column with the skills,
/// spellbook and components panels and steps aside for the open ones).
/// Returns the rules when they were edited this frame, so the caller can
/// put them back on the session.
pub(crate) fn draw(
    egui: &egui::Context,
    v: &AutoplayView,
    x: f32,
    drafts: &mut Drafts,
    open_book: &mut bool,
) -> Option<Config> {
    let mut cfg = v.config.clone();
    window(
        "autoplay",
        egui::pos2(x, 132.0),
        egui::vec2(320.0, 404.0),
        // Nearly opaque: it is read while everything else is open.
        245,
        8,
    )
    .show(egui, |ui| {
        ui.set_min_width(300.0);
        title_bar(ui, "autoplay", "Play on its own");
        ui.checkbox(&mut cfg.enabled, egui::RichText::new("Enabled").strong())
            .on_hover_text(
                "Let the character heal, fight, loot and buff by itself. Off, its \
                 player plays it and only the team's own rules run: it answers \
                 invitations, keeps up with its leader and hits what the leader hits",
            );
        let line = status_line(&v.doing, &v.status);
        let colour = if cfg.enabled {
            egui::Color32::from_rgb(150, 210, 150)
        } else {
            egui::Color32::from_gray(150)
        };
        ui.label(egui::RichText::new(line).color(colour).italics())
            .on_hover_text("What the rules are doing this moment");
        ui.separator();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                title(ui, "Stay alive");
                // The character's three bars together, in the order it
                // reads them off its own vitals; what acts on them
                // below. Split up, the reader had to hunt for the level
                // that goes with the switch they were looking at.
                percent(
                    ui,
                    "health below",
                    &mut cfg.survive.heal_below,
                    "Heal when health falls below this much of its maximum",
                );
                percent(
                    ui,
                    "stamina below",
                    &mut cfg.survive.stamina_below,
                    "Revitalize when stamina is under this, and do not drain it \
                     past this for a Stamina to Health unless death is the \
                     other choice",
                );
                percent(
                    ui,
                    "mana below",
                    &mut cfg.survive.mana_below,
                    "Pour stamina into mana when mana is under this, and do not \
                     drain it past this for a Mana to Health unless death is \
                     the other choice",
                );
                ui.checkbox(&mut cfg.survive.use_kits, "use healing kits")
                    .on_hover_text("Spend a carried healing kit before casting");
                ui.add_space(6.0);

                title(ui, "Buffs");
                ui.checkbox(&mut cfg.buffs.auto, "buff for my training")
                    .on_hover_text(
                        "Every Life and Creature self-buff known for the skills \
                         trained, the Item auras for the way it fights, and the \
                         armour spells on each piece worn: the highest level of each",
                    );
                ui.add(
                    egui::Slider::new(&mut cfg.buffs.least_chance, 0.1..=0.95)
                        .fixed_decimals(2)
                        .text("least chance to land"),
                )
                .on_hover_text(
                    "A level that fizzles more often than this is passed over \
                     for the one below it; 0.50 is where the school's skill \
                     equals the spell's power",
                );
                caption(ui, "and these by hand");
                caption(ui, "spells to keep up");
                string_list(
                    ui,
                    "autoplay.buffs",
                    &mut cfg.buffs.spells,
                    drafts,
                    "spell name, e.g. Strength Self",
                    None,
                );
                ui.add(
                    egui::Slider::new(&mut cfg.buffs.top_up_within, 60.0..=900.0)
                        .suffix("s")
                        .fixed_decimals(0)
                        .text("top up within"),
                )
                .on_hover_text(
                    "In a quiet moment, put back anything with this long or less \
                     left. Wide, so a few are refreshed at every lull and the set \
                     never all runs out at once",
                );
                ui.add(
                    egui::Slider::new(&mut cfg.buffs.never_below, 10.0..=300.0)
                        .suffix("s")
                        .fixed_decimals(0)
                        .text("never below"),
                )
                .on_hover_text(
                    "Anything with this long or less left is put back at once, \
                     fight or no fight, swapping to a wand if need be",
                );
                ui.checkbox(
                    &mut cfg.buffs.out_of_combat_only,
                    "only top up out of combat",
                );
                ui.add(
                    egui::Slider::new(&mut cfg.buffs.keep_mana, 0.0..=0.8)
                        .fixed_decimals(2)
                        .text("mana kept back"),
                )
                .on_hover_text(
                    "Buffs never spend below this fraction of mana; it is kept for \\
                     healing and fighting",
                );
                ui.add_space(6.0);

                title(ui, "Fight");
                ui.checkbox(&mut cfg.fight.enabled, "pick fights")
                    .on_hover_text("Attack the nearest creature the rules allow");
                ui.horizontal(|ui| {
                    ui.label("with");
                    egui::ComboBox::from_id_salt("autoplay.style")
                        .selected_text(cfg.fight.style.label())
                        .show_ui(ui, |ui| {
                            for style in Style::ALL {
                                ui.selectable_value(&mut cfg.fight.style, style, style.label());
                            }
                        });
                })
                .response
                .on_hover_text(
                    "How a character fights follows what it holds: a wand \
                     casts, a bow shoots, a sword swings. This picks which \
                     of them to wield.",
                );
                ui.add(
                    egui::Slider::new(&mut cfg.fight.radius, 1.0..=60.0)
                        .suffix(" m")
                        .fixed_decimals(0)
                        .text("radius"),
                )
                .on_hover_text("How far to look for something to attack");
                ui.horizontal(|ui| {
                    ui.label("hunt in");
                    let current = cfg
                        .fight
                        .area
                        .as_ref()
                        .map_or_else(|| "anywhere".to_string(), |a| a.name.clone());
                    egui::ComboBox::from_id_salt("autoplay.area")
                        .selected_text(current)
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(cfg.fight.area.is_none(), "anywhere")
                                .clicked()
                            {
                                cfg.fight.area = None;
                            }
                            for a in &v.hunt_areas {
                                let on = cfg.fight.area.as_ref().is_some_and(|c| c.name == a.name);
                                if ui
                                    .selectable_label(on, &a.name)
                                    .on_hover_text(a.describe())
                                    .clicked()
                                {
                                    cfg.fight.area = Some(a.clone());
                                }
                            }
                        });
                })
                .response
                .on_hover_text(
                    "Hunt only inside a hunting area drawn on the map: fight what \
                     stands in it (and whatever hits the character), let what \
                     leaves it go, and go back to it",
                );
                ui.checkbox(&mut cfg.fight.skip_critters, "walk past critters")
                    .on_hover_text(
                        "Leave alone a creature that will not attack unless it is \
                         attacked, dies to a single swing, and is far below the \
                         character -- a Rabbit, a Chicken, a Bunny. Anything \
                         hitting the character, \
                         anything a summoned creature has taken on, and anything \
                         named in \"only these\" is still fought.",
                    );
                ui.checkbox(&mut cfg.fight.walk_past_on_the_way, "walk past on the way")
                    .on_hover_text(
                        "While the character is on its way somewhere -- out to a \
                         hunting ground, back from town, to a counter -- leave \
                         what stands about on the road alone and get there. \
                         Anything attacking the character, with a swing or a \
                         spell, is still fought, and so is anything the party on \
                         the road with it is fighting. A follower walks past what \
                         its leader walks past.",
                    );
                ui.checkbox(&mut cfg.fight.craft_ammo, "make ammunition when out")
                    .on_hover_text(
                        "From a bundle of heads and a bundle of shafts carried, \
                         when Fletching is up to the recipe",
                    );
                ui.checkbox(&mut cfg.fight.pick_weapon, "wield the best weapon")
                    .on_hover_text(
                        "Swap to the carried weapon whose element the target \
                         takes most damage from, rending and criticals counted",
                    );
                ui.checkbox(&mut cfg.fight.summon, "summon a creature to fight")
                    .on_hover_text(
                        "Use a summoning essence carried when a fight starts, \
                         and again whenever the last creature is gone and the \
                         essence is ready: the element the target is weakest \
                         to, at the highest level the buffed Summoning skill \
                         allows",
                    );
                ui.checkbox(&mut cfg.mana.on, "keep worn things charged")
                    .on_hover_text(
                        "Use a charged mana stone on the character when any one worn \
                         thing runs low, and between fights fill empty stones from what \
                         the loot rules drain (mana junk) until the backup is charged",
                    );
                if cfg.mana.on {
                    ui.add(
                        egui::Slider::new(&mut cfg.mana.backup, 0..=20).text("charged stones kept"),
                    );
                    ui.add(
                        egui::Slider::new(&mut cfg.mana.recharge_below, 0.1..=0.95)
                            .fixed_decimals(2)
                            .text("recharge below"),
                    )
                    .on_hover_text("A share of its mana: any one worn thing under it is recharged");
                }
                if matches!(cfg.fight.style, Style::Auto | Style::Magic) {
                    caption(ui, "attack spells, best first");
                    string_list(
                        ui,
                        "autoplay.spells",
                        &mut cfg.fight.spells,
                        drafts,
                        "e.g. Flame Bolt V",
                        None,
                    );
                }
                caption(ui, "only these (blank: anything)");
                string_list(
                    ui,
                    "autoplay.only",
                    &mut cfg.fight.only,
                    drafts,
                    "name contains, e.g. Drudge",
                    None,
                );
                caption(ui, "never these");
                string_list(
                    ui,
                    "autoplay.avoid",
                    &mut cfg.fight.avoid,
                    drafts,
                    "name contains, e.g. Olthoi",
                    None,
                );
                ui.add_space(6.0);

                title(ui, "Loot");
                ui.horizontal(|ui| {
                    ui.label("profile");
                    let chosen = if cfg.loot.profile.trim().is_empty() {
                        "none".to_string()
                    } else {
                        cfg.loot.profile.clone()
                    };
                    egui::ComboBox::from_id_salt("autoplay.loot_profile")
                        .selected_text(chosen)
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut cfg.loot.profile, String::new(), "none")
                                .on_hover_text("Leave corpses alone");
                            for name in &v.profiles {
                                ui.selectable_value(&mut cfg.loot.profile, name.clone(), name);
                            }
                        });
                });
                let on_shelf = v.profiles.contains(&cfg.loot.profile);
                caption(
                    ui,
                    if cfg.loot.profile.trim().is_empty() {
                        "no profile: corpses are left alone".to_string()
                    } else if !on_shelf {
                        format!(
                            "no profile called {} on the shelf: corpses are left alone",
                            cfg.loot.profile
                        )
                    } else {
                        "what it takes, and how, is edited in the Loot profiles window".to_string()
                    },
                );
                ui.checkbox(&mut cfg.loot.on_the_road, "loot on the way somewhere")
                    .on_hover_text(
                        "Off: on a town run, or walking to the hunting ground or a mule, bodies \
                         are left; one already open and a pursued quest creature's still are",
                    );
                // A count, so a character with nothing worth taking can be
                // told from one that is not looting: Blargerton's log said
                // "emptied" either way.
                if !v.looting.is_empty() {
                    caption(ui, v.looting.clone());
                }
                caption(
                    ui,
                    if v.salvager.is_empty() {
                        "salvager: nobody carries an Ust".to_string()
                    } else {
                        format!("salvager: {}", v.salvager)
                    },
                );
                ui.add_space(6.0);

                *open_book |= quest_book::summary(
                    ui,
                    &mut cfg.quests,
                    &v.quests,
                    &v.pursuit,
                    ac_client::holdings::unix_now(),
                );
                ui.add_space(6.0);

                title(ui, "Team");
                // Seated in a group, what the seat derives is the fleet window's to set.
                let own = v.group.is_none();
                let by_group = (v.group.as_ref())
                    .map(|s| format!("set by group {}", s.group))
                    .unwrap_or_default();
                let leech = (v.group.as_ref()).is_some_and(|s| s.part == GroupPart::Leech);
                let hunter = (v.group.as_ref()).is_some_and(|s| s.part == GroupPart::Hunter);
                if let Some(seat) = &v.group {
                    caption(ui, format!("{by_group}, as its {}", seat.part.label()));
                }
                ui.add_enabled(
                    own,
                    egui::Checkbox::new(&mut cfg.team.enabled, "hunt with the others"),
                )
                .on_disabled_hover_text(by_group.as_str())
                .on_hover_text(
                    "Every character being played that has this on hears the \
                         others: the same target, the debuffs landed first, spare \
                         supplies handed over, one fellowship. With autoplay off it \
                         is narrower and it still holds: invitations answered, the \
                         leader followed, the leader's target hit",
                );
                ui.horizontal(|ui| {
                    if !own {
                        ui.disable();
                    }
                    ui.label("role");
                    egui::ComboBox::from_id_salt("autoplay.role")
                        .selected_text(cfg.team.role.label())
                        .show_ui(ui, |ui| {
                            for role in [Role::Fighter, Role::Debuffer, Role::Healer, Role::Escort]
                            {
                                ui.selectable_value(&mut cfg.team.role, role, role.label());
                            }
                        });
                });
                if cfg.team.role == Role::Escort {
                    ui.horizontal(|ui| {
                        if !own {
                            ui.disable();
                        }
                        ui.label("squad, while he hunts");
                        egui::ComboBox::from_id_salt("autoplay.while_hunting")
                            .selected_text(cfg.team.while_hunting.label())
                            .show_ui(ui, |ui| {
                                for idle in [SquadIdle::HideAndLeech, SquadIdle::WaitInTown] {
                                    let said = idle.label();
                                    ui.selectable_value(&mut cfg.team.while_hunting, idle, said);
                                }
                            });
                    })
                    .response
                    .on_hover_text(
                        "Between jobs, with a dungeon for his hunting area or ground: the \
                         squad flies out past its bounds, out of every creature's reach, \
                         and shares his XP in one fellowship. On open ground, or told to \
                         wait, it stands at the town lifestone",
                    );
                }
                ui.checkbox(&mut cfg.team.focus_fire, "fight what the leader fights")
                    .on_hover_text(
                        "The leader is the one that leads, else whoever's name sorts \
                         first. With autoplay off it is an assist, and only on a \
                         leader that asked to lead: the character hits what that \
                         leader is already on and picks nothing of its own",
                    );
                ui.add_enabled(
                    own,
                    egui::Checkbox::new(
                        &mut cfg.team.lead,
                        "lead: the others come to me and follow me about",
                    ),
                )
                .on_disabled_hover_text(by_group.as_str())
                .on_hover_text(
                    "For the character played by hand. The others keep close, fly \
                     when it flies, and take a journey after it when it goes through \
                     a portal, whether their own autoplay is on or off",
                );
                ui.horizontal(|ui| {
                    let follow = egui::Checkbox::new(
                        &mut cfg.team.follow,
                        "follow the leader, keeping within",
                    );
                    ui.add_enabled(own, follow)
                        .on_disabled_hover_text(by_group.as_str())
                        .on_hover_text(
                            "Holds with autoplay off too: the character keeps up with its \
                             leader while its player plays it",
                        );
                    ui.add(
                        egui::DragValue::new(&mut cfg.team.follow_distance)
                            .speed(0.5)
                            .range(1.5..=30.0)
                            .suffix(" m"),
                    );
                    ui.label("and fighting within");
                    ui.add(
                        egui::DragValue::new(&mut cfg.team.fight_radius)
                            .speed(1.0)
                            .range(5.0..=120.0)
                            .suffix(" m of the leader"),
                    );
                });
                ui.horizontal(|ui| {
                    let fellowship =
                        egui::Checkbox::new(&mut cfg.team.fellowship, "form a fellowship");
                    ui.add_enabled(!leech, fellowship)
                        .on_disabled_hover_text(by_group.as_str());
                    ui.add(
                        egui::TextEdit::singleline(&mut cfg.team.fellowship_name)
                            .id_salt("autoplay.fellowship_name")
                            .hint_text("name")
                            .desired_width(120.0),
                    );
                });
                ui.checkbox(&mut cfg.team.share_supplies, "hand over spare supplies")
                    .on_hover_text("Give a teammate beside us what they say they are short of");
                caption(ui, "debuffs a debuffer lands, in order");
                string_list(
                    ui,
                    "autoplay.debuffs",
                    &mut cfg.team.debuffs,
                    drafts,
                    "e.g. Imperil Other, Fire Vulnerability Other",
                    None,
                );
                caption(
                    ui,
                    "what to keep stocked is the loot profile's buy list, in the \
                     Loot profiles window",
                );

                ui.add_space(6.0);
                title(ui, "Growth");
                ui.checkbox(&mut cfg.growth.auto_xp, "spend experience by itself")
                    .on_hover_text(
                        "Off, unassigned experience is left alone and the character \
                         is yours to raise by hand. What is already spent stays spent.",
                    );
                if !v.character.is_empty() {
                    let all = ac_client::autoplay::growth::XpProfiles::shared();
                    ui.horizontal(|ui| {
                        ui.label("growth profile");
                        super::growth_profiles::picker(ui, "autoplay.growth", &v.character, &all);
                    });
                    if all.profile_for(&v.character).is_none() {
                        caption(ui, "no growth profile: no experience is spent");
                    }
                }
                ui.checkbox(
                    &mut cfg.growth.hunt_grounds,
                    "go to a hunting ground that suits",
                )
                .on_hover_text("Move on when nothing worth fighting is about");

                // Where the party hunts, and how it hunts there.
                let here = ac_world::hunting::at(cfg.growth.hunt_at);
                ui.horizontal(|ui| {
                    ui.label("hunt at");
                    let chosen = match here {
                        Some(g) => format!("{} ({:04X})", g.name, g.landblock >> 16),
                        None => "anywhere that suits".to_string(),
                    };
                    egui::ComboBox::from_id_salt("autoplay.hunt_at")
                        .selected_text(chosen)
                        .width(230.0)
                        // Open through a click on its search box: shut by a pick, or a click outside.
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(cfg.growth.hunt_at == 0, "anywhere that suits")
                                .clicked()
                            {
                                cfg.growth.hunt_at = 0;
                                ui.close();
                            }
                            caption(ui, "search by creature or landblock");
                            ui.add(
                                egui::TextEdit::singleline(drafts.get("autoplay.hunt_search"))
                                    .hint_text("drudge, or A9B4")
                                    .desired_width(210.0),
                            );
                            let needle = drafts.get("autoplay.hunt_search").clone();
                            for g in ac_world::hunting::search(&needle, v.at)
                                .into_iter()
                                .take(20)
                            {
                                let label = format!(
                                    "{} ({:04X}) lvl {}-{}, {} spawns",
                                    g.name,
                                    g.landblock >> 16,
                                    g.min_level,
                                    g.max_level,
                                    g.count
                                );
                                if ui
                                    .selectable_label(cfg.growth.hunt_at == g.landblock, label)
                                    .clicked()
                                {
                                    cfg.growth.hunt_at = g.landblock;
                                    ui.close();
                                }
                            }
                        });
                })
                .response
                .on_hover_text(
                    "Pin the party to one place. The leader's choice is the \
                     party's, so everyone goes there. Left on 'anywhere that \
                     suits', a ground is picked by level and distance.",
                );
                ui.horizontal(|ui| {
                    ui.label("and hunt it by");
                    egui::ComboBox::from_id_salt("autoplay.tactic")
                        .selected_text(cfg.growth.tactic.label())
                        .width(190.0)
                        .show_ui(ui, |ui| {
                            for t in ac_world::hunting::Tactic::ALL {
                                ui.selectable_value(&mut cfg.growth.tactic, t, t.label());
                            }
                        });
                });
                if let Some(g) = here {
                    caption(
                        ui,
                        format!(
                            "{} spawn points; on its own this ground would be {}",
                            g.count,
                            g.suggested_tactic().label()
                        ),
                    );
                }
                ui.checkbox(&mut cfg.growth.town_runs, "run to town for supplies")
                    .on_hover_text("Sell the loot, buy what is short, when the pack fills up");
                ui.checkbox(&mut cfg.growth.mule_runs, "load kept things onto mules")
                    .on_hover_text(
                        "When the pack runs low, log in a mule on an account of its own (made \
                         when none has room) and give it what is kept and not used",
                    );
                ui.horizontal(|ui| {
                    ui.label("keep free for money");
                    ui.add(
                        egui::DragValue::new(&mut cfg.team.restock.money_slots)
                            .speed(1.0)
                            .range(0..=60)
                            .suffix(" slots"),
                    );
                })
                .response
                .on_hover_text(
                    "Looting leaves this many pack slots empty, and the pack counts as full \
                     at it. A counter pays in coin, 25,000 a slot: cashing an MMD takes 10 \
                     slots and buying one 12.",
                );
                caption(
                    ui,
                    "what to buy and how many is the loot profile's buy list, and \
                     nothing else: tapers, kits, scarabs, and a line called \
                     Ammunition for the launcher's rounds",
                );

                ui.add_space(6.0);
                title(ui, "Restocking");
                ui.add_enabled(
                    own || hunter,
                    egui::Checkbox::new(
                        &mut cfg.team.restock.together,
                        "restock as a party, not one at a time",
                    ),
                )
                .on_disabled_hover_text(by_group.as_str())
                .on_hover_text(
                    "The whole party stops hunting and goes together. Off, each \
                     character runs to town on its own when it is short, which \
                     leaves the rest a man down mid-fight. Needs the team rules on, \
                     and somebody else on the team: a character on its own goes \
                     when it is short, full or laden either way.",
                );
                ui.horizontal(|ui| {
                    ui.label("how");
                    egui::ComboBox::from_id_salt("autoplay.restock.plan")
                        .selected_text(cfg.team.restock.plan.label())
                        .show_ui(ui, |ui| {
                            for plan in Plan::ALL {
                                ui.selectable_value(&mut cfg.team.restock.plan, plan, plan.label());
                            }
                        });
                })
                .response
                .on_hover_text(
                    "One character can carry the party's sale loot and everyone's \
                     shopping list to town and hand the goods back out when it \
                     returns. Faster, and the party keeps its place at the hunting \
                     ground. The roomiest pack makes the run; a party with no room \
                     to spare walks to town together instead.",
                );
                ui.horizontal(|ui| {
                    ui.label("go shopping at");
                    let mut go = cfg.team.restock.go_at * 100.0;
                    if ui
                        .add(
                            egui::DragValue::new(&mut go)
                                .speed(1.0)
                                .range(5.0..=90.0)
                                .suffix("% of a full load"),
                        )
                        .changed()
                    {
                        cfg.team.restock.go_at = go / 100.0;
                    }
                })
                .response
                .on_hover_text(
                    "Well before empty. A party that runs until someone fires their \
                     last arrow starts the walk to town from a losing fight.",
                );
                ui.horizontal(|ui| {
                    ui.label("done shopping at");
                    let mut full = cfg.team.restock.full_at * 100.0;
                    if ui
                        .add(
                            egui::DragValue::new(&mut full)
                                .speed(1.0)
                                .range(10.0..=100.0)
                                .suffix("% of a full load"),
                        )
                        .changed()
                    {
                        cfg.team.restock.full_at = full / 100.0;
                    }
                })
                .response
                .on_hover_text(
                    "Higher than the shopping mark, so a party that has just \
                     restocked cannot turn straight round.",
                );
                ui.checkbox(
                    &mut cfg.team.restock.share_money,
                    "share the takings so everyone can pay",
                )
                .on_hover_text(
                    "The character that looted the good armour comes out of town \
                     rich while the mage that burnt four hundred tapers comes out \
                     broke. Surpluses cover shortfalls, and nobody is asked to give \
                     away what it needs itself.",
                );
            });
    });
    (cfg != v.config).then_some(cfg)
}

/// The quest rule put first in the character's loot profile, for one saved before there was one.
fn add_quest_rule(c: &Client) {
    let Some(profile) = c.profiles.get(&c.autoplay.config.loot.profile) else {
        return;
    };
    let mut profile = (*profile).clone();
    if !profile.add_quest_rule() {
        return;
    }
    if let Err(e) = c.profiles.put(profile) {
        tracing::warn!("adding the quest rule: {e}");
    }
}

/// The settings and what the character is doing. What it takes and what
/// it does with it is the loot profile's business now, and has its own
/// window.
pub(crate) fn view(c: &Client) -> AutoplayView {
    AutoplayView {
        config: c.autoplay.config.clone(),
        doing: c.autoplay.doing.label().to_string(),
        status: c.shown_status(),
        salvager: c.best_salvager().map(|(n, _)| n).unwrap_or_default(),
        profiles: c.profiles.names(),
        character: c.growth_name(),
        hunt_areas: Vec::new(),
        looting: c.autoplay.loot_tally.line(),
        quests: c.quest_board.clone(),
        quests_unsuited: c.quests_unsuited.clone(),
        pursuit: c.pursuit.clone(),
        group: c.group_seat().cloned(),
        at: c
            .player
            .as_ref()
            .map(|p| {
                let w = p.world_position();
                glam::Vec2::new(w.x, w.y)
            })
            .unwrap_or_default(),
    }
}

pub(crate) struct Autoplay {
    source: Source<AutoplayView>,
    /// Open (its key toggles it). Starts closed.
    pub show: bool,
    /// The rules as last edited or read from the settings file; handed
    /// to each session as it appears and written back on exit.
    saved: Config,
    /// Sessions already given the saved rules, by index.
    applied: BTreeSet<usize>,
    drafts: Drafts,
    /// The Quests window is open (its key or the menu toggles it). Starts closed.
    pub show_quests: bool,
    /// The Quests window's filter, order, selection and browse board.
    book: BookState,
    /// The Quests window's sample quests, for `--demo-ui`.
    demo_book: Option<quest_book::Demo>,
    /// The section's "Open the Quests window" was pressed.
    open_book: bool,
}

impl Default for Autoplay {
    fn default() -> Self {
        Autoplay {
            source: Source::Live,
            show: false,
            saved: Config::default(),
            applied: BTreeSet::new(),
            drafts: Drafts::default(),
            show_quests: false,
            book: BookState::default(),
            demo_book: None,
            open_book: false,
        }
    }
}

impl Autoplay {
    /// A character in the middle of a fight, with rules filled in.
    pub(crate) fn demo() -> Self {
        let config = Config {
            team: Default::default(),
            enabled: true,
            survive: Survive {
                heal_below: 0.65,
                ..Default::default()
            },
            buffs: Buffs {
                spells: vec!["Strength Self".into(), "Armor Self".into()],
                ..Default::default()
            },
            fight: Fight {
                only: vec!["Drudge".into()],
                avoid: vec!["Olthoi".into()],
                radius: 30.0,
                ..Default::default()
            },
            loot: Loot {
                profile: "Starter".into(),
                on_the_road: true,
            },
            growth: Default::default(),
            mule: false,
            academy: Default::default(),
            mana: Default::default(),
            quests: ac_client::autoplay::Quests {
                on: true,
                off: vec!["killtaskbloodshreth".into()],
                pursue: vec![
                    ac_client::autoplay::Pursuit {
                        id: "augmentationprovinggroundaccess".into(),
                        again: false,
                        since: 0,
                        ..Default::default()
                    },
                    ac_client::autoplay::Pursuit {
                        id: "engorgedeaterjaw".into(),
                        again: true,
                        since: 0,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        };
        let book = quest_book::demo(ac_client::holdings::unix_now());
        // What the three searches would take out of the demo pack.
        Autoplay {
            source: Source::Demo(AutoplayView {
                config: config.clone(),
                doing: "fighting".into(),
                status: "fighting Drudge Skulker".into(),
                salvager: "Brannoc".into(),
                profiles: vec!["Starter".into(), "Mule".into()],
                character: String::new(),
                hunt_areas: vec![ac_client::hunt::HuntArea {
                    name: "Holtburg Dungeon".into(),
                    shape: ac_client::hunt::Shape::Dungeon {
                        landblock: 0x01F6_0000,
                        rooms: Vec::new(),
                    },
                }],
                looting: "this session: 14 corpse(s) opened, 22 thing(s) taken".into(),
                quests: demo_quests(),
                quests_unsuited: ["give:35407".to_string()].into(),
                pursuit: book.pursuit.clone(),
                at: glam::Vec2::ZERO,
                group: None,
            }),
            show: true,
            saved: config,
            applied: BTreeSet::new(),
            drafts: Drafts::default(),
            show_quests: false,
            book: BookState::showing("augmentationprovinggroundaccess"),
            demo_book: Some(book),
            open_book: false,
        }
    }

    /// Draw the rules window; the rules when edited this frame.
    fn draw_rules(&mut self, cx: &mut Ctx, egui: &egui::Context) -> Option<Config> {
        let v = match &self.source {
            Source::Demo(d) => Some(d.clone()),
            Source::Live => cx.try_client().map(|c| view(c)),
        };
        let mut v = v?;
        // The hunting areas drawn on the map, as the map last wrote them.
        v.hunt_areas = cx
            .settings
            .get::<Vec<ac_client::hunt::HuntArea>>("hunt.areas")
            .unwrap_or_default();
        // An area hunted in and since redrawn is hunted as it is now.
        let fresh = self.saved.fight.area.as_ref().and_then(|chosen| {
            v.hunt_areas
                .iter()
                .find(|a| a.name == chosen.name && *a != chosen)
                .cloned()
        });
        if let (Some(fresh), Source::Live) = (fresh, &self.source) {
            self.saved.fight.area = Some(fresh.clone());
            v.config.fight.area = Some(fresh.clone());
            if let Some(c) = cx.try_client() {
                c.autoplay.config.fight.area = Some(fresh);
            }
        }
        // Sits beside the other left-column panels when they are open.
        let open = |key: &str| cx.board.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
        let mut x = 8.0;
        if open(super::skills::OPEN_KEY) {
            x += 372.0;
        }
        if open(super::spellbook::OPEN_KEY) {
            x += 384.0;
        }
        if open(super::components::OPEN_KEY) {
            x += 268.0;
        }
        let edited = draw(egui, &v, x, &mut self.drafts, &mut self.open_book);
        if super::closed("autoplay") {
            self.show = false;
        }
        edited
    }

    /// Draw the Quests window over `quests`; the switches when edited this frame.
    fn draw_book(
        &mut self,
        cx: &mut Ctx,
        egui: &egui::Context,
        quests: &ac_client::autoplay::Quests,
    ) -> Option<ac_client::autoplay::Quests> {
        let now = ac_client::holdings::unix_now();
        let at = cx.now;
        let chain = ac_world::quest_chain::chain_of;
        let place = ac_world::quest_chain::place_name;
        match &self.source {
            Source::Demo(d) => {
                let demo = self.demo_book.as_ref()?;
                if self.book.browse.is_empty() {
                    self.book.browse.set(demo.browse.clone(), at);
                }
                let log = ac_client::quest_log::QuestLog::default();
                let v = BookView {
                    cards: &demo.cards,
                    cfg: quests,
                    acting: &d.quests,
                    pursuit: &demo.pursuit,
                    me: Me {
                        level: 85,
                        margin: d.config.growth.level_margin,
                    },
                    held: &[],
                    log: &log,
                    now,
                    chain: &chain,
                    place: &place,
                };
                quest_book::draw(egui, &v, &mut self.book)
            }
            Source::Live => {
                let c = cx.try_client()?;
                self.book.browse.refresh(c, at);
                let v = BookView {
                    cards: ac_world::quest_chain::quest_cards(),
                    cfg: quests,
                    acting: &c.quest_board,
                    pursuit: &c.pursuit,
                    me: Me {
                        level: c.world.stats.level.max(0) as u32,
                        margin: c.autoplay.config.growth.level_margin,
                    },
                    held: c.quest_flags(),
                    log: &c.quest_log,
                    now,
                    chain: &chain,
                    place: &place,
                };
                quest_book::draw(egui, &v, &mut self.book)
            }
        }
    }

    /// Put `edited` on the active session and in the saved rules, `was` the rules before it.
    fn apply_edit(&mut self, cx: &mut Ctx, was: &Config, edited: Config) {
        match &mut self.source {
            // The demo panel is live enough to click through offline.
            Source::Demo(d) => {
                d.config = edited;
            }
            Source::Live => {
                // Unticking "pick fights" is the rules' own stop: the
                // config alone leaves the fight held (`Client::let_go`).
                let stopped = was.fight.enabled && !edited.fight.enabled;
                // Only what was changed goes into the saved rules: the rest of a session's own
                // (a squad member's role, a mule's) is never the rules every session is given.
                self.saved = Config {
                    mule: false,
                    ..merge_edit(&self.saved, was, &edited)
                };
                if let Some(c) = cx.try_client() {
                    c.autoplay.config = edited;
                    if stopped {
                        c.let_go(ac_client::autoplay::Release::Stop);
                    }
                }
            }
        }
    }
}

/// `saved` with each setting `edited` changed from `was` taken over, and nothing else.
fn merge_edit(saved: &Config, was: &Config, edited: &Config) -> Config {
    let json = |c: &Config| serde_json::to_value(c).unwrap_or_default();
    let mut into = json(saved);
    merge_changed(&mut into, &json(was), &json(edited));
    serde_json::from_value(into).unwrap_or_else(|_| edited.clone())
}

/// Into `into`, the leaves `edited` has unlike `was`; an object is gone into key by key.
fn merge_changed(
    into: &mut serde_json::Value,
    was: &serde_json::Value,
    edited: &serde_json::Value,
) {
    use serde_json::Value;
    if was == edited {
        return;
    }
    let (Value::Object(w), Value::Object(e), Value::Object(i)) = (was, edited, &mut *into) else {
        *into = edited.clone();
        return;
    };
    for (k, ev) in e {
        let wv = w.get(k).unwrap_or(&Value::Null);
        if wv == ev {
            continue;
        }
        match i.get_mut(k) {
            Some(iv) => merge_changed(iv, wv, ev),
            None => {
                i.insert(k.clone(), ev.clone());
            }
        }
    }
}

/// A few quests in each state, for the demo window.
fn demo_quests() -> Vec<ac_client::quest_log::QuestLine> {
    use ac_client::autoplay::LootAction;
    use ac_client::quest_log::{Blocked, QuestLine, QuestState};
    use ac_world::quests::Kind;
    let line = |id: &str, title: &str, kind, giver: &str, givers, xp, state| QuestLine {
        id: id.into(),
        title: title.into(),
        kind,
        state,
        xp,
        xp_most: xp,
        givers,
        giver: giver.into(),
        on: id != "killtaskbloodshreth",
        every_way: false,
    };
    vec![
        line(
            "give:3684:2470",
            "Red Rat Tail",
            Kind::Item,
            "Yukara Miko the Collector",
            12,
            1_000,
            QuestState::Ready,
        ),
        line(
            "tothebarkeep",
            "Sent to the Barkeep",
            Kind::Talk,
            "Alcott",
            4,
            7_000,
            QuestState::Done,
        ),
        line(
            "topathwarden",
            "Sent to the Pathwarden",
            Kind::Talk,
            "Buckminster",
            4,
            9_300,
            QuestState::Ready,
        ),
        line(
            "give:3681",
            "Black Rat Tail",
            Kind::Item,
            "Collector",
            12,
            1_000,
            QuestState::WontComplete {
                rule: "nothing cheap".into(),
                does: LootAction::Skip,
            },
        ),
        line(
            "killtaskbloodshreth",
            "Blood Shreth Kill Task",
            Kind::Kill,
            "San Ming",
            1,
            120_000,
            QuestState::Off,
        ),
        line(
            "diremattekarkillcount",
            "Dire Mattekar Kill Counter",
            Kind::Kill,
            "Fergal the Dire",
            1,
            2_000_000,
            QuestState::Needs {
                more: 7,
                of: "Dire Mattekar".into(),
            },
        ),
        line(
            "give:35407",
            "Burnja's Board with Nails",
            Kind::Item,
            "Jarvis Hammerstone",
            1,
            1_839_776,
            QuestState::CantYet(Blocked::NeedsFirst {
                title: "the first Burnja's Board turned in".into(),
            }),
        ),
    ]
}

impl Plugin for Autoplay {
    fn name(&self) -> &str {
        "autoplay"
    }

    fn load(&mut self, settings: &Settings) {
        if let Some(v) = settings.get("autoplay.show") {
            self.show = v;
        }
        if let Some(v) = settings.get("quests.show") {
            self.show_quests = v;
        }
        if let Some(c) = settings.get::<Config>("autoplay.config") {
            self.saved = c;
        }
    }

    fn save(&self, settings: &mut Settings) {
        settings.set("autoplay.show", self.show);
        settings.set("quests.show", self.show_quests);
        settings.set("autoplay.config", &self.saved);
    }

    /// The sessions above the one dropped move down: what was applied
    /// to them stays applied.
    fn session_removed(&mut self, index: usize) {
        self.applied = self
            .applied
            .iter()
            .filter(|&&i| i != index)
            .map(|&i| if i > index { i - 1 } else { i })
            .collect();
    }

    /// Give a session the saved rules the first time it is seen.
    fn tick(&mut self, cx: &mut Ctx) {
        if !matches!(self.source, Source::Live) {
            return;
        }
        let saved = self.saved.clone();
        let i = cx.index;
        if self.applied.contains(&i) {
            return;
        }
        // Marked as done only once it actually reached the session. It
        // used to be marked first, so a tick where the client was not
        // yet there threw the rules away and never tried again: a
        // headless run would silently play by the defaults, and whether
        // it did came down to timing.
        // A mule's or an allegiance member's session plays by its host's rules alone: given these
        // first, a new mule set off with the hunter's buy list and quest calls, and every vassal
        // pursued the player's quests into the shared profile.
        let hosted: Vec<String> = [crate::mules::ACCOUNTS_KEY, crate::fealty::ACCOUNTS_KEY]
            .iter()
            .filter_map(|k| cx.board.get(k).and_then(|v| v.as_array().cloned()))
            .flatten()
            .filter_map(|m| m.get("account")?.as_str().map(str::to_string))
            .collect();
        if let Some(c) = cx.try_client() {
            if !hosted.contains(&c.config.account) {
                c.autoplay.config = saved;
            }
            self.applied.insert(i);
        }
    }

    fn ui(&mut self, cx: &mut Ctx, egui: &egui::Context) {
        if let Some(ask) = super::take_open(cx.board, "autoplay") {
            self.show = ask.apply(self.show);
        }
        if let Some(ask) = super::take_open(cx.board, quest_book::ID) {
            self.show_quests = ask.apply(self.show_quests);
        }
        if !self.show && !self.show_quests {
            return;
        }
        let was = match &self.source {
            Source::Demo(d) => Some(d.config.clone()),
            Source::Live => cx.try_client().map(|c| c.autoplay.config.clone()),
        };
        let Some(was) = was else { return };
        let mut edited = if self.show {
            self.draw_rules(cx, egui)
        } else {
            None
        };
        if std::mem::take(&mut self.open_book) {
            self.show_quests = true;
        }
        if self.show_quests {
            let base = edited.as_ref().unwrap_or(&was);
            if let Some(quests) = self.draw_book(cx, egui, &base.quests) {
                let mut with = base.clone();
                with.quests = quests;
                edited = Some(with);
            }
            if super::closed(quest_book::ID) {
                self.show_quests = false;
            }
        }
        if std::mem::take(&mut self.book.add_rule) {
            if let (Source::Live, Some(c)) = (&self.source, cx.try_client()) {
                add_quest_rule(c);
            }
        }
        if let Some(edited) = edited {
            self.apply_edit(cx, &was, edited);
        }
    }

    fn key(&mut self, _cx: &mut Ctx, key: egui::Key, pressed: bool) -> bool {
        if pressed && crate::keys::bound("autoplay", key) {
            self.show = !self.show;
            return true;
        }
        if pressed && crate::keys::bound(quest_book::ID, key) {
            self.show_quests = !self.show_quests;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_view() -> AutoplayView {
        match Autoplay::demo().source {
            Source::Demo(v) => v,
            Source::Live => unreachable!(),
        }
    }

    #[test]
    fn entries_are_added_once_and_dropped_by_row() {
        let mut list = Vec::new();
        assert!(add_entry(&mut list, "Drudge"));
        assert_eq!(list, vec!["Drudge".to_string()]);
        // Blank lines and repeats (in any case, with stray spaces) do
        // nothing.
        assert!(!add_entry(&mut list, "   "));
        assert!(!add_entry(&mut list, ""));
        assert!(!add_entry(&mut list, "drudge"));
        assert!(!add_entry(&mut list, "  Drudge  "));
        assert_eq!(list.len(), 1);
        assert!(add_entry(&mut list, " Olthoi "));
        assert_eq!(list, vec!["Drudge".to_string(), "Olthoi".to_string()]);
        // The x on a row drops that row and no other.
        assert!(remove_entry(&mut list, 0));
        assert_eq!(list, vec!["Olthoi".to_string()]);
        assert!(!remove_entry(&mut list, 1));
        assert!(remove_entry(&mut list, 0));
        assert!(list.is_empty());
        assert!(!remove_entry(&mut list, 0));
    }

    #[test]
    fn the_status_line_falls_back_to_the_label() {
        assert_eq!(
            status_line("fighting", "fighting Drudge Skulker"),
            "fighting Drudge Skulker"
        );
        assert_eq!(status_line("waiting", ""), "waiting");
        assert_eq!(status_line("waiting", "   "), "waiting");
        // When the two say different things, both are shown.
        assert_eq!(
            status_line("looting", "took 3 item(s)"),
            "looting: took 3 item(s)"
        );
    }

    #[test]
    fn the_demo_shows_a_character_in_a_fight() {
        let v = demo_view();
        assert!(v.config.enabled);
        assert_eq!(v.status, "fighting Drudge Skulker");
        assert_eq!(v.doing, "fighting");
        assert_eq!(v.salvager, "Brannoc");
        assert!(!v.config.buffs.spells.is_empty());
    }

    #[test]
    fn the_rules_survive_a_restart() {
        let mut p = Autoplay::default();
        let cfg = Config {
            enabled: true,
            fight: Fight {
                avoid: vec!["Olthoi".into()],
                ..Default::default()
            },
            ..Default::default()
        };
        p.saved = cfg.clone();
        p.show = true;
        let mut settings = Settings::new();
        p.save(&mut settings);

        let mut back = Autoplay::default();
        assert!(!back.show);
        assert_eq!(back.saved, Config::default());
        back.load(&settings);
        assert!(back.show);
        assert_eq!(back.saved, cfg);
    }

    #[test]
    fn a_settings_file_without_rules_leaves_the_defaults() {
        // Untouched rules are still written, so the file always says
        // what the character would do.
        let p = Autoplay::default();
        let mut settings = Settings::new();
        p.save(&mut settings);
        assert!(settings.contains("autoplay.config"));
        assert_eq!(
            settings.get::<Config>("autoplay.config"),
            Some(Config::default())
        );
        // Nothing stored at all: the defaults stand.
        let mut back = Autoplay::default();
        back.load(&Settings::new());
        assert_eq!(back.saved, Config::default());
        assert!(!back.saved.enabled, "it never starts playing by itself");
    }

    #[test]
    fn turning_off_the_auto_skilling_is_remembered() {
        // Spending experience is on out of the box, and each growth rule
        // is its own switch: turning the skilling off leaves the hunting
        // and the town runs alone.
        assert!(Config::default().growth.auto_xp);
        let mut p = Autoplay::default();
        p.saved.growth.auto_xp = false;
        let mut settings = Settings::new();
        p.save(&mut settings);
        let mut back = Autoplay::default();
        back.load(&settings);
        assert!(
            !back.saved.growth.auto_xp,
            "the character is raised by hand"
        );
        assert!(back.saved.growth.hunt_grounds, "hunting is untouched");
        assert!(back.saved.growth.town_runs, "town runs are untouched");
    }

    #[test]
    fn the_loot_profile_chosen_is_remembered() {
        // Out of the box a character reads the profile the shelf starts with.
        assert_eq!(Config::default().loot.profile, "Starter");
        let mut p = Autoplay::default();
        p.saved.loot.profile = "Mule".into();
        let mut settings = Settings::new();
        p.save(&mut settings);
        let mut back = Autoplay::default();
        back.load(&settings);
        assert_eq!(back.saved.loot.profile, "Mule");
    }

    #[test]
    fn a_settings_file_from_before_the_profile_held_the_loot_still_loads() {
        // The switches that moved into the profile are ignored, not an
        // error: refusing the file would throw away every other autoplay
        // setting with them.
        let old: Loot = serde_json::from_str(
            r#"{"enabled":true,"always":["Pyreal"],"never":[],"appraise":true,"salvage":true,"hand_off":true,"tidy_pack":false,"after_every_fight":true,"carry_up_to":1.5,"profile":""}"#,
        )
        .unwrap();
        assert_eq!(old.profile, "");
        let missing: Loot = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert_eq!(missing.profile, "Starter");
    }

    #[test]
    fn where_and_how_to_hunt_is_remembered() {
        use ac_world::hunting::Tactic;
        // Out of the box: anywhere that suits, hunted to suit.
        let out = Config::default().growth;
        assert_eq!(out.hunt_at, 0);
        assert_eq!(out.tactic, Tactic::Auto);

        let mut p = Autoplay::default();
        p.saved.growth.hunt_at = 0xA9B4_0000;
        p.saved.growth.tactic = Tactic::Camp;
        let mut settings = Settings::new();
        p.save(&mut settings);
        let mut back = Autoplay::default();
        back.load(&settings);
        assert_eq!(back.saved.growth.hunt_at, 0xA9B4_0000);
        assert_eq!(back.saved.growth.tactic, Tactic::Camp);
    }

    #[test]
    fn a_rules_file_written_before_tactics_existed_still_loads() {
        let old: ac_client::growth::Growth =
            serde_json::from_str(r#"{"auto_xp":true,"hunt_grounds":true}"#).unwrap();
        assert_eq!(old.hunt_at, 0, "no ground pinned");
        assert_eq!(old.tactic, ac_world::hunting::Tactic::Auto);
    }

    #[test]
    fn how_the_party_restocks_is_remembered() {
        // Out of the box a party restocks together, everyone walking to
        // town, and shares the takings.
        let out_of_the_box = Config::default().team.restock;
        assert!(out_of_the_box.together);
        assert!(out_of_the_box.share_money);
        assert_eq!(out_of_the_box.plan, Plan::Everyone);

        let mut p = Autoplay::default();
        p.saved.team.restock.plan = Plan::Quartermaster;
        p.saved.team.restock.go_at = 0.5;
        p.saved.team.restock.share_money = false;
        let mut settings = Settings::new();
        p.save(&mut settings);
        let mut back = Autoplay::default();
        back.load(&settings);
        assert_eq!(back.saved.team.restock.plan, Plan::Quartermaster);
        assert_eq!(back.saved.team.restock.go_at, 0.5);
        assert!(!back.saved.team.restock.share_money);
    }

    #[test]
    fn settings_written_before_restocking_existed_still_load() {
        // A rules file from an older build has no restock block at all;
        // it has to come back with the defaults rather than fail.
        let mut settings = Settings::new();
        let mut p = Autoplay::default();
        p.saved.growth.auto_xp = false;
        p.save(&mut settings);
        let mut back = Autoplay::default();
        back.load(&settings);
        assert_eq!(back.saved.team.restock, Config::default().team.restock);
    }

    #[test]
    fn the_quests_switched_on_and_off_survive_a_restart() {
        let mut p = Autoplay::default();
        p.saved.quests.on = true;
        p.saved.quests.off = vec!["killtaskbloodshreth".into()];
        let mut settings = Settings::new();
        p.save(&mut settings);
        let mut back = Autoplay::default();
        back.load(&settings);
        assert_eq!(back.saved.quests, p.saved.quests);
        assert!(back.saved.quests.is_on("give:3684:2470"));
        assert!(!back.saved.quests.is_on("killtaskbloodshreth"));
    }

    #[test]
    fn a_settings_file_from_before_quests_loads_with_them_off() {
        let mut settings = Settings::new();
        settings.set("autoplay.config", serde_json::json!({"enabled": true}));
        let mut back = Autoplay::default();
        back.load(&settings);
        assert!(back.saved.enabled);
        assert!(!back.saved.quests.on, "nothing changes until it is ticked");
        assert!(back.saved.quests.off.is_empty());
    }

    #[test]
    fn the_demo_lists_quests_in_each_state() {
        let v = demo_view();
        assert!(v.config.quests.on);
        let said: Vec<String> = v
            .quests
            .iter()
            .map(|l| super::super::quest_list::words(&l.state, true, 0))
            .collect();
        for words in ["ready", "won't complete", "can't do yet", "needs", "done"] {
            assert!(
                said.iter().any(|s| s.starts_with(words)),
                "{words}: {said:?}"
            );
        }
    }

    /// Run `f` with a frame's plugin context and no session.
    fn in_a_frame(p: &mut Autoplay, board: &mut crate::Blackboard) {
        let mut settings = Settings::new();
        let mut icons = crate::IconCache::default();
        let mut cx = Ctx {
            clients: Vec::new(),
            index: 0,
            board,
            settings: &mut settings,
            icons: &mut icons,
            dt: 0.05,
            now: std::time::Instant::now(),
            chat: Vec::new(),
            activate: None,
            quit: false,
            pick_data_dir: false,
            start_sessions: Vec::new(),
            stop_sessions: Vec::new(),
        };
        let egui = egui::Context::default();
        let mut out = egui.run_ui(Default::default(), |_| p.ui(&mut cx, &egui));
        out.textures_delta.clear();
    }

    #[test]
    fn the_quests_window_opens_from_the_menu_and_from_autoplay() {
        let mut p = Autoplay::demo();
        let mut board = crate::Blackboard::default();
        assert!(crate::keys::ACTIONS.iter().any(|a| a.id == quest_book::ID));
        super::super::request_open(&mut board, quest_book::ID, super::super::Ask::Toggle);
        in_a_frame(&mut p, &mut board);
        assert!(p.show_quests, "the menu's row opens it");
        super::super::request_open(&mut board, quest_book::ID, super::super::Ask::Close);
        in_a_frame(&mut p, &mut board);
        assert!(!p.show_quests);
        p.open_book = true;
        in_a_frame(&mut p, &mut board);
        assert!(p.show_quests, "the autoplay window's button opens it");
        assert!(p.show, "and the autoplay window stays open");
    }

    #[test]
    fn an_edit_on_a_squad_members_session_saves_only_what_was_changed() {
        // Live 2026-11-27: autoplay ticked on with a squad member's session in the window saved
        // its rules whole, and Blargerton came back with no jobs, no fights and the Squad profile.
        let mut p = Autoplay::default();
        p.saved.team.jobs = vec!["gottamiannote4award".into()];
        p.saved.fight.enabled = true;
        let mut member = p.saved.clone();
        member.team.jobs.clear();
        member.fight.enabled = false;
        member.loot.profile = ac_client::profile::SQUAD.into();
        member.enabled = false;
        let mut edited = member.clone();
        edited.enabled = true;
        let mut board = crate::Blackboard::default();
        let mut settings = Settings::new();
        let mut icons = crate::IconCache::default();
        let mut cx = Ctx {
            clients: Vec::new(),
            index: 0,
            board: &mut board,
            settings: &mut settings,
            icons: &mut icons,
            dt: 0.05,
            now: std::time::Instant::now(),
            chat: Vec::new(),
            activate: None,
            quit: false,
            pick_data_dir: false,
            start_sessions: Vec::new(),
            stop_sessions: Vec::new(),
        };
        let profile = p.saved.loot.profile.clone();
        p.apply_edit(&mut cx, &member, edited);
        assert!(p.saved.enabled, "the change itself");
        assert_eq!(p.saved.team.jobs, ["gottamiannote4award"]);
        assert!(p.saved.fight.enabled, "the member's fights off");
        assert_eq!(p.saved.loot.profile, profile, "the member's profile");
    }

    #[test]
    fn do_this_quest_is_saved_and_survives_a_restart() {
        let mut p = Autoplay::default();
        let was = p.saved.clone();
        let mut edited = was.clone();
        edited
            .quests
            .pursue_quest("augmentationprovinggroundaccess", false, 100);
        edited.quests.pursue_quest("engorgedeaterjaw", true, 200);
        let mut board = crate::Blackboard::default();
        let mut settings = Settings::new();
        let mut icons = crate::IconCache::default();
        let mut cx = Ctx {
            clients: Vec::new(),
            index: 0,
            board: &mut board,
            settings: &mut settings,
            icons: &mut icons,
            dt: 0.05,
            now: std::time::Instant::now(),
            chat: Vec::new(),
            activate: None,
            quit: false,
            pick_data_dir: false,
            start_sessions: Vec::new(),
            stop_sessions: Vec::new(),
        };
        p.apply_edit(&mut cx, &was, edited);
        p.show_quests = true;
        let mut saved = Settings::new();
        p.save(&mut saved);
        let mut back = Autoplay::default();
        back.load(&saved);
        let pursued: Vec<(&str, bool, u64)> = back
            .saved
            .quests
            .pursue
            .iter()
            .map(|q| (q.id.as_str(), q.again, q.since))
            .collect();
        assert_eq!(
            pursued,
            [
                ("augmentationprovinggroundaccess", false, 100),
                ("engorgedeaterjaw", true, 200)
            ]
        );
        assert!(back.show_quests, "the window opens where it was left");
    }
}
