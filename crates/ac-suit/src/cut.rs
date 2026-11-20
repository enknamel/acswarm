//! The three armour reduction tools (Tailoring.cs:385-460) and every shape they reach. A cut keeps
//! spells, armour level, ratings, set and tinks; only `ValidLocations` and coverage change, to one
//! outer slot. Only loot-generated, unretained, non-society armour may be cut (Tailoring.cs:113-134,
//! 389-394).

use serde::{Deserialize, Serialize};

use crate::slots::{equip, Slots};

/// A reduction tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Cut {
    Main,
    Lower,
    Middle,
}

impl Cut {
    pub const ALL: [Cut; 3] = [Cut::Main, Cut::Lower, Cut::Middle];

    /// The tool's weenie class (Tailoring.cs:28-30).
    pub fn wcid(self) -> u32 {
        match self {
            Cut::Main => 42622,
            Cut::Lower => 44879,
            Cut::Middle => 44880,
        }
    }

    /// The tool's name in the world database.
    pub fn name(self) -> &'static str {
        match self {
            Cut::Main => "Armor Main Reduction Tool",
            Cut::Lower => "Armor Lower Reduction Tool",
            Cut::Middle => "Armor Middle Reduction Tool",
        }
    }

    /// The `ValidLocations` this tool leaves on armour with `valid`, or `None` where ACE refuses;
    /// the tests are in ACE's order, first match wins.
    pub fn apply(self, valid: u32) -> Option<u32> {
        let has = |bit: u32| valid & bit == bit;
        match self {
            Cut::Main => [
                equip::CHEST_ARMOR,
                equip::UPPER_ARM_ARMOR,
                equip::ABDOMEN_ARMOR,
            ]
            .into_iter()
            .find(|&bit| has(bit)),
            Cut::Lower => {
                if has(equip::CHEST_ARMOR) {
                    None
                } else if has(equip::UPPER_ARM_ARMOR) {
                    Some(equip::LOWER_ARM_ARMOR)
                } else if has(equip::UPPER_LEG_ARMOR) {
                    Some(equip::LOWER_LEG_ARMOR)
                } else if has(equip::LOWER_LEG_ARMOR | equip::FOOT_WEAR) {
                    Some(equip::FOOT_WEAR)
                } else {
                    None
                }
            }
            Cut::Middle => has(equip::UPPER_LEG_ARMOR).then_some(equip::UPPER_LEG_ARMOR),
        }
    }
}

/// The coverage a cut leaves: the one outer bit, or `Feet` (Tailoring.cs:405-447, 459).
pub fn cut_coverage(valid: u32) -> Slots {
    match valid {
        equip::CHEST_ARMOR => Slots::CHEST,
        equip::ABDOMEN_ARMOR => Slots::ABDOMEN,
        equip::UPPER_ARM_ARMOR => Slots::UPPER_ARMS,
        equip::LOWER_ARM_ARMOR => Slots::LOWER_ARMS,
        equip::UPPER_LEG_ARMOR => Slots::UPPER_LEGS,
        equip::LOWER_LEG_ARMOR => Slots::LOWER_LEGS,
        equip::FOOT_WEAR => Slots::FEET,
        _ => Slots::NONE,
    }
}

/// Every shape the tools reach from `valid`, other than `valid` itself, each with the fewest cuts
/// that reach it, in the order found.
pub fn reach_shapes(valid: u32) -> Vec<(u32, Vec<Cut>)> {
    let mut seen: Vec<(u32, Vec<Cut>)> = vec![(valid, Vec::new())];
    let mut next = 0;
    while next < seen.len() {
        let (shape, cuts) = seen[next].clone();
        next += 1;
        for cut in Cut::ALL {
            let Some(reduced) = cut.apply(shape) else {
                continue;
            };
            if seen.iter().any(|(known, _)| *known == reduced) {
                continue;
            }
            let mut path = cuts.clone();
            path.push(cut);
            seen.push((reduced, path));
        }
    }
    seen.remove(0);
    seen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reached(valid: u32) -> Vec<(Slots, Vec<Cut>)> {
        reach_shapes(valid)
            .into_iter()
            .map(|(shape, cuts)| (cut_coverage(shape), cuts))
            .collect()
    }

    #[test]
    fn anything_with_a_chest_becomes_only_chest_armour() {
        for shape in [0x1A00, 0x1E00, 0x600, 0xE00, 0xA00] {
            assert_eq!(reached(shape), vec![(Slots::CHEST, vec![Cut::Main])]);
        }
    }

    #[test]
    fn robes_reach_the_chest_or_the_upper_legs() {
        assert_eq!(
            reached(0x7F00),
            vec![
                (Slots::CHEST, vec![Cut::Main]),
                (Slots::UPPER_LEGS, vec![Cut::Middle]),
                (Slots::LOWER_LEGS, vec![Cut::Middle, Cut::Lower]),
            ]
        );
    }

    #[test]
    fn leggings_reach_each_of_their_three_slots() {
        assert_eq!(
            reached(0x6400),
            vec![
                (Slots::ABDOMEN, vec![Cut::Main]),
                (Slots::LOWER_LEGS, vec![Cut::Lower]),
                (Slots::UPPER_LEGS, vec![Cut::Middle]),
            ]
        );
        assert_eq!(
            reached(0x6000),
            vec![
                (Slots::LOWER_LEGS, vec![Cut::Lower]),
                (Slots::UPPER_LEGS, vec![Cut::Middle]),
            ]
        );
    }

    #[test]
    fn sleeves_split_and_single_pieces_move_down() {
        assert_eq!(
            reached(0x1800),
            vec![
                (Slots::UPPER_ARMS, vec![Cut::Main]),
                (Slots::LOWER_ARMS, vec![Cut::Lower]),
            ]
        );
        assert_eq!(reached(0x800), vec![(Slots::LOWER_ARMS, vec![Cut::Lower])]);
        assert_eq!(reached(0x2000), vec![(Slots::LOWER_LEGS, vec![Cut::Lower])]);
        assert_eq!(reached(0x4100), vec![(Slots::FEET, vec![Cut::Lower])]);
    }

    #[test]
    fn single_slot_pieces_with_nowhere_to_go_stay() {
        for shape in [0x400, 0x200, 0x1000, 0x4000, 0x1, 0x20, 0x100, 0x180] {
            assert!(reached(shape).is_empty(), "{shape:#x}");
        }
    }
}
