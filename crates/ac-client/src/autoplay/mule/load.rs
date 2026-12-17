//! Loading a mule: what the character keeps and does not use goes to a mule on another account,
//! met where it stands once a mule host (`ac_plugin::mules`) has logged it in. Asked for by a run
//! to sell, first, or the pack running low; nothing tinkered, inscribed or attuned ever goes. A
//! delivery the other way: the character goes to the mule and waits while it hands things over.

use std::time::Instant;

use ac_world::item_type as kind;

use super::shelf::is_legendary_key;
use super::Doing;
use crate::giving::GIVE_REACH;
use crate::items::{NumKey, Op, Term};
use crate::profile::{Ask, LootAction, QUESTS};
use crate::Client;

/// A full salvage bag: 100 units (ACE `Salvage.cs` caps a bag at 100).
const FULL_BAG: u32 = 100;
/// The kinds that go to a mule; tools, supplies, money, keys (bar legendary ones) and scrolls stay.
const LOADED_KINDS: u32 = kind::MELEE_WEAPON
    | kind::ARMOR
    | kind::CLOTHING
    | kind::JEWELRY
    | kind::MISSILE_WEAPON
    | kind::CASTER
    | kind::GEM
    | kind::MISC
    | kind::USELESS
    | kind::CRAFT_COOKING_BASE
    | kind::CRAFT_ALCHEMY_BASE
    | kind::CRAFT_FLETCHING_BASE
    | kind::CRAFT_ALCHEMY_INTERMEDIATE
    | kind::CRAFT_FLETCHING_INTERMEDIATE
    | kind::TINKERING_MATERIAL;

/// A kind a mule holds (`LOADED_KINDS`), a legendary key, or a letter or book (Writable with no
/// spell: a scroll stays to be read).
fn is_loaded_kind(s: &crate::items::ItemStats) -> bool {
    let written = s.item_type & kind::WRITABLE != 0 && !s.is_scroll();
    s.item_type & LOADED_KINDS != 0 || is_legendary_key(s.wcid) || written
}

/// The mule being loaded: met at `place` once its host says where it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Meet {
    /// The mule's character name.
    pub name: String,
    pub place: ac_world::Place,
    /// The shelf it is loaded with (`mule_shelf_wanted`); `None` for everything, or a delivery.
    pub shelf: Option<super::Shelf>,
}

/// The loading of a mule, from the pack running low until all is given or the mule is full.
#[derive(Clone, Debug, Default)]
pub(crate) struct Muling {
    /// A mule is wanted: set when the pack ran low with something to load, until it is given.
    pub(crate) loading: bool,
    /// Where the mule its host logged in stands.
    pub(crate) meet: Option<Meet>,
    /// The last mule's packs filled with things still to load: its host picks another.
    pub(crate) mule_full: bool,
    /// A run with things to sell waits on the mule, loaded first for room for the pyreal.
    pub(crate) before_sale: bool,
    /// No mule could be had for the run waiting on one: it sells without (`is_mule_first`).
    pub(crate) missed: bool,
    /// A mule with a delivery for this character, and where it stands.
    pub(crate) fetch: Option<Meet>,
    /// As a mule: what to hand over, and to whom.
    pub(crate) deliver: Option<Delivery>,
    /// Delivered from a mule because the player asked for them: never loaded back.
    pub(crate) kept: Vec<u32>,
    /// Gives the server refused this session (attuned, no room): not asked again of this mule.
    pub(crate) refused: Vec<u32>,
    /// Picked by the player for a mule (`set_mule_asked`): loaded now, whatever the profile says.
    pub(crate) asked: Vec<u32>,
}

/// What a mule hands to one character: items by guid, only those, only to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Delivery {
    /// The receiving character's name.
    pub to: String,
    pub items: Vec<u32>,
}

impl Client {
    /// Whether a mule is wanted: true from the pack running low with something to load until it
    /// is all given; a mule host calls it every few seconds and logs a mule in while it holds.
    pub fn is_mule_wanted(&mut self) -> bool {
        // The player's own pick is loaded with mule runs off too, and let go of once given.
        let carried: Vec<u32> = self.world.inventory().map(|o| o.guid).collect();
        self.autoplay.muling.asked.retain(|g| carried.contains(g));
        let asked = !self.autoplay.muling.asked.is_empty();
        if !(self.autoplay.config.growth.mule_runs || asked) || self.autoplay.config.mule {
            self.autoplay.muling.loading = false;
            return false;
        }
        // Short of slots, or of weight as a town run counts it: salvage bags weigh 100 each, and a
        // pack of them sent him to town with 42 slots free and never called the mule. Only once a
        // counter can free no more, or a run ended still full: a trip for one bag left twelve
        // things unsold (a_pack_with_loot_to_sell_goes_to_town_before_the_mule).
        let cfg = self.autoplay.config.growth.clone();
        let sold_down =
            !cfg.town_runs || self.autoplay.growth.left_full || self.salables(&cfg).is_empty();
        let full = ((self.pack_low_on_room() || self.laden(&cfg)) && sold_down)
            || self.autoplay.muling.before_sale
            || asked;
        if !self.autoplay.muling.loading && full {
            // Only an appraisal tells a tinkered or inscribed thing: asked before the load is read.
            let unknown = self.unappraised_load();
            if !unknown.is_empty() {
                self.appraise_many(unknown);
            }
        }
        // Not while the last mule is still met: its host reads it loaded or full and lets it go
        // first, or a full one is gone back to for ever (a_mule_that_took_no_more_is_let_go_*).
        let met = self.autoplay.muling.meet.is_some();
        if !self.autoplay.muling.loading && !met && full && !self.mule_load().is_empty() {
            tracing::info!("muling: the pack is low or heavy, a mule is wanted");
            self.autoplay.muling.loading = true;
            self.autoplay.muling.mule_full = false;
            // Another mule may take what the last refused.
            self.autoplay.muling.refused.clear();
        }
        self.autoplay.muling.loading
    }

    /// Tell the character where the mule stands (`None`: logged off, or none could be had).
    pub fn set_mule_meet(&mut self, meet: Option<Meet>) {
        let m = &mut self.autoplay.muling;
        if meet.is_none() && m.meet.is_some() {
            m.loading = false;
        }
        // No mule for a run waiting on one: the run sells without it, its host stops looking.
        if meet.is_none() && m.loading && m.before_sale {
            m.loading = false;
            m.before_sale = false;
            m.missed = true;
        }
        self.autoplay.muling.meet = meet;
    }

    /// Go to a mule with a delivery for this character (`None`: all of it has come).
    pub fn set_mule_fetch(&mut self, meet: Option<Meet>) {
        self.autoplay.muling.fetch = meet;
    }

    /// Items a mule delivered, asked for by the player: none of them is loaded onto a mule again.
    pub fn set_mule_kept(&mut self, items: Vec<u32>) {
        self.autoplay.muling.kept = items;
    }

    /// The player's pick for a mule: `items` are loaded now, kept or not, tinkered or not; an
    /// empty list calls it off. Never what is worn or attuned (the server gives neither).
    pub fn set_mule_asked(&mut self, items: Vec<u32>) {
        self.autoplay.muling.asked = items;
    }

    /// What the player picked for a mule and is still carried.
    pub fn mule_asked(&self) -> &[u32] {
        &self.autoplay.muling.asked
    }

    /// As a mule: hand `delivery` over when its receiver is in reach (`None`: hand nothing).
    pub fn set_mule_delivery(&mut self, delivery: Option<Delivery>) {
        self.autoplay.muling.deliver = delivery;
    }

    /// Whether the server refused a give of `guid` this session.
    pub fn is_give_refused(&self, guid: u32) -> bool {
        self.autoplay.muling.refused.contains(&guid)
    }

    /// A mule being met: loaded, or fetched from.
    pub(crate) fn is_muling(&self) -> bool {
        let m = &self.autoplay.muling;
        (m.loading && m.meet.is_some()) || m.fetch.is_some()
    }

    /// The last mule filled before everything was given to it.
    pub fn is_mule_full(&self) -> bool {
        self.autoplay.muling.mule_full
    }

    /// What goes to a mule: what the loot profile kept, of the kinds a mule holds, and every full
    /// salvage bag; never what is worn, the best weapon of each stance, a tool or an essence, the
    /// Quests section's items, the buy list's, what a mule delivered (`set_mule_kept`), nor
    /// anything an appraisal showed tinkered, inscribed or attuned (not yet appraised: not yet).
    pub fn mule_load(&self) -> Vec<u32> {
        let stats = self.item_stats();
        let Some(profile) = self.loot_profile() else {
            return Vec::new();
        };
        let quest_items: Vec<u32> = profile
            .rules
            .iter()
            .filter(|r| r.group == QUESTS)
            .flat_map(|r| r.all.iter())
            .filter_map(|a| match a {
                Ask::Item(Term::Num(NumKey::Class, Op::Eq, v)) => Some(*v as u32),
                _ => None,
            })
            .collect();
        let bought: Vec<String> = profile
            .buy
            .iter()
            .map(|b| b.what.trim().to_lowercase())
            .collect();
        let wielder = self.wielder();
        let in_use: Vec<u32> = [
            crate::weapons::Stance::Melee,
            crate::weapons::Stance::Missile,
            crate::weapons::Stance::Magic,
        ]
        .into_iter()
        .filter_map(|s| crate::weapons::best(&stats, s, None, &wielder))
        .map(|c| c.guid)
        .collect();
        let asked = &self.autoplay.muling.asked;
        let picked = (stats.iter())
            .filter(|s| asked.contains(&s.guid) && !s.wielded)
            .filter(|s| !ac_world::pack_slot::used_by(s.wcid, s.item_type & kind::CONTAINER != 0))
            .filter(|s| s.appraised && !s.attuned)
            .map(|s| s.guid);
        let kept = stats
            .iter()
            .filter(|s| !asked.contains(&s.guid))
            .filter(|s| !s.wielded && is_loaded_kind(s))
            .filter(|s| !ac_world::pack_slot::used_by(s.wcid, s.item_type & kind::CONTAINER != 0))
            .filter(|s| s.appraised && s.tinks == 0 && !s.inscribed && !s.attuned)
            // A kit, a lockpick, a stone: what is used on something is a tool kept. Salvage is
            // used on an item too (Usable 0x80008) but is the load.
            // A legendary key is a tool too, and the user's load (2026-11-23).
            .filter(|s| {
                s.item_type & kind::TINKERING_MATERIAL != 0
                    || is_legendary_key(s.wcid)
                    || !self.is_tool(s.guid)
            })
            // An essence is a supply the summon row burns.
            .filter(|s| !crate::autoplay::summoning::is_essence(&s.name, s.max_structure))
            .filter(|s| !quest_items.contains(&s.wcid) && !in_use.contains(&s.guid))
            .filter(|s| !self.autoplay.muling.kept.contains(&s.guid))
            .filter(|s| !bought.contains(&s.name.trim().to_lowercase()))
            .filter(|s| {
                if s.item_type & kind::TINKERING_MATERIAL != 0 {
                    s.structure >= FULL_BAG
                } else {
                    self.autoplay.ledger.of(s) == Some(LootAction::Keep)
                }
            })
            .map(|s| s.guid);
        picked.chain(kept).collect()
    }

    /// The shelf a mule is wanted for now: the first with something to load the last mule did not
    /// refuse. One mule is loaded a shelf at a time, each shelf on mules of its own.
    pub fn mule_shelf_wanted(&self) -> Option<super::Shelf> {
        let refused = &self.autoplay.muling.refused;
        let objects = &self.world.objects;
        (self.mule_load().into_iter())
            .filter(|g| !refused.contains(g))
            .filter_map(|g| {
                objects
                    .get(&g)
                    .map(|o| super::Shelf::of(o.item_type, o.weenie_class_id))
            })
            .min()
    }

    /// Let the mule met go for the next shelf's (`mule_shelf_wanted`), still loading.
    pub fn next_mule_shelf(&mut self) {
        self.autoplay.muling.meet = None;
    }

    /// What goes to a mule of `shelf` (`mule_load`); with no shelf, all of it.
    fn shelf_load(&self, shelf: Option<super::Shelf>) -> Vec<u32> {
        let load = self.mule_load();
        let Some(shelf) = shelf else {
            return load;
        };
        let of = |g: &u32| {
            (self.world.objects.get(g)).map(|o| super::Shelf::of(o.item_type, o.weenie_class_id))
        };
        load.into_iter().filter(|g| of(g) == Some(shelf)).collect()
    }

    /// Whether `guid` is applied to something from the pack (a kit, a lockpick, a mana stone): ACE
    /// `Usable`'s target bits with source contained (0x8); a wand's is wielded, 0x600004 (Usable.cs:31).
    fn is_tool(&self, guid: u32) -> bool {
        self.world
            .objects
            .get(&guid)
            .is_some_and(|o| o.usable > 0xFFFF && o.usable & 0x8 != 0)
    }

    /// The muling row: loading the mule its host logged in, else fetching a delivery from one.
    pub(crate) fn autoplay_mule(&mut self, _now: Instant) -> bool {
        if self.autoplay.config.mule {
            return false;
        }
        let m = &self.autoplay.muling;
        if let Some(meet) = m.meet.clone().filter(|_| m.loading) {
            return self.load_mule(meet);
        }
        match self.autoplay.muling.fetch.clone() {
            Some(meet) => self.fetch_from_mule(meet),
            None => false,
        }
    }

    /// The muling row with autoplay off, for what the player picked (`set_mule_asked`): the press
    /// of the button is the order, so the legs and the hands go to the mule for it.
    pub(crate) fn load_mule_by_hand(&mut self, now: Instant) -> bool {
        if self.autoplay.config.enabled || self.autoplay.muling.asked.is_empty() {
            return false;
        }
        self.autoplay.running = Some("mule");
        let on = self.autoplay_mule(now);
        self.autoplay.running = None;
        on
    }

    /// To a mule with a delivery, and standing by it while it hands things over.
    fn fetch_from_mule(&mut self, meet: Meet) -> bool {
        let Some(me) = self.my_position() else {
            return false;
        };
        if self.mule_in_reach(&meet.name, me).is_some() {
            let said = format!("taking a delivery from {}", meet.name);
            self.autoplay.say(Doing::Helping, said);
            return true;
        }
        let said = format!("going to the mule {} for a delivery", meet.name);
        self.autoplay.say(Doing::Traveling, said);
        self.journey_to(meet.place, GIVE_REACH * 0.5)
    }

    /// Everything to load handed over in one run of gives; done when nothing is left, or the mule
    /// took no more.
    fn load_mule(&mut self, meet: Meet) -> bool {
        if let Some(g) = self.giving.as_ref() {
            return !g.by_hand;
        }
        let load = self.shelf_load(meet.shelf);
        let unknown: Vec<u32> = self.unappraised_load();
        if !unknown.is_empty() {
            self.appraise_many(unknown);
        }
        let Some(me) = self.my_position() else {
            return false;
        };
        if let Some(mule) = self.mule_in_reach(&meet.name, me) {
            let (held, load): (Vec<u32>, Vec<u32>) =
                load.into_iter().partition(|g| self.is_give_refused(*g));
            let held_back = held.len();
            // Its shelf given, with another still to load: its host sends that shelf's mule.
            if load.is_empty() && held_back == 0 && self.mule_shelf_wanted().is_some() {
                tracing::info!("muling: done with {}, another shelf to load", meet.name);
                return false;
            }
            if load.is_empty() {
                // Given all it would take: what the server held back stayed for want of room.
                self.autoplay.muling.mule_full = held_back > 0;
                self.autoplay.muling.loading = false;
                self.autoplay.muling.before_sale = false;
                self.autoplay.growth.left_full = false;
                tracing::info!(held_back, "muling: done with {}", meet.name);
                return false;
            }
            let n = load.len();
            if self.give_items(mule, load) {
                let said = format!("loading {n} item(s) onto {}", meet.name);
                self.autoplay.say(Doing::Helping, said);
                return true;
            }
            return false;
        }
        self.autoplay
            .say(Doing::Traveling, format!("going to the mule {}", meet.name));
        self.journey_to(meet.place, GIVE_REACH * 0.5)
    }

    /// Whether a run selling `salables` loads the mule first, for room for the pyreal (the
    /// player's rule): with mule runs on, something to load the mule takes, and a mule to be had.
    pub(crate) fn is_mule_first(&self, salables: bool) -> bool {
        let m = &self.autoplay.muling;
        salables
            && self.autoplay.config.growth.mule_runs
            && !self.autoplay.config.mule
            && !m.missed
            && self.mule_load().iter().any(|g| !m.refused.contains(g))
    }

    /// Carried things of the kinds a mule holds, kept, and not yet appraised.
    fn unappraised_load(&self) -> Vec<u32> {
        self.item_stats()
            .iter()
            .filter(|s| !s.wielded && !s.appraised)
            .filter(|s| {
                self.autoplay.muling.asked.contains(&s.guid)
                    || (is_loaded_kind(s) && self.autoplay.ledger.of(s) == Some(LootAction::Keep))
            })
            .map(|s| s.guid)
            .collect()
    }
}

#[cfg(test)]
mod tests;
