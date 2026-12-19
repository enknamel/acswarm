pub(crate) mod assign;
pub(crate) mod by_hand;
pub(crate) mod escort;
pub(crate) mod escorted;
pub(crate) mod fellowship;
pub(crate) mod follow;
pub(crate) mod group;
pub(crate) mod hide;
pub(crate) mod hover;
pub(crate) mod orders;
pub(crate) mod party;
pub(crate) mod quartermaster;
pub(crate) mod shuts;
pub(crate) mod turns;
pub(crate) mod view;

use std::time::{Duration, Instant};

use crate::autoplay::vitals::buffs::BUFF_EVERY;
use crate::autoplay::{Doing, Role};
use crate::Client;

impl Client {
    /// The things done for the team: land the debuffs on its target,
    /// recruit it into a fellowship, hand over what someone is short of,
    /// and heal whoever is worst hurt. True when it acted.
    pub(crate) fn autoplay_team(&mut self, now: Instant) -> bool {
        let team = self.autoplay.config.team.clone();
        if !team.enabled {
            return false;
        }
        let me = self.my_position();
        let Some(me) = me else { return false };

        if self.autoplay_fellowship(now) {
            return true;
        }

        // Loading and unloading the quartermaster comes before the rest:
        // nothing else matters while the party is changing hands.
        if self.autoplay_quartermaster(now) {
            return true;
        }

        // Hand over what a teammate is short of: that many, and only what this one can spare.
        if team.share_supplies
            && self
                .autoplay
                .last_give
                .is_none_or(|t| now.duration_since(t) > Duration::from_secs(3))
        {
            let mate = self.autoplay.team.wanting(me, 6.0).cloned();
            if let Some(mate) = mate {
                for (want, short) in &mate.short_of {
                    if let Some((item, name, n)) = self.spare_for(want, *short) {
                        self.give(mate.guid, item, Some(n));
                        self.autoplay.last_give = Some(now);
                        self.autoplay.say(
                            Doing::Helping,
                            format!("giving {n} {name} to {}", mate.name),
                        );
                        return true;
                    }
                }
            }
        }

        // A healer looks after the others before it fights, and an escort its squad.
        if team.role.heals_mates() {
            let hurt = self
                .autoplay
                .team
                .worst_hurt()
                .filter(|m| m.health < self.autoplay.config.survive.heal_below)
                .cloned();
            if let Some(hurt) = hurt {
                let spell = self.heal_other_spell(|s| {
                    matches!(self.can_cast_well(s), crate::magic::CastCheck::Ok)
                });
                if let Some(spell) = spell {
                    // Paced as every autoplay cast: one sent over another is turned away busy.
                    if self.autoplay.cast_in_flight(now) {
                        self.autoplay
                            .say(Doing::Healing, format!("healing {}", hurt.name));
                        return true;
                    }
                    self.select(Some(hurt.guid));
                    if self.cast_paced(spell, now) {
                        self.autoplay.last_heal = Some(now);
                        self.autoplay
                            .say(Doing::Healing, format!("healing {}", hurt.name));
                        return true;
                    }
                }
            }
        }

        // An escort keeps its squad's protections up (rule 4).
        if team.role == Role::Escort && self.autoplay_buff_squad(now) {
            return true;
        }

        // A debuffer softens the team's target before the others hit it.
        if team.role == Role::Debuffer && !team.debuffs.is_empty() {
            if self
                .autoplay
                .last_debuff
                .is_some_and(|t| now.duration_since(t) < BUFF_EVERY)
                || self.autoplay.cast_in_flight(now)
            {
                return false;
            }
            let target = self.autoplay.team.target().or_else(|| {
                self.attack_target
                    .map(|t| (t, self.last_target_name.clone()))
            });
            if let Some((guid, name)) = target {
                // Not one it is walking past on its way somewhere, any more
                // than the fight would be (see `joins_the_team_on`).
                let underground = self.underground();
                let fight = &self.autoplay.config.fight;
                if self.joins_the_team_on(guid, fight) && !self.autoplay.debuffed.contains(&guid) {
                    // A debuff is an attack, waking the creature onto the caster (ACE
                    // Player_Magic.cs:1103, Player_Monster.cs:50): none on one avoided or outside
                    // the area, but marked, or the debuffer comes back to it every tick.
                    let barred = self.is_magic_immune(guid)
                        || self.world.objects.get(&guid).is_some_and(|o| {
                            !crate::autoplay::wanted_target(&o.name, fight)
                                || !self.area_allows(o, underground)
                        });
                    if barred {
                        self.autoplay.debuffed.push(guid);
                        return false;
                    }
                    // No debuff starts with a bar under its slider: its restore goes first.
                    if let Some(bar) = self.bar_under_slider() {
                        let said = format!("holding the debuffs on {name}: {bar} under its slider");
                        self.autoplay.note(said, now);
                        return false;
                    }
                    // The next of the list not on it by the fight's own record (`is_debuff_on`).
                    for spell_name in &team.debuffs {
                        let Some(spell) = self.spell_by_name(spell_name) else {
                            continue;
                        };
                        if self.is_debuff_on(guid, spell)
                            || !matches!(self.can_cast_well(spell), crate::magic::CastCheck::Ok)
                        {
                            continue;
                        }
                        self.select(Some(guid));
                        if !self.cast_paced(spell, now) {
                            continue;
                        }
                        self.note_debuff_sent(guid, spell);
                        self.note_debuff_due(guid, spell, now);
                        self.autoplay.last_debuff = Some(now);
                        self.autoplay
                            .say(Doing::Debuffing, format!("casting {spell_name} on {name}"));
                        // The whole list on: the rest of the team can stop waiting for us.
                        let all_on = team.debuffs.iter().all(|n| {
                            self.spell_by_name(n)
                                .is_none_or(|s| self.is_debuff_on(guid, s))
                        });
                        if all_on {
                            self.autoplay.debuffed.push(guid);
                        }
                        return true;
                    }
                }
            }
        }
        false
    }
}
