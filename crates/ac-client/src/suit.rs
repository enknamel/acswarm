//! The Suit Builder's inputs (`ac_suit`, docs/suit-builder-design.md): each snapshot's items as
//! `Gear`, a character's sheet as a `Wearer` (kept in its snapshot, so an offline character can be
//! dressed), and the spell table as `SpellFacts`.

use ac_formats::spell_table::{school, SpellTable};
use ac_suit::{Activation, Gear, Rating, SkillLevel, Slots, SpellFact, SpellFacts, Wearer};

use crate::holdings::{CharacterHoldings, HoldingRecord};
use crate::Client;

/// Item-school categories ACE casts on the wielder, not the item: attack, damage, defence,
/// speed, mana conversion and spell damage auras (Spell.cs:337-352; SpellCategory.cs).
const WEARER_ITEM_CATEGORIES: [u32; 6] = [152, 154, 156, 158, 195, 695];
/// `PropertyInt.AetheriaBitfield`: blue 1, yellow 2, red 4 (ACE.Entity/Enum/AetheriaBitfield.cs).
const AETHERIA_BITFIELD: u32 = 322;
/// `PropertyInt.HeritageGroup` and `PropertyInt.CreatureType` on the character.
const HERITAGE_GROUP: u32 = 188;
const CREATURE_TYPE: u32 = 2;

/// Who holds an item, as `Gear::holder` and `Wearer::holder` compare it: account, then character.
pub fn holder_of(account: &str, character: &str) -> String {
    format!("{}/{character}", account.to_ascii_lowercase())
}

/// What each spell and set is to the builder, from the portal's spell table.
pub fn spell_facts(table: &SpellTable) -> SpellFacts {
    let spells = table
        .spells
        .iter()
        .map(|(id, sp)| {
            let on_wearer = match sp.school {
                school::CREATURE | school::LIFE => true,
                school::ITEM => WEARER_ITEM_CATEGORIES.contains(&sp.category),
                _ => false,
            };
            let fact = SpellFact {
                category: sp.category,
                power: sp.power,
                on_wearer,
            };
            (*id, fact)
        })
        .collect();
    let sets = table
        .spell_sets
        .iter()
        .map(|(id, set)| (*id, set.tiers.clone()))
        .collect();
    SpellFacts { spells, sets }
}

/// One snapshot item as the builder sees it.
pub fn record_gear(record: &HoldingRecord, holder: &str) -> Gear {
    Gear {
        guid: record.guid,
        name: record.name.clone(),
        holder: holder.to_string(),
        item_type: record.item_type,
        valid_locations: record.valid_locations,
        coverage: record.coverage,
        spells: record.spell_ids.clone(),
        ratings: record
            .ratings
            .iter()
            .filter_map(|&(p, v)| Rating::from_property(p).map(|r| (r, v)))
            .collect(),
        armor_level: record.armor_level,
        set: record.set_id,
        set_weight: 1,
        wield: record.wield_reqs.clone(),
        activation: Activation {
            arcane_lore: record.arcane_lore,
            skill: record.skill_limit,
            skill_level: record.skill_level_limit,
            heritage: record.heritage,
        },
        heritage_armor: record.heritage_armor,
        loot: record.workmanship > 0.0,
        retained: record.retained,
        attuned: record.attuned,
        // Spell ids came with the builder's facts; an older snapshot needs a fresh appraisal.
        appraised: record.appraised && (record.spells.is_empty() || !record.spell_ids.is_empty()),
    }
}

/// Every wearable item a snapshot holds, with its holder.
pub fn snapshot_gear(holdings: &CharacterHoldings) -> Vec<Gear> {
    let holder = holder_of(&holdings.account, &holdings.character);
    holdings
        .items
        .iter()
        .filter(|r| r.valid_locations != 0)
        .map(|r| record_gear(r, &holder))
        .collect()
}

impl Client {
    /// This character's sheet for the Suit Builder: level, heritage, skills base and buffed,
    /// attributes, vitals, properties and the sigils unlocked. `None` before it is in the world.
    pub fn suit_wearer(&self) -> Option<Wearer> {
        let stats = &self.world.stats;
        if stats.name.is_empty() {
            return None;
        }
        let table = self.assets.skill_table().ok();
        let skills = stats
            .skills
            .iter()
            .map(|sk| {
                let base = table.as_ref().and_then(|t| t.get(sk.id));
                let level = SkillLevel {
                    base: stats.skill_value(sk, base),
                    current: stats.skill_current(sk, base),
                    training: sk.advancement,
                };
                (sk.id, level)
            })
            .collect();
        let attributes = stats
            .attributes
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let id = i as u32 + 1;
                (id, (a.value(), stats.attribute_current(id)))
            })
            .collect();
        // Vital ids are PropertyAttribute2nd maxima: health 1, stamina 3, mana 5.
        let vitals = (0..3)
            .map(|i| {
                (
                    i as u32 * 2 + 1,
                    (stats.vital_max(i), stats.vital_max_current(i)),
                )
            })
            .collect();
        let int = |k: u32| stats.int_prop(k).unwrap_or(0).max(0) as u32;
        let aetheria = int(AETHERIA_BITFIELD);
        let sigils = [Slots::SIGIL_BLUE, Slots::SIGIL_YELLOW, Slots::SIGIL_RED]
            .into_iter()
            .enumerate()
            .filter(|(bit, _)| aetheria & (1 << bit) != 0)
            .fold(Slots::NONE, |all, (_, slot)| all.union(slot));
        Some(Wearer {
            holder: holder_of(&self.config.account, &stats.name),
            level: stats.level.max(0) as u32,
            heritage: int(HERITAGE_GROUP),
            creature_type: int(CREATURE_TYPE),
            skills,
            attributes,
            vitals,
            ints: stats.ints.iter().copied().collect(),
            bools: stats.bools.iter().copied().collect(),
            sigils,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_becomes_gear_with_its_holder() {
        let record = HoldingRecord {
            guid: 7,
            name: "Leggings".into(),
            item_type: 2,
            valid_locations: 0x6400,
            coverage: 0xB00,
            workmanship: 7.0,
            appraised: true,
            armor_level: 600,
            spells: vec!["Legendary Strength".into()],
            spell_ids: vec![6107],
            ratings: vec![(374, 2), (999, 1)],
            set_id: 14,
            ..HoldingRecord::default()
        };
        let gear = record_gear(&record, &holder_of("Acct", "Bryn"));
        assert_eq!(gear.holder, "acct/Bryn");
        assert!(gear.loot && gear.appraised);
        assert_eq!(gear.ratings, vec![(Rating::CritDamage, 2)]);
        assert_eq!((gear.coverage, gear.set, gear.set_weight), (0xB00, 14, 1));
    }

    #[test]
    fn an_old_snapshot_with_spell_names_only_waits_for_an_appraisal() {
        let record = HoldingRecord {
            appraised: true,
            spells: vec!["Legendary Strength".into()],
            ..HoldingRecord::default()
        };
        assert!(!record_gear(&record, "a/b").appraised);
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn cantrip_tiers_share_a_family_in_the_spell_table() {
        let assets = crate::testkit::game_data();
        let facts = spell_facts(&assets.spell_table().unwrap());
        let of = |id: u32| facts.spells[&id];
        // Minor, Major, Epic and Legendary Strength.
        let ladder: Vec<(u32, u32)> = [2583, 2576, 3965, 6107]
            .into_iter()
            .map(|id| (of(id).category, of(id).power))
            .collect();
        assert_eq!(ladder, vec![(261, 5), (261, 15), (261, 25), (261, 35)]);
        assert!(of(6107).on_wearer);
        // Blood Thirst and Spirit Thirst are one family.
        assert_eq!(of(6089).category, of(6098).category);
        assert!(facts.sets.len() > 100, "{} sets", facts.sets.len());
    }

    #[test]
    fn an_old_snapshot_file_still_loads() {
        let json = r#"{"guid":5,"name":"Ring","valid_locations":786432,"appraised":true}"#;
        let record: HoldingRecord = serde_json::from_str(json).unwrap();
        assert_eq!((record.coverage, record.spell_ids.len()), (0, 0));
        let holdings: CharacterHoldings =
            serde_json::from_str(r#"{"account":"a","character":"b","items":[]}"#).unwrap();
        assert!(holdings.sheet.is_none());
    }
}
