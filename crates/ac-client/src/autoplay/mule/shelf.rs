//! The mule pool's shelves (docs/intent-tree.md): what a mule holds, kept apart by kind, each
//! kind on mules of its own. The kind is the server's item type, never a name.

use ac_world::item_type as kind;
use serde::{Deserialize, Serialize};

/// A kind of thing the mule pool keeps on mules of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Shelf {
    Salvage,
    Keys,
    /// Armor and clothing: what is worn.
    Armor,
    /// Melee, missile and casters.
    Weapons,
    /// Everything else a mule takes: jewelry, gems, trade goods.
    Other,
}

impl Shelf {
    /// The shelf of a thing of `item_type` (`ac_world::item_type` bits).
    pub fn of(item_type: u32) -> Shelf {
        let weapons = kind::MELEE_WEAPON | kind::MISSILE_WEAPON | kind::CASTER;
        if item_type & kind::TINKERING_MATERIAL != 0 {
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
