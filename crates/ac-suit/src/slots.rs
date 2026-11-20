//! Body slots as one `u64`: ACE's coverage bits as they are in the low 32 (CoverageMask.cs:11-29,
//! the cloak's 0x20000 as the world database has it), the location slots in bits 32-42. Two worn
//! pieces conflict exactly when their masks overlap (Creature_Equipment.cs:86-105).

use serde::{Deserialize, Serialize};

/// A set of body slots.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct Slots(pub u64);

impl Slots {
    pub const NONE: Slots = Slots(0);
    /// `CoverageMask.Unknown`, set on some breeches (0x13).
    pub const UNKNOWN: Slots = Slots(0x1);
    pub const UNDER_UPPER_LEGS: Slots = Slots(0x2);
    pub const UNDER_LOWER_LEGS: Slots = Slots(0x4);
    pub const UNDER_CHEST: Slots = Slots(0x8);
    pub const UNDER_ABDOMEN: Slots = Slots(0x10);
    pub const UNDER_UPPER_ARMS: Slots = Slots(0x20);
    pub const UNDER_LOWER_ARMS: Slots = Slots(0x40);
    pub const UPPER_LEGS: Slots = Slots(0x100);
    pub const LOWER_LEGS: Slots = Slots(0x200);
    pub const CHEST: Slots = Slots(0x400);
    pub const ABDOMEN: Slots = Slots(0x800);
    pub const UPPER_ARMS: Slots = Slots(0x1000);
    pub const LOWER_ARMS: Slots = Slots(0x2000);
    pub const HEAD: Slots = Slots(0x4000);
    pub const HANDS: Slots = Slots(0x8000);
    pub const FEET: Slots = Slots(0x10000);
    /// A cloak's coverage, outside ACE's enum; 19 cloak weenies carry it.
    pub const CLOAK: Slots = Slots(0x20000);
    pub const NECK: Slots = Slots(1 << 32);
    pub const WRIST_LEFT: Slots = Slots(1 << 33);
    pub const WRIST_RIGHT: Slots = Slots(1 << 34);
    pub const FINGER_LEFT: Slots = Slots(1 << 35);
    pub const FINGER_RIGHT: Slots = Slots(1 << 36);
    pub const TRINKET: Slots = Slots(1 << 37);
    pub const SIGIL_BLUE: Slots = Slots(1 << 38);
    pub const SIGIL_YELLOW: Slots = Slots(1 << 39);
    pub const SIGIL_RED: Slots = Slots(1 << 40);
    /// Melee, missile, held and two-handed weapons.
    pub const MAIN_HAND: Slots = Slots(1 << 41);
    pub const OFF_HAND: Slots = Slots(1 << 42);

    /// Every under bit, `Unknown` included (CoverageMask.cs:34).
    pub const UNDER: Slots = Slots(0x7F);
    /// The armour slots: outer six, head, hands and feet; armour counts once per slot covered.
    pub const OUTER: Slots = Slots(0x1FF00);
    /// What a shirt must cover to count (the user's full-coverage rule).
    pub const SHIRT_FULL: Slots = Slots(0x68);
    /// What pants must cover to count.
    pub const PANTS_FULL: Slots = Slots(0x16);
    pub const SIGILS: Slots = Slots(0x7 << 38);
    pub const EVERY: Slots = Slots(0x3_FFFF | (0x7FF << 32));

    pub const fn union(self, other: Slots) -> Slots {
        Slots(self.0 | other.0)
    }

    pub const fn has(self, other: Slots) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn meets(self, other: Slots) -> bool {
        self.0 & other.0 != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// Each single bit, lowest first.
    pub fn bits(self) -> impl Iterator<Item = Slots> {
        let mut rest = self.0;
        std::iter::from_fn(move || {
            if rest == 0 {
                return None;
            }
            let low = rest.isolate_lowest_one();
            rest &= !low;
            Some(Slots(low))
        })
    }
}

/// The slots a player picks, as the window shows them; Shirt and Pants stand for their under bits.
pub const GROUPS: &[(&str, Slots)] = &[
    ("Head", Slots::HEAD),
    ("Chest", Slots::CHEST),
    ("Abdomen", Slots::ABDOMEN),
    ("Upper arms", Slots::UPPER_ARMS),
    ("Lower arms", Slots::LOWER_ARMS),
    ("Hands", Slots::HANDS),
    ("Upper legs", Slots::UPPER_LEGS),
    ("Lower legs", Slots::LOWER_LEGS),
    ("Feet", Slots::FEET),
    ("Shirt", Slots(0x68)),
    ("Pants", Slots(0x17)),
    ("Neck", Slots::NECK),
    ("Left wrist", Slots::WRIST_LEFT),
    ("Right wrist", Slots::WRIST_RIGHT),
    ("Left finger", Slots::FINGER_LEFT),
    ("Right finger", Slots::FINGER_RIGHT),
    ("Trinket", Slots::TRINKET),
    ("Cloak", Slots::CLOAK),
    ("Blue sigil", Slots::SIGIL_BLUE),
    ("Yellow sigil", Slots::SIGIL_YELLOW),
    ("Red sigil", Slots::SIGIL_RED),
    ("Main hand", Slots::MAIN_HAND),
    ("Off hand", Slots::OFF_HAND),
];

/// The player-facing names of `slots`, in [`GROUPS`] order.
pub fn slot_names(slots: Slots) -> Vec<&'static str> {
    GROUPS
        .iter()
        .filter(|(_, group)| slots.meets(*group))
        .map(|(name, _)| *name)
        .collect()
}

/// ACE `EquipMask` bits (EquipMask.cs:12-42) the builder reads.
pub mod equip {
    pub const HEAD_WEAR: u32 = 0x1;
    pub const HAND_WEAR: u32 = 0x20;
    pub const FOOT_WEAR: u32 = 0x100;
    pub const CHEST_ARMOR: u32 = 0x200;
    pub const ABDOMEN_ARMOR: u32 = 0x400;
    pub const UPPER_ARM_ARMOR: u32 = 0x800;
    pub const LOWER_ARM_ARMOR: u32 = 0x1000;
    pub const UPPER_LEG_ARMOR: u32 = 0x2000;
    pub const LOWER_LEG_ARMOR: u32 = 0x4000;
    pub const NECK_WEAR: u32 = 0x8000;
    pub const WRIST_LEFT: u32 = 0x1_0000;
    pub const WRIST_RIGHT: u32 = 0x2_0000;
    pub const FINGER_LEFT: u32 = 0x4_0000;
    pub const FINGER_RIGHT: u32 = 0x8_0000;
    pub const MELEE_WEAPON: u32 = 0x10_0000;
    pub const SHIELD: u32 = 0x20_0000;
    pub const MISSILE_WEAPON: u32 = 0x40_0000;
    pub const HELD: u32 = 0x100_0000;
    pub const TWO_HANDED: u32 = 0x200_0000;
    pub const TRINKET: u32 = 0x400_0000;
    pub const CLOAK: u32 = 0x800_0000;
    pub const SIGIL_ONE: u32 = 0x1000_0000;
    pub const SIGIL_TWO: u32 = 0x2000_0000;
    pub const SIGIL_THREE: u32 = 0x4000_0000;
}

/// ACE `ItemType` bits (ACE.Entity/Enum/ItemType.cs) the classes read.
pub mod item_type {
    pub const ARMOR: u32 = 0x2;
    pub const CLOTHING: u32 = 0x4;
}

/// The single location slot of each location bit; a two-handed weapon takes both hands.
const LOCATIONS: &[(u32, Slots)] = &[
    (equip::NECK_WEAR, Slots::NECK),
    (equip::WRIST_LEFT, Slots::WRIST_LEFT),
    (equip::WRIST_RIGHT, Slots::WRIST_RIGHT),
    (equip::FINGER_LEFT, Slots::FINGER_LEFT),
    (equip::FINGER_RIGHT, Slots::FINGER_RIGHT),
    (equip::TRINKET, Slots::TRINKET),
    (equip::CLOAK, Slots::CLOAK),
    (equip::SIGIL_ONE, Slots::SIGIL_BLUE),
    (equip::SIGIL_TWO, Slots::SIGIL_YELLOW),
    (equip::SIGIL_THREE, Slots::SIGIL_RED),
    (equip::MELEE_WEAPON, Slots::MAIN_HAND),
    (equip::MISSILE_WEAPON, Slots::MAIN_HAND),
    (equip::HELD, Slots::MAIN_HAND),
    (equip::SHIELD, Slots::OFF_HAND),
    (
        equip::TWO_HANDED,
        Slots(Slots::MAIN_HAND.0 | Slots::OFF_HAND.0),
    ),
];

/// Each way a gear without coverage can be worn: one location from its `ValidLocations` per fit.
pub fn location_fits(valid_locations: u32) -> Vec<Slots> {
    let mut out: Vec<Slots> = Vec::new();
    for &(bit, slots) in LOCATIONS {
        if valid_locations & bit != 0 && !out.contains(&slots) {
            out.push(slots);
        }
    }
    out
}

/// What a gear is to a suit, from its coverage, `ValidLocations` and `ItemType` (§2.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Armor,
    /// Under bits only, with all of a shirt's or all of pants' coverage.
    Underclothes,
    /// Under bits only, missing an arm or a lower leg: never worn by a suit.
    PartialUnderclothes,
    /// Clothing on exactly the head, hands or feet (steel-tinkerable, RecipeManager_New.cs:277).
    ExtremityClothing,
    /// Clothing with outer bits: robes, tabards.
    OuterClothing,
    Cloak,
    Jewelry,
    Aetheria,
    /// Weapons and shields.
    Hands,
    Unwearable,
}

/// The class of a gear with `coverage` (0 when it has none), `valid_locations` and `kind`.
pub fn class_of(coverage: u32, valid_locations: u32, kind: u32) -> Class {
    let cover = Slots(coverage as u64);
    if !cover.is_empty() {
        if cover.meets(Slots::CLOAK) {
            return Class::Cloak;
        }
        if cover.0 & !Slots::UNDER.0 == 0 {
            return if cover.has(Slots::SHIRT_FULL) || cover.has(Slots::PANTS_FULL) {
                Class::Underclothes
            } else {
                Class::PartialUnderclothes
            };
        }
        if kind & item_type::CLOTHING != 0 && kind & item_type::ARMOR == 0 {
            let extremity = [Slots::HEAD, Slots::HANDS, Slots::FEET];
            if extremity.contains(&cover) {
                return Class::ExtremityClothing;
            }
            return Class::OuterClothing;
        }
        return Class::Armor;
    }
    if valid_locations & equip::CLOAK != 0 {
        Class::Cloak
    } else if valid_locations & (equip::SIGIL_ONE | equip::SIGIL_TWO | equip::SIGIL_THREE) != 0 {
        Class::Aetheria
    } else if valid_locations
        & (equip::NECK_WEAR
            | equip::WRIST_LEFT
            | equip::WRIST_RIGHT
            | equip::FINGER_LEFT
            | equip::FINGER_RIGHT
            | equip::TRINKET)
        != 0
    {
        Class::Jewelry
    } else if valid_locations
        & (equip::MELEE_WEAPON
            | equip::MISSILE_WEAPON
            | equip::HELD
            | equip::SHIELD
            | equip::TWO_HANDED)
        != 0
    {
        Class::Hands
    } else {
        Class::Unwearable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loot_shirts_and_pants_are_judged_by_full_coverage() {
        // Coverage of every loot clothing weenie (ClothingWcids.cs, world database).
        assert_eq!(class_of(0x68, 0x1E, 4), Class::Underclothes); // shirt, smock
        assert_eq!(class_of(0x16, 0xC4, 4), Class::Underclothes); // pants, trousers
        assert_eq!(class_of(0x7E, 0xDE, 4), Class::Underclothes); // raiment
        assert_eq!(class_of(0x78, 0x1E, 4), Class::Underclothes); // kimono top
        assert_eq!(class_of(0x28, 0xE, 4), Class::PartialUnderclothes); // tunic
        assert_eq!(class_of(0x8, 0x6, 4), Class::PartialUnderclothes); // doublet
        assert_eq!(class_of(0x13, 0x44, 4), Class::PartialUnderclothes); // breeches
    }

    #[test]
    fn coverage_tells_armour_from_clothing() {
        assert_eq!(class_of(0x8000, 0x20, 4), Class::ExtremityClothing);
        assert_eq!(class_of(0x8000, 0x20, 2), Class::Armor);
        assert_eq!(class_of(0x13F00, 0x7F00, 4), Class::OuterClothing);
        assert_eq!(class_of(0x13F00, 0x7F00, 2), Class::Armor);
        assert_eq!(class_of(0x20000, 0x800_0000, 4), Class::Cloak);
        assert_eq!(class_of(0, 0xC_0000, 8), Class::Jewelry);
        assert_eq!(class_of(0, 0x1000_0000, 8), Class::Aetheria);
        assert_eq!(class_of(0, 0x20_0000, 2), Class::Hands);
    }

    #[test]
    fn a_ring_fits_either_finger_and_a_two_hander_both_hands() {
        assert_eq!(
            location_fits(0xC_0000),
            vec![Slots::FINGER_LEFT, Slots::FINGER_RIGHT]
        );
        assert_eq!(
            location_fits(equip::TWO_HANDED),
            vec![Slots::MAIN_HAND.union(Slots::OFF_HAND)]
        );
    }

    #[test]
    fn full_shirt_and_full_pants_never_overlap() {
        assert!(!Slots::SHIRT_FULL.meets(Slots::PANTS_FULL));
        assert_eq!(Slots(0x78).count(), 4);
        assert_eq!(Slots(0xB00).bits().count(), 3);
    }
}
