//! What to fight with: this lives in `ac_loot::weapons` now, because
//! choosing a weapon is a judgement about carried items and a loot
//! profile asks the same questions of the same records.

pub use ac_loot::weapons::*;
/// Whether an item goes in the weapon hand: a melee weapon, launcher or caster, not its ammunition.
pub(crate) fn is_hand_weapon(o: &ac_world::WorldObject) -> bool {
    use ac_world::item_type::{CASTER, MELEE_WEAPON, MISSILE_WEAPON};
    o.item_type & (MELEE_WEAPON | MISSILE_WEAPON | CASTER) != 0
        && o.valid_locations & ac_world::equip::MISSILE_AMMO == 0
}
