//! Gear into fits: its class, the wearer filter, and each way it can be worn (the original shape,
//! every cut, each location). Values are reduced to what the brief asks about.

use crate::cut::{cut_coverage, reach_shapes, Cut};
use crate::slots::{class_of, location_fits, Class, Slots};
use crate::{Brief, Excluded, Gear, SpellFacts, Wearer, ARCANE_LORE, MAX_SPELLS};

/// `PropertyInt` society ranks a society armour's first wield requirement names (WorldObject.cs:1085).
const SOCIETY_RANKS: std::ops::RangeInclusive<u32> = 287..=289;

/// One way to wear one gear.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fit {
    pub gear: usize,
    pub occ: u64,
    pub cuts: Vec<Cut>,
    /// Armour level on each outer slot covered.
    pub al: u32,
    /// `al` times the outer slots covered.
    pub armor: u32,
    /// Another character must give it.
    pub gives: bool,
    /// The brief's spell goals its own active spells meet, as bits.
    pub spells: u128,
    /// Per brief rating goal.
    pub ratings: Vec<i32>,
    pub set: u32,
    pub set_weight: u32,
}

/// Fits and what was left out.
pub(crate) struct Made {
    pub fits: Vec<Fit>,
    pub excluded: Vec<(usize, Excluded)>,
    /// Per gear: worn only on a buffed skill.
    pub needs_buffs: Vec<bool>,
    /// Per gear: its spells do not activate for the wearer.
    pub inactive: Vec<bool>,
}

/// How a wield requirement stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wield {
    Meets,
    /// Meets on buffed skill only.
    Buffed,
    Fails,
}

/// One wield requirement against the sheet, each kind as ACE checks it
/// (Player_Inventory.cs:2126-2228); a kind ACE does not check passes.
fn check_wield(wearer: &Wearer, (kind, what, difficulty): (u32, u32, u32)) -> Wield {
    let pass = |ok: bool| if ok { Wield::Meets } else { Wield::Fails };
    let skill = wearer.skills.get(&what).copied().unwrap_or_default();
    let attribute = wearer.attributes.get(&what).copied().unwrap_or((0, 0));
    let vital = wearer.vitals.get(&what).copied().unwrap_or((0, 0));
    match kind {
        1 if skill.base >= difficulty => Wield::Meets,
        1 if skill.current >= difficulty => Wield::Buffed,
        1 => Wield::Fails,
        2 => pass(skill.base >= difficulty),
        3 => pass(attribute.1 >= difficulty),
        4 => pass(attribute.0 >= difficulty),
        5 => pass(vital.1 >= difficulty),
        6 => pass(vital.0 >= difficulty),
        7 => pass(wearer.level >= difficulty),
        8 => pass(skill.training >= difficulty),
        9 => pass(wearer.ints.get(&what).copied().unwrap_or(0) >= difficulty as i32),
        10 => pass(wearer.bools.get(&what).copied().unwrap_or(false) == (difficulty != 0)),
        11 => pass(wearer.creature_type == difficulty),
        12 => pass(wearer.heritage == difficulty),
        _ => Wield::Meets,
    }
}

/// Whether the gear's magic activates for the wearer.
fn is_active(gear: &Gear, wearer: &Wearer) -> bool {
    let a = gear.activation;
    let skill = |id: u32| wearer.skills.get(&id).map_or(0, |s| s.current);
    (a.arcane_lore == 0 || skill(ARCANE_LORE) >= a.arcane_lore)
        && (a.skill == 0 || skill(a.skill) >= a.skill_level)
        && (a.heritage == 0 || a.heritage == wearer.heritage)
}

/// Why the gear is out before its shapes are looked at, if it is.
fn excluded_by_kind(gear: &Gear, class: Class, brief: &Brief) -> Option<Excluded> {
    let choices = brief.choices;
    if !gear.appraised {
        return Some(Excluded::NotAppraised);
    }
    match class {
        Class::PartialUnderclothes => Some(Excluded::PartialCoverage),
        Class::ExtremityClothing if !choices.extremity_clothing => {
            Some(Excluded::ExtremityClothing)
        }
        Class::OuterClothing if !choices.robes => Some(Excluded::Robe),
        Class::Hands if !choices.hands => Some(Excluded::Hands),
        Class::Unwearable => Some(Excluded::Unwearable),
        _ => None,
    }
}

/// Every way `gear` can be worn within `allowed`: (slots, cuts).
fn shapes(gear: &Gear, class: Class, allowed: Slots, tailoring: bool) -> Vec<(Slots, Vec<Cut>)> {
    let mut out = Vec::new();
    if gear.coverage != 0 {
        out.push((Slots(gear.coverage as u64), Vec::new()));
        let society = gear
            .wield
            .first()
            .is_some_and(|w| SOCIETY_RANKS.contains(&w.1));
        let cuttable = tailoring
            && matches!(class, Class::Armor | Class::OuterClothing)
            && gear.loot
            && !gear.retained
            && !society;
        if cuttable {
            for (shape, cuts) in reach_shapes(gear.valid_locations) {
                out.push((cut_coverage(shape), cuts));
            }
        }
    } else {
        out.extend(
            location_fits(gear.valid_locations)
                .into_iter()
                .map(|s| (s, Vec::new())),
        );
    }
    out.retain(|(slots, _)| !slots.is_empty() && allowed.has(*slots));
    out
}

/// The fits of every gear for `brief`, and why the rest are out.
pub(crate) fn make_fits(gear: &[Gear], wearer: &Wearer, facts: &SpellFacts, brief: &Brief) -> Made {
    let mut made = Made {
        fits: Vec::new(),
        excluded: Vec::new(),
        needs_buffs: vec![false; gear.len()],
        inactive: vec![false; gear.len()],
    };
    let locked = Slots(Slots::SIGILS.0 & !wearer.sigils.0);
    let allowed = Slots(brief.allowed.0 & !locked.0);
    for (index, g) in gear.iter().enumerate() {
        let class = class_of(g.coverage, g.valid_locations, g.item_type);
        let mut out = excluded_by_kind(g, class, brief);
        if out.is_none() && g.attuned && g.holder != wearer.holder {
            out = Some(Excluded::AttunedElsewhere);
        }
        if out.is_none() && g.heritage_armor != 0 && g.heritage_armor != wearer.heritage {
            out = Some(Excluded::HeritageArmor);
        }
        if out.is_none() {
            for &req in &g.wield {
                match check_wield(wearer, req) {
                    Wield::Meets => {}
                    Wield::Buffed => made.needs_buffs[index] = true,
                    Wield::Fails => {
                        out = Some(Excluded::Wield(req.0, req.1, req.2));
                        break;
                    }
                }
            }
        }
        if let Some(why) = out {
            made.excluded.push((index, why));
            continue;
        }
        let worn = shapes(g, class, allowed, brief.choices.tailoring);
        if worn.is_empty() {
            let sigil_only =
                class == Class::Aetheria && !shapes(g, class, brief.allowed, false).is_empty();
            let why = if sigil_only {
                Excluded::SigilLocked
            } else {
                Excluded::NoAllowedSlot
            };
            made.excluded.push((index, why));
            continue;
        }
        let active = is_active(g, wearer);
        made.inactive[index] = !active;
        let spells = if active {
            spell_bits(g, facts, brief)
        } else {
            0
        };
        let ratings: Vec<i32> = brief
            .ratings
            .iter()
            .map(|goal| {
                g.ratings
                    .iter()
                    .filter(|(r, _)| *r == goal.rating)
                    .map(|(_, v)| *v)
                    .sum()
            })
            .collect();
        for (slots, cuts) in worn {
            let outer = Slots(slots.0 & Slots::OUTER.0).count();
            let al = if outer > 0 { g.armor_level } else { 0 };
            made.fits.push(Fit {
                gear: index,
                occ: slots.0,
                cuts,
                al,
                armor: al * outer,
                gives: g.holder != wearer.holder,
                spells,
                ratings: ratings.clone(),
                set: g.set,
                set_weight: if g.set == 0 { 0 } else { g.set_weight.max(1) },
            });
        }
    }
    made
}

/// The brief's spell goals the gear's own spells meet, as bits.
fn spell_bits(gear: &Gear, facts: &SpellFacts, brief: &Brief) -> u128 {
    let mut bits = 0u128;
    for (at, goal) in brief.spells.iter().enumerate().take(MAX_SPELLS) {
        if gear.spells.iter().any(|&s| facts.meets_goal(s, *goal)) {
            bits |= 1 << at;
        }
    }
    bits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SkillLevel;

    #[test]
    fn wield_kinds_read_the_sheet_as_ace_does() {
        let mut w = Wearer {
            level: 150,
            ..Wearer::default()
        };
        w.skills.insert(
            6,
            SkillLevel {
                base: 200,
                current: 250,
                training: 3,
            },
        );
        assert_eq!(check_wield(&w, (7, 0, 180)), Wield::Fails);
        assert_eq!(check_wield(&w, (7, 0, 150)), Wield::Meets);
        assert_eq!(check_wield(&w, (1, 6, 240)), Wield::Buffed);
        assert_eq!(check_wield(&w, (2, 6, 240)), Wield::Fails);
        assert_eq!(check_wield(&w, (8, 6, 3)), Wield::Meets);
        assert_eq!(check_wield(&w, (9, 287, 1)), Wield::Fails);
    }

    #[test]
    fn society_and_quest_armour_is_never_cut() {
        let leggings = Gear {
            coverage: 0xB00,
            valid_locations: 0x6400,
            item_type: 2,
            loot: true,
            ..Gear::default()
        };
        assert_eq!(shapes(&leggings, Class::Armor, Slots::EVERY, true).len(), 4);
        let society = Gear {
            wield: vec![(9, 287, 1)],
            ..leggings.clone()
        };
        assert_eq!(shapes(&society, Class::Armor, Slots::EVERY, true).len(), 1);
        let quest = Gear {
            loot: false,
            ..leggings.clone()
        };
        assert_eq!(shapes(&quest, Class::Armor, Slots::EVERY, true).len(), 1);
        assert_eq!(
            shapes(&leggings, Class::Armor, Slots::EVERY, false).len(),
            1
        );
    }
}
