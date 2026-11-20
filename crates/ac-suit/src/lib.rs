//! The Suit Builder: from every character's gear, the armour, full-coverage underclothes,
//! jewellery, cloak and aetheria that meet every requirement (spell families at a tier, rating
//! minimums, set counts), with the most armour, then the fewest cuts and gives.
//! Pure: gear, the wearer and the spell facts come in as data (docs/suit-builder-design.md).

mod blocking;
pub mod cut;
mod fits;
mod prune;
mod search;
pub mod slots;

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

pub use cut::Cut;
pub use slots::{Class, Slots};

/// Arcane Lore's skill id: item magic activates only at or above the item's difficulty
/// (WorldObject_Use.cs:204-210).
pub const ARCANE_LORE: u32 = 14;
/// Spell requirements a brief may hold; covered families travel as bits of a `u128`.
pub const MAX_SPELLS: usize = 128;

/// A gear rating, by its ACE `PropertyInt` (PropertyInt.cs:584-625); suits add them with no cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Rating {
    Damage,
    DamageResist,
    Crit,
    CritResist,
    CritDamage,
    CritDamageResist,
    HealingBoost,
    NetherResist,
    LifeResist,
    MaxHealth,
    PkDamage,
    PkDamageResist,
    Overpower,
    OverpowerResist,
}

impl Rating {
    pub const ALL: [Rating; 14] = [
        Rating::Damage,
        Rating::DamageResist,
        Rating::Crit,
        Rating::CritResist,
        Rating::CritDamage,
        Rating::CritDamageResist,
        Rating::HealingBoost,
        Rating::NetherResist,
        Rating::LifeResist,
        Rating::MaxHealth,
        Rating::PkDamage,
        Rating::PkDamageResist,
        Rating::Overpower,
        Rating::OverpowerResist,
    ];

    /// The item's `PropertyInt` holding it.
    pub fn property(self) -> u32 {
        match self {
            Rating::Damage => 370,
            Rating::DamageResist => 371,
            Rating::Crit => 372,
            Rating::CritResist => 373,
            Rating::CritDamage => 374,
            Rating::CritDamageResist => 375,
            Rating::HealingBoost => 376,
            Rating::NetherResist => 377,
            Rating::LifeResist => 378,
            Rating::MaxHealth => 379,
            Rating::PkDamage => 383,
            Rating::PkDamageResist => 384,
            Rating::Overpower => 388,
            Rating::OverpowerResist => 389,
        }
    }

    pub fn from_property(property: u32) -> Option<Rating> {
        Rating::ALL.into_iter().find(|r| r.property() == property)
    }

    pub fn name(self) -> &'static str {
        match self {
            Rating::Damage => "Damage",
            Rating::DamageResist => "Damage Resist",
            Rating::Crit => "Crit",
            Rating::CritResist => "Crit Resist",
            Rating::CritDamage => "Crit Damage",
            Rating::CritDamageResist => "Crit Damage Resist",
            Rating::HealingBoost => "Healing Boost",
            Rating::NetherResist => "Nether Resist",
            Rating::LifeResist => "Life Resist",
            Rating::MaxHealth => "Max Health",
            Rating::PkDamage => "PK Damage",
            Rating::PkDamageResist => "PK Damage Resist",
            Rating::Overpower => "Overpower",
            Rating::OverpowerResist => "Overpower Resist",
        }
    }
}

/// A spell family the wearer must get: category `category` at power `power` or more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SpellGoal {
    pub category: u32,
    pub power: u32,
}

/// A rating total the suit must reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RatingGoal {
    pub rating: Rating,
    pub min: i32,
}

/// A set (`EquipmentSetId`) the suit must count at least `count` of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SetGoal {
    pub set: u32,
    pub count: u32,
}

/// One requirement of a brief; every one is hard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Requirement {
    Spell(SpellGoal),
    Rating(RatingGoal),
    Set(SetGoal),
}

/// Which kinds of gear a suit may use beyond armour, full underclothes, jewellery and cloak.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    /// Cut multi-slot armour with the reduction tools.
    pub tailoring: bool,
    /// Cloth caps, gloves and shoes.
    pub extremity_clothing: bool,
    /// Robes and other clothing over armour slots.
    pub robes: bool,
    /// Weapons and shields.
    pub hands: bool,
    /// Suits to return, each differing from the others by a gear.
    pub alternatives: usize,
    /// Search nodes before giving the best so far as unproven.
    pub budget: u64,
}

impl Default for Choices {
    fn default() -> Self {
        Choices {
            tailoring: true,
            extremity_clothing: false,
            robes: false,
            hands: false,
            alternatives: 5,
            budget: 5_000_000,
        }
    }
}

/// What the player asks for: the requirements, the slots a suit may use (an upper bound) and the
/// kinds of gear.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brief {
    pub spells: Vec<SpellGoal>,
    pub ratings: Vec<RatingGoal>,
    pub sets: Vec<SetGoal>,
    pub allowed: Slots,
    pub choices: Choices,
}

impl Default for Brief {
    fn default() -> Self {
        Brief {
            spells: Vec::new(),
            ratings: Vec::new(),
            sets: Vec::new(),
            allowed: Slots(Slots::EVERY.0 & !(Slots::MAIN_HAND.0 | Slots::OFF_HAND.0)),
            choices: Choices::default(),
        }
    }
}

impl Brief {
    /// Every requirement in a fixed order: spells, ratings, sets.
    pub fn requirements(&self) -> Vec<Requirement> {
        self.spells
            .iter()
            .map(|&g| Requirement::Spell(g))
            .chain(self.ratings.iter().map(|&g| Requirement::Rating(g)))
            .chain(self.sets.iter().map(|&g| Requirement::Set(g)))
            .collect()
    }
}

/// Item magic's activation limits (WorldObject_Use.cs:204-228, 315-322); 0 is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Activation {
    /// `ItemDifficulty`: Arcane Lore needed.
    pub arcane_lore: u32,
    /// `ItemSkillLimit` and `ItemSkillLevelLimit`.
    pub skill: u32,
    pub skill_level: u32,
    /// `HeritageGroup` the magic answers to.
    pub heritage: u32,
}

/// One item as the builder sees it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gear {
    pub guid: u32,
    pub name: String,
    /// Who holds it; the wearer's own gear has the wearer's holder.
    pub holder: String,
    pub item_type: u32,
    pub valid_locations: u32,
    /// `ClothingPriority`; 0 for gear without coverage.
    pub coverage: u32,
    pub spells: Vec<u32>,
    pub ratings: Vec<(Rating, i32)>,
    pub armor_level: u32,
    /// `EquipmentSetId`, 0 for none, and what it adds to the set's count (1, or its item level).
    pub set: u32,
    pub set_weight: u32,
    /// Wield requirements `(kind, what, difficulty)` (Player_Inventory.cs:2126-2228).
    pub wield: Vec<(u32, u32, u32)>,
    pub activation: Activation,
    /// `HeritageSpecificArmor`, 0 for any.
    pub heritage_armor: u32,
    /// Has a workmanship: loot-generated, so the tools may cut it.
    pub loot: bool,
    pub retained: bool,
    pub attuned: bool,
    pub appraised: bool,
}

/// A skill on the wearer's sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillLevel {
    pub base: u32,
    /// Buffs counted, as last seen.
    pub current: u32,
    /// 1 untrained, 2 trained, 3 specialised.
    pub training: u32,
}

/// The character to dress, as wield and activation checks read it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wearer {
    pub holder: String,
    pub level: u32,
    pub heritage: u32,
    pub creature_type: u32,
    pub skills: BTreeMap<u32, SkillLevel>,
    /// Attribute id to (base, current).
    pub attributes: BTreeMap<u32, (u32, u32)>,
    /// Vital id to (base, maximum).
    pub vitals: BTreeMap<u32, (u32, u32)>,
    pub ints: BTreeMap<u32, i32>,
    pub bools: BTreeMap<u32, bool>,
    /// The sigil slots unlocked (Player_Inventory.cs:1771-1779).
    pub sigils: Slots,
}

/// What a spell is to the builder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellFact {
    pub category: u32,
    pub power: u32,
    /// Cast on the wearer rather than on the item (Creature_Magic.cs:113-130).
    pub on_wearer: bool,
}

/// Spells and sets from the spell table, passed in so the crate reads no DAT.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpellFacts {
    pub spells: BTreeMap<u32, SpellFact>,
    /// Set id to its defined tiers: (pieces, the tier's whole spell list), ascending.
    pub sets: BTreeMap<u32, Vec<(u32, Vec<u32>)>>,
}

impl SpellFacts {
    /// The spells set `set` grants at `count`: the highest tier at or under the count, the count
    /// capped at the top tier (WorldObject_Set.cs:149-181; ACE.DatLoader/Entity/SpellSet.cs:19-35).
    pub fn set_spells(&self, set: u32, count: u32) -> &[u32] {
        let Some(tiers) = self.sets.get(&set) else {
            return &[];
        };
        let top = tiers.iter().map(|(level, _)| *level).max().unwrap_or(0);
        let level = count.min(top);
        tiers
            .iter()
            .filter(|(at, _)| *at <= level)
            .max_by_key(|(at, _)| *at)
            .map_or(&[][..], |(_, spells)| spells.as_slice())
    }

    /// Whether `spell` gives the wearer `goal`.
    pub fn meets_goal(&self, spell: u32, goal: SpellGoal) -> bool {
        self.spells
            .get(&spell)
            .is_some_and(|f| f.on_wearer && f.category == goal.category && f.power >= goal.power)
    }
}

/// Why a gear was not considered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Excluded {
    NotAppraised,
    CoverageUnknown,
    /// Underclothes without a full shirt's or pants' coverage.
    PartialCoverage,
    ExtremityClothing,
    Robe,
    Hands,
    SigilLocked,
    Unwearable,
    /// A wield requirement `(kind, what, difficulty)` the wearer fails.
    Wield(u32, u32, u32),
    HeritageArmor,
    /// Attuned, and held by someone else: it cannot be given.
    AttunedElsewhere,
    /// Every way to wear it touches a slot the brief does not allow.
    NoAllowedSlot,
}

/// One gear of a suit, where it goes and what it brings.
#[derive(Clone, Debug, PartialEq)]
pub struct SuitPiece {
    /// Index into the gear passed in.
    pub gear: usize,
    pub slots: Slots,
    /// The tools to use first, in order.
    pub cuts: Vec<Cut>,
    /// The requirements its own spells, ratings or set help.
    pub brings: Vec<Requirement>,
    /// A buffed-skill wield requirement it meets only with buffs.
    pub needs_buffs: bool,
    /// Its spells do not activate for the wearer.
    pub inactive: bool,
}

/// One suit meeting every requirement.
#[derive(Clone, Debug, PartialEq)]
pub struct Suit {
    pub pieces: Vec<SuitPiece>,
    /// Every rating the pieces carry, summed.
    pub ratings: Vec<(Rating, i32)>,
    /// Each set's count and the spells its bonus grants at it.
    pub sets: Vec<(u32, u32, Vec<u32>)>,
    /// Armour level times outer slots covered, summed.
    pub armor: u32,
    pub steps: u32,
    pub gives: u32,
}

/// The builder's answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SuitAnswer {
    /// Best first; empty when no suit meets every requirement.
    pub suits: Vec<Suit>,
    /// The search finished: the first suit is the best, or no suit exists.
    pub proven: bool,
    pub nodes: u64,
    /// With no suit: requirements that cannot all be met together, each needed for that.
    pub blocking: Vec<Requirement>,
    /// Gear left out, by index, with why.
    pub excluded: Vec<(usize, Excluded)>,
}

/// The suits for `brief` from `gear` on `wearer`; `stop` cancels, giving what was found.
pub fn build_suits(
    gear: &[Gear],
    wearer: &Wearer,
    facts: &SpellFacts,
    brief: &Brief,
    stop: &AtomicBool,
) -> SuitAnswer {
    let made = fits::make_fits(gear, wearer, facts, brief);
    let model = prune::Model::new(facts, brief, made.fits);
    let all: Vec<usize> = (0..model.goals.len()).collect();
    let mut budget = brief.choices.budget;
    let found = search::run(
        &model,
        &all,
        brief.choices.alternatives.max(1),
        false,
        &mut budget,
        stop,
    );
    let mut answer = SuitAnswer {
        proven: !found.cut_short,
        nodes: found.nodes,
        excluded: made.excluded,
        ..SuitAnswer::default()
    };
    if found.suits.is_empty() {
        let blocked = blocking::blocking_set(&model, &mut budget, stop);
        answer.proven &= blocked.proven;
        answer.nodes += blocked.nodes;
        answer.blocking = blocked.members.iter().map(|&g| model.goals[g]).collect();
    } else {
        answer.suits = found
            .suits
            .iter()
            .map(|chosen| model.suit_of(chosen, gear, facts, &made.needs_buffs, &made.inactive))
            .collect();
    }
    answer
}
