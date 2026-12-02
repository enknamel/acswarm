use std::time::Instant;

use crate::autoplay::{cast_problem, Doing, Survive};
use crate::Client;

/// Health left below which there is no time to be careful: the mana floor
/// gives way too, and whatever a cast can give is reached for.
const CRITICAL_HEALTH: f32 = 0.25;

/// Health fraction at or below which a heal is put back fast, not cheap (guess).
const EMERGENCY_HEALTH: f32 = 0.4;

/// A heal picked to cover a known wound has to be likely to land. Half
/// is where the school's skill equals the spell's power; under that the
/// mana is as likely to be thrown away as spent.
const RELIABLE_CAST: f32 = 0.5;

/// One self heal the character could cast this moment, weighed for what
/// it would give *this* character.
///
/// A boost restores the same however hurt it is; a transfer's gain is a
/// share of the bar it draws from, so the same Stamina to Health is
/// worth two hundred points on a full bar and nothing on an empty one.
/// The chooser cannot know that from the spell alone, so it is worked
/// out before it gets here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelfHeal {
    pub spell: u32,
    /// Health points it would restore, now.
    pub gain: u32,
    /// What the cast costs in mana.
    pub mana: u32,
    /// How likely it is to land rather than fizzle.
    pub chance: f32,
    /// Seconds from the cast to the health ([`Client::cast_seconds`]).
    pub seconds: f32,
    /// For a transfer, the vital it draws on and the fraction of that
    /// bar left afterwards. `None` for a boost, which draws on nothing.
    pub leaves: Option<(u32, f32)>,
}

impl SelfHeal {
    /// Health this cast is worth on average: what it gives, times how
    /// often it lands.
    fn worth(&self) -> f32 {
        self.gain as f32 * self.chance
    }

    /// Of `missing` health, what this cast puts back on average: the rest of its gain is spilt.
    fn fills(&self, missing: u32) -> f32 {
        self.gain.min(missing) as f32 * self.chance
    }
}

/// Which of the heals that can be cast right now to cast, for a
/// character `missing` health points with `health` of its bar left.
///
/// A scratch should not be healed with the biggest spell in the book:
/// the mana that goes into it is the mana the next real wound needs.
/// So the cheapest heal that covers what is actually missing wins, and
/// only when nothing covers it does the biggest go out. In an
/// emergency the mana stops counting ([`emergency_heal`]); under attack, [`top_off_heal`].
fn choose_heal(heals: &[SelfHeal], missing: u32, health: f32, cfg: &Survive) -> Option<u32> {
    if health <= EMERGENCY_HEALTH {
        return emergency_heal(heals, missing, health, cfg).map(|h| h.spell);
    }
    let pool = sparing_heals(heals, cfg);
    pool.iter()
        .copied()
        .filter(|h| h.chance >= RELIABLE_CAST && h.worth() >= missing as f32)
        // Cheapest in mana, then the smallest of the ones that cover:
        // the rest of the heal is spilt on a full bar.
        .min_by_key(|h| (h.mana, h.gain, h.spell))
        .or_else(|| biggest_heal(&pool))
        .map(|h| h.spell)
}

/// Under attack, outside an emergency: the biggest heal, topping the bar off. The cheapest that
/// covers the wound lands under the heal line again with hits still coming, and nothing is cast back.
fn top_off_heal(heals: &[SelfHeal], cfg: &Survive) -> Option<u32> {
    biggest_heal(&sparing_heals(heals, cfg)).map(|h| h.spell)
}

/// The heals that leave the bar they draw on over its slider; all of them when none does.
/// A transfer that empties its bar is a trade, not a heal: the next heal's mana, the fight's stamina.
fn sparing_heals<'a>(heals: &'a [SelfHeal], cfg: &Survive) -> Vec<&'a SelfHeal> {
    use ac_world::vitals::vital;
    let floor = |v: u32| match v {
        vital::STAMINA => cfg.stamina_below,
        vital::MANA => cfg.mana_below,
        _ => 0.0,
    };
    let sparing: Vec<&SelfHeal> = heals
        .iter()
        .filter(|h| h.leaves.is_none_or(|(v, left)| left >= floor(v)))
        .collect();
    if sparing.is_empty() {
        heals.iter().collect()
    } else {
        sparing
    }
}

/// The heal that puts most of `missing` back on average, then the quickest, then the cheapest:
/// the lowest level that closes the wound, else the biggest however slow.
fn emergency_heal<'a>(
    heals: &'a [SelfHeal],
    missing: u32,
    health: f32,
    cfg: &Survive,
) -> Option<&'a SelfHeal> {
    use ac_world::vitals::vital;
    // The stamina floor gives way: a caster's stamina is a reserve of health, and a full bar
    // poured in beats any Heal Self. Mana's holds until critical, the next heal is cast with it.
    // No rate of incoming damage is kept, so a slower cast's extra hits are not counted.
    let spares_mana = |h: &&SelfHeal| {
        health <= CRITICAL_HEALTH
            || h.leaves
                .is_none_or(|(v, left)| v != vital::MANA || left >= cfg.mana_below)
    };
    let sparing: Vec<&SelfHeal> = heals.iter().filter(spares_mana).collect();
    let pool: Vec<&SelfHeal> = if sparing.is_empty() {
        heals.iter().collect()
    } else {
        sparing
    };
    pool.into_iter().max_by(|a, b| {
        a.fills(missing)
            .total_cmp(&b.fills(missing))
            .then(b.seconds.total_cmp(&a.seconds))
            .then(b.mana.cmp(&a.mana))
            .then(b.spell.cmp(&a.spell))
    })
}

/// The most health there is to be had from a single cast; ties to the
/// cheaper spell.
fn biggest_heal<'a>(pool: &[&'a SelfHeal]) -> Option<&'a SelfHeal> {
    pool.iter().copied().max_by(|a, b| {
        a.worth()
            .total_cmp(&b.worth())
            .then(b.mana.cmp(&a.mana))
            .then(b.spell.cmp(&a.spell))
    })
}

/// Whether a spell puts health back: a health boost (Harm Self is a
/// boost below zero and is not one) or a transfer into health.
fn restores_health(spell: u32) -> bool {
    use ac_world::vitals::vital;
    ac_world::vitals::boost(spell).is_some_and(|b| b.vital == vital::HEALTH && b.restores())
        || ac_world::vitals::transfer(spell).is_some_and(|t| t.to == vital::HEALTH)
}

/// Where a vital's current and maximum sit on the stats block: health
/// 0, stamina 1, mana 2.
fn vital_slot(vital: u32) -> usize {
    match vital {
        ac_world::vitals::vital::STAMINA => 1,
        ac_world::vitals::vital::MANA => 2,
        _ => 0,
    }
}

impl Client {
    /// Health as a fraction of its maximum, 1.0 when unknown.
    pub fn health_fraction(&self) -> f32 {
        let stats = &self.world.stats;
        let max = stats.vital_max_current(0);
        if max == 0 {
            return 1.0;
        }
        stats.vitals[0].current as f32 / max as f32
    }

    /// The known boost of a vital castable right now that gives the most on average, its roll
    /// times its chance to land (Robustification fizzling nine casts in ten loses to Revitalize Self
    /// IV), whatever it is called: the table says Adja's Intervention heals where a name would not.
    fn best_boost(&self, vital: u32) -> Option<u32> {
        let table = self.assets.spell_table().ok()?;
        ac_world::vitals::boosts_of(vital)
            .into_iter()
            .filter(|b| self.world.stats.spells.contains(&b.spell))
            .filter(|b| table.get(b.spell).is_some_and(|s| s.is_self_targeted()))
            .filter(|b| {
                matches!(
                    self.can_cast_well(b.spell),
                    crate::magic::CastCheck::Ok | crate::magic::CastCheck::NoCaster
                )
            })
            .max_by(|a, b| {
                let gives = |x: &ac_world::vitals::Boost| {
                    (x.low + x.high) as f32 / 2.0 * self.cast_chance(x.spell)
                };
                gives(a).total_cmp(&gives(b))
            })
            .map(|b| b.spell)
    }

    /// The known self transfer from one vital into another castable right now that moves the most
    /// on average: its share less its loss, times its chance to land.
    fn best_transfer(&self, from: u32, to: u32) -> Option<u32> {
        let table = self.assets.spell_table().ok()?;
        ac_world::vitals::transfers_between(from, to)
            .into_iter()
            .filter(|t| self.world.stats.spells.contains(&t.spell))
            .filter(|t| table.get(t.spell).is_some_and(|s| s.is_self_targeted()))
            .filter(|t| {
                matches!(
                    self.can_cast_well(t.spell),
                    crate::magic::CastCheck::Ok | crate::magic::CastCheck::NoCaster
                )
            })
            .max_by(|a, b| {
                let moves = |x: &ac_world::vitals::Transfer| {
                    x.proportion * (1.0 - x.loss) * self.cast_chance(x.spell)
                };
                moves(a).total_cmp(&moves(b))
            })
            .map(|t| t.spell)
    }

    /// Every self heal the character could cast this moment, each
    /// weighed for what it would give it now (see [`SelfHeal`]).
    ///
    /// A mage has more ways out of an emergency than Heal Self, and
    /// they are not the same size. Heal Self restores a fixed number of
    /// points however hurt it is; Stamina to Health takes half the
    /// stamina bar, which on a character with a full bar is far more,
    /// and is why a caster in trouble reaches for it rather than a kit.
    /// Which is worth more depends on the moment, so all of them are
    /// worked out and [`choose_heal`] picks between them.
    fn self_heals(&self) -> Vec<SelfHeal> {
        use ac_world::vitals::vital;
        let mut out: Vec<SelfHeal> = ac_world::vitals::boosts_of(vital::HEALTH)
            .into_iter()
            .filter_map(|b| self.self_heal(b.spell, ((b.low + b.high) / 2).max(0) as u32, None))
            .collect();
        // Both transfers into health, not only the stamina one: a mage
        // out of stamina with mana to spare has Mana to Health, and a
        // character that never looked at it stood there and died.
        for from in [vital::STAMINA, vital::MANA] {
            let have = self.world.stats.vitals[vital_slot(from)].current;
            for t in ac_world::vitals::transfers_between(from, vital::HEALTH) {
                if let Some(h) = self.self_heal(t.spell, t.gain(have), Some((from, t.drain(have))))
                {
                    out.push(h);
                }
            }
        }
        out
    }

    /// The strongest heal it knows to cast on another that `usable` allows: by what it restores
    /// and its power, never its name (Heal Other VII is named apart).
    pub(crate) fn heal_other_spell(&self, usable: impl Fn(u32) -> bool) -> Option<u32> {
        use ac_world::vitals::vital;
        let table = self.assets.spell_table().ok()?;
        let at_another = |id: u32| {
            table
                .get(id)
                .is_some_and(|s| !s.is_self_targeted() && !s.is_fellowship())
        };
        (ac_world::vitals::boosts_of(vital::HEALTH).into_iter())
            .map(|b| b.spell)
            .filter(|&id| self.world.stats.spells.contains(&id) && at_another(id) && usable(id))
            .max_by_key(|&id| table.get(id).map_or(0, |s| s.power))
    }

    /// One heal, if the character knows it, can aim it at itself, can
    /// cast it this moment and would get anything out of it. `draws` is
    /// the vital a transfer takes from and how many points it takes.
    fn self_heal(&self, spell: u32, gain: u32, draws: Option<(u32, u32)>) -> Option<SelfHeal> {
        use ac_world::vitals::vital;
        if gain == 0 || !self.world.stats.spells.contains(&spell) {
            return None;
        }
        let sp = self.spell(spell)?;
        if !sp.is_self_targeted()
            || !matches!(self.can_cast_well(spell), crate::magic::CastCheck::Ok)
        {
            return None;
        }
        let mana = self.mana_cost(&sp);
        let leaves = draws.map(|(v, taken)| {
            let slot = vital_slot(v);
            let have = self.world.stats.vitals[slot].current;
            let max = self.world.stats.vital_max_current(slot).max(1);
            // Mana to Health is paid for out of the bar it drains, so
            // the cast's own cost comes off as well; a reckoning that
            // left it out called a transfer safe that ends with nothing
            // to cast the next heal with.
            let taken = taken + if v == vital::MANA { mana } else { 0 };
            (v, have.saturating_sub(taken) as f32 / max as f32)
        });
        Some(SelfHeal {
            spell,
            gain,
            mana,
            chance: self.cast_chance(spell),
            seconds: self.cast_seconds(&sp),
            leaves,
        })
    }

    /// Why not one heal in the book can be cast, in a few words for the
    /// log. The easiest one known answers it best: the strongest
    /// usually complains only that its own components have run out,
    /// which says nothing about the rest of the book.
    fn why_no_heal(&self) -> Option<String> {
        let table = self.assets.spell_table().ok()?;
        let (spell, name) = self
            .world
            .stats
            .spells
            .iter()
            .filter(|id| restores_health(**id))
            .filter_map(|id| table.get(*id).map(|s| (*id, s)))
            .filter(|(_, s)| s.is_self_targeted())
            .min_by_key(|(_, s)| s.power)
            .map(|(id, s)| (id, s.name.clone()))?;
        Some(format!(
            "{name} {}",
            cast_problem(&self.can_cast_well(spell))
        ))
    }

    /// The self heals in the spellbook by name. Not whether each can be cast: on the first tick
    /// after login the wand and the components may not have arrived yet.
    fn self_heal_names(&self) -> Vec<String> {
        let Ok(table) = self.assets.spell_table() else {
            return Vec::new();
        };
        self.world
            .stats
            .spells
            .iter()
            .filter(|id| restores_health(**id))
            .filter_map(|id| table.get(*id))
            .filter(|s| s.is_self_targeted())
            .map(|s| s.name.clone())
            .collect()
    }

    /// Log the self heals in the book once a session, the spellbook being in no other log line.
    fn log_self_heals(&mut self) {
        if self.autoplay.heals_logged || self.world.stats.spells.is_empty() {
            return;
        }
        self.autoplay.heals_logged = true;
        let names = self.self_heal_names();
        let names = if names.is_empty() {
            "none".to_string()
        } else {
            names.join(", ")
        };
        tracing::info!("heal: self heals in the book: {names}");
    }

    /// Keep mana and stamina up the way a caster does: Revitalize when stamina is under its slider,
    /// the mana round ([`Self::mana_round`]) when mana is under its own. True when a spell went out.
    pub(crate) fn autoplay_vitals(&mut self, now: Instant) -> bool {
        use ac_world::vitals::vital;
        let cfg = self.autoplay.config.survive.clone();
        // Same again: the next draught or cast waits on the server
        // answering for the last, not on a clock; a step waiting on the slot has it first.
        if self.autoplay.cast_in_flight(now) || self.autoplay.is_slot_wanted(now) {
            return false;
        }
        // A top-up is a cast that can wait, and at a counter it does,
        // with the buffs (see `counter_holding_casts`). This is the
        // pass that runs every tick and casts the moment the last cast
        // lands, so a transfer thrown from the counter never left it a
        // gap to open its window in: the same failure as the buffs,
        // one reflex over.
        if self.counter_holding_casts().is_some() {
            return false;
        }
        let frac = |i: usize| {
            let max = self.world.stats.vital_max_current(i).max(1) as f32;
            self.world.stats.vitals[i].current as f32 / max
        };
        let (stamina, mana) = (frac(1), frac(2));
        // Stamina first: it is what mana is made from, and Revitalize is
        // cheap next to what a transfer of a full bar returns.
        if stamina < cfg.stamina_below {
            let boost = self
                .best_boost(vital::STAMINA)
                .filter(|s| matches!(self.can_cast_well(*s), crate::magic::CastCheck::Ok));
            if boost.is_some_and(|s| self.cast_paced(s, now)) {
                self.autoplay.last_vital = Some(now);
                let said = format!("restoring stamina at {:.0}%", stamina * 100.0);
                self.autoplay.say(Doing::Buffing, said);
                return true;
            }
        }
        if mana < cfg.mana_below {
            return self.restore_mana(now);
        }
        false
    }

    /// Cast the mana round's next spell, if it has one ([`Self::mana_round`]). True when it went out.
    pub(crate) fn restore_mana(&mut self, now: Instant) -> bool {
        let Some((spell, transfer)) = self.mana_round() else {
            return false;
        };
        if !self.cast_paced(spell, now) {
            return false;
        }
        self.autoplay.last_vital = Some(now);
        let mana = self.bars()[2] * 100.0;
        let said = if transfer {
            format!("pouring stamina into mana at {mana:.0}%")
        } else {
            format!("restoring stamina to pour into mana at {mana:.0}%")
        };
        self.autoplay.say(Doing::Buffing, said);
        true
    }

    /// The cast that gets mana back now, and whether it is the transfer: stamina into mana while
    /// stamina is at its slider, else Revitalize to pour after. `None` when neither can go.
    pub(super) fn mana_round(&self) -> Option<(u32, bool)> {
        use crate::magic::CastCheck;
        use ac_world::vitals::vital;
        let cfg = &self.autoplay.config.survive;
        let castable = |s: u32| matches!(self.can_cast_well(s), CastCheck::Ok);
        let transfer = self.best_transfer(vital::STAMINA, vital::MANA)?;
        let stamina = self.bars()[1];
        if stamina >= cfg.stamina_below && stamina > 0.0 {
            return castable(transfer).then_some((transfer, true));
        }
        let boost = self.best_boost(vital::STAMINA).filter(|s| castable(*s))?;
        Some((boost, false))
    }

    /// Seconds the mana round takes to win back a point of mana: a transfer from the stamina on hand
    /// (or its slider) and the boosts putting it back; regeneration left out. 0 with no such round.
    pub(crate) fn seconds_per_mana(&self) -> f32 {
        use ac_world::vitals::vital;
        let (Some(t), Some(b)) = (
            self.best_transfer(vital::STAMINA, vital::MANA),
            self.best_boost(vital::STAMINA),
        ) else {
            return 0.0;
        };
        let transfer = ac_world::vitals::transfers_between(vital::STAMINA, vital::MANA)
            .into_iter()
            .find(|x| x.spell == t);
        let boost = ac_world::vitals::boosts_of(vital::STAMINA)
            .into_iter()
            .find(|x| x.spell == b);
        let (Some(transfer), Some(boost), Some(ts), Some(bs)) =
            (transfer, boost, self.spell(t), self.spell(b))
        else {
            return 0.0;
        };
        let (have, most) = self.vital_now(1);
        let floor = (self.autoplay.config.survive.stamina_below * most as f32) as u32;
        let stamina = have.max(floor);
        // A try's seconds and mana, over the tries a landing takes (self casts: none resisted).
        let per_landing = |id: u32, sp: &ac_formats::spell_table::Spell| {
            let lands = self.cast_chance(id).max(0.01);
            let secs = self.cast_seconds(sp) + crate::magic::CAST_RECOVERY;
            (secs / lands, self.mana_per_try(id, sp) / lands)
        };
        let (t_secs, t_mana) = per_landing(t, &ts);
        let (b_secs, b_mana) = per_landing(b, &bs);
        let boosts =
            transfer.drain(stamina) as f32 / ((boost.low + boost.high) as f32 / 2.0).max(1.0);
        let secs = t_secs + boosts * b_secs;
        let made = transfer.gain(stamina) as f32 - t_mana - boosts * b_mana;
        if made > 0.0 {
            secs / made
        } else {
            0.0
        }
    }

    /// The health fraction heals are cast under: his setting; up out of reach to heal, what ends
    /// the retreat (`RETREAT_OVER`); a full bar for a draining use that waits on one (`pursuit::drain`).
    pub(crate) fn heal_line(&self, now: Instant) -> f32 {
        let line = self.autoplay.config.survive.heal_below;
        if self.autoplay.heal_full_until.is_some_and(|t| now < t) {
            1.0
        } else if self.autoplay.retreating {
            line.max(crate::autoplay::team::escort::RETREAT_OVER)
        } else {
            line
        }
    }

    /// Heal, and break off a losing fight. True when it acted.
    pub(crate) fn autoplay_survive(&mut self, now: Instant) -> bool {
        self.log_self_heals();
        let cfg = self.autoplay.config.survive.clone();
        let health = self.health_fraction();
        let line = self.heal_line(now);
        if health >= line || health <= 0.0 {
            return false;
        }
        // Paced by the server, not by a clock: the next heal goes out
        // as soon as the last one is answered for. A fixed interval is
        // either too slow to save a character or quick enough to have
        // the spell dropped for arriving over the last.
        if self.autoplay.cast_in_flight(now) {
            // Waiting for the next heal is not a reason to stand
            // still. Everything below this in the list -- looting,
            // walking, tidying -- carries on; it is only the fighting
            // that must not go first, and the step table sees to that by
            // scoring survive above it. Holding the tick here instead
            // left the character idle between heals.
            return false;
        }
        // A kit is quicker and cheaper than a spell -- but only to
        // someone who has trained Healing. Untrained it restores next to
        // nothing, so a caster is far better off with Heal Self, and
        // reaching for a kit only wastes the moment it takes.
        if cfg.use_kits && self.heals_with_kits() {
            if let Some(kit) = self.healing_kit() {
                let me = self.world.player_guid.unwrap_or(0);
                self.remember_journey();
                self.use_on(kit, me);
                // A kit is answered like a cast, and waited on like one.
                self.autoplay.cast_sent = Some(now);
                self.autoplay.last_heal = Some(now);
                self.autoplay
                    .say(Doing::Healing, format!("healing at {:.0}%", health * 100.0));
                return true;
            }
        }
        // Which heal is the right one is not a setting: it is this
        // moment's answer, and it changes with every point of damage.
        // A scratch takes the cheapest spell that covers it; a wound
        // that will kill takes the biggest in the book (see
        // [`choose_heal`]).
        let missing = self
            .world
            .stats
            .vital_max_current(0)
            .saturating_sub(self.world.stats.vitals[0].current);
        let heals = self.self_heals();
        let chosen = if self.under_attack() && health > EMERGENCY_HEALTH {
            top_off_heal(&heals, &cfg)
        } else {
            choose_heal(&heals, missing, health, &cfg)
        };
        if let Some(spell) = chosen {
            self.cast_paced(spell, now);
            self.autoplay.last_heal = Some(now);
            self.autoplay
                .say(Doing::Healing, format!("healing at {:.0}%", health * 100.0));
            return true;
        }
        // Hurt and unable to heal is worth saying out loud.
        if let Some(why) = self.why_no_heal() {
            self.autoplay
                .note(format!("cannot heal at {:.0}%: {why}", health * 100.0), now);
        }
        false
    }

    /// A healing kit carried, to use on the character itself.
    fn healing_kit(&self) -> Option<u32> {
        self.world
            .inventory()
            .find(|o| ac_world::usable::on_self(o.usable) && o.name.contains("Healing Kit"))
            .map(|o| o.guid)
    }

    /// Whether a healing kit is worth using: Healing has to be trained
    /// or specialised for one to restore anything much. A character
    /// without it heals with a spell instead, and does not want kits
    /// bought for it either (see `grow_needs`).
    pub fn heals_with_kits(&self) -> bool {
        use ac_world::stats::{sac, skill};
        self.world
            .stats
            .skill(skill::HEALING)
            .is_some_and(|s| s.advancement >= sac::TRAINED)
    }

    /// The maximum of a vital (0 health, 1 stamina, 2 mana).
    /// Vital `i` (0 health, 1 stamina, 2 mana) as (current, most).
    pub fn vital_now(&self, i: usize) -> (u32, u32) {
        let current = self.world.stats.vitals.get(i).map_or(0, |v| v.current);
        (current, self.vital_max_of(i))
    }

    pub(super) fn vital_max_of(&self, i: usize) -> u32 {
        self.world.stats.vital_max_current(i)
    }
}

#[cfg(test)]
mod tests;
