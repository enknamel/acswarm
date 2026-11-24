//! The mule pool's shelves (docs/intent-tree.md): what a mule holds, kept apart by kind, each
//! kind on mules of its own. The kind is the server's item type, never a name; a legendary key
//! by its weenie class id.

use ac_world::item_type as kind;
use serde::{Deserialize, Serialize};

/// Every legendary key weenie, aged, durable and shattered too (ace_world `weenie` 2026-11-23).
pub(crate) const LEGENDARY_KEYS: [u32; 22] = [
    48746, 48747, 48748, 48749, 48750, 48908, 48914, 51558, 51586, 51648, 51954, 51963, 52010,
    72048, 72338, 72474, 72600, 72628, 72635, 72669, 72807, 87168,
];

/// A kind of thing the mule pool keeps on mules of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Shelf {
    Salvage,
    /// Legendary keys, every kind (the user, 2026-11-23); other keys stay with their carrier.
    Keys,
    /// Armor and clothing: what is worn.
    Armor,
    /// Melee, missile and casters.
    Weapons,
    /// Everything else a mule takes: jewelry, gems, trade goods.
    Other,
}

impl Shelf {
    /// The shelf of a thing of `item_type` (`ac_world::item_type` bits) and weenie class `wcid`.
    pub fn of(item_type: u32, wcid: u32) -> Shelf {
        let weapons = kind::MELEE_WEAPON | kind::MISSILE_WEAPON | kind::CASTER;
        if is_legendary_key(wcid) {
            Shelf::Keys
        } else if item_type & kind::TINKERING_MATERIAL != 0 {
            Shelf::Salvage
        } else if item_type & kind::KEY != 0 {
            Shelf::Keys
        } else if item_type & (kind::ARMOR | kind::CLOTHING) != 0 {
            Shelf::Armor
        } else if item_type & weapons != 0 {
            Shelf::Weapons
        } else {
            Shelf::Other
        }
    }

    /// The shelf in words, for the log.
    pub fn label(self) -> &'static str {
        match self {
            Shelf::Salvage => "salvage",
            Shelf::Keys => "keys",
            Shelf::Armor => "armor",
            Shelf::Weapons => "weapons",
            Shelf::Other => "other",
        }
    }
}

/// A legendary key of any kind: a mule's load, though a key is a tool its carrier otherwise keeps.
pub(crate) fn is_legendary_key(wcid: u32) -> bool {
    LEGENDARY_KEYS.contains(&wcid)
}
