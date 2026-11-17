use std::time::{Duration, Instant};

use crate::autoplay::hands::weapon::change_of_hands_waits;
use crate::autoplay::{cast_problem, Buffs, Doing};
use crate::{Client, Stance};

/// Least time between two casts of the same buff.
pub(crate) const BUFF_EVERY: Duration = Duration::from_millis(1500);
/// What one buff costs in seconds, wind-up to recoil: 3.4 s live for a level VI (Acid Bane III
/// sent 23.23, landed 25.91, its UseDone a second on), rounded up.
const CAST_EACH: f32 = 4.0;

/// How near to running out a buff must be, in seconds, before this pass
/// will put it back.
///
/// The quiet pass tops up anything within the wide `top_up_within`. The
/// urgent one runs as a reflex, ahead of loot and ahead of the fight,
/// and puts back whatever is under `never_below` -- but it ignored
/// `out_of_combat_only` outright, which is the player saying the buff
/// pass must keep its hands off mid-fight. A buff with a minute still
/// on it was enough to put the sword away and reach for a wand in the
/// middle of a swing.
///
/// What that setting is protecting is the weapon, so that is what this
/// asks about. With a wand already in hand (`wand_in_hand`) a recast
/// costs a cast and nothing else, and `never_below` holds as it always
/// did: a protection going down in the middle of a fight is how a
/// character dies, and waiting for the buff to lapse before putting it
/// back is exactly the window `never_below` exists to close. It is only
/// when the recast would cost the character its weapon that an engaged
/// character with the setting on waits for a buff to actually lapse --
/// nought seconds left, which is what a buff that is not up at all
/// reads as -- and the rest wait for the fight to end.
fn buff_within(cfg: &Buffs, urgent: bool, fighting: bool, wand_in_hand: bool) -> f32 {
    if !urgent {
        return cfg.top_up_within;
    }
    if fighting && cfg.out_of_combat_only && !wand_in_hand {
        return 0.0;
    }
    cfg.never_below
}

/// The urgent window `base` widened to take in a queue: sorted by seconds left, the `k`th buff
/// due within `base + k` casts ([`CAST_EACH`]) means the first `k` must start now to all fit.
fn widened(base: f32, lefts: &[f32]) -> f32 {
    if base <= 0.0 {
        return base;
    }
    let mut sorted = lefts.to_vec();
    sorted.sort_by(f32::total_cmp);
    let queued = (1..=sorted.len())
        .filter(|&k| sorted[k - 1] <= base + k as f32 * CAST_EACH)
        .max()
        .unwrap_or(0);
    base + queued as f32 * CAST_EACH
}

/// Longest a journey waits for a buff that is down, seconds: one that never takes must not hold it forever.
const BUFFED_TO_LEAVE: Duration = Duration::from_secs(300);

/// How often each buff pass, urgent and top-up, and the rearm work out what is due.
pub(crate) const BUFF_CHECK_EVERY: Duration = Duration::from_millis(1000);

/// How often the worn pieces are appraised for the enchantments on them.
const ARMOUR_LOOKS: Duration = Duration::from_secs(300);
/// How long the answers to those appraisals are waited for before an item buff counts as due.
const ARMOUR_ANSWERS: Duration = Duration::from_secs(3);
/// The bit ACE sets on a spell book entry that is an enchantment on the item (AppraiseInfo.cs:21).
const ENCHANTMENT_BIT: u32 = 0x8000_0000;
/// An item buff unanswered this long is taken for one that never landed, and cast again.
const ITEM_BUFF_ANSWER: Duration = Duration::from_secs(10);
/// WeenieError YourSpellFizzled: sent ahead of the cast's plain UseDone (Player_Magic.cs:916-918).
const SPELL_FIZZLED: u32 = 0x0402;

impl Client {
    /// Mana points a buff leaves untouched: `keep_mana` for a top-up or a cast in a fight (`whole`),
    /// half of it for an urgent recast out of one.
    pub(crate) fn buff_reserve(&self, whole: bool) -> f32 {
        let keep = self.autoplay.config.buffs.keep_mana * if whole { 1.0 } else { 0.5 };
        self.vital_max_of(2) as f32 * keep
    }

    /// Why buff `spell` would not start now, if it would not: a bar under its slider (its restore
    /// goes first), or the mana [`Self::buff_reserve`] keeps back for healing and fighting.
    pub(crate) fn buff_held_back(&self, spell: u32, whole: bool) -> Option<String> {
        if let Some(bar) = self.bar_under_slider() {
            return Some(format!("{bar} under its slider"));
        }
        let cost = self
            .assets
            .spell_table()
            .ok()
            .and_then(|t| t.get(spell).map(|s| self.mana_cost(s)))
            .unwrap_or(0) as f32;
        let have = self.world.stats.vitals[2].current as f32;
        (have - cost < self.buff_reserve(whole)).then(|| "mana kept back".to_string())
    }

    /// Seconds left on the enchantment of a spell family, if any is up.
    fn buff_left(&self, spell: u32) -> Option<f32> {
        let table = self.assets.spell_table().ok();
        let sp = table.as_ref().and_then(|t| t.get(spell));
        match sp {
            Some(sp) => self.category_left(sp.category, sp.power),
            None => self.spell_left(spell),
        }
    }

    /// Seconds left on this exact spell: `None` when it is not up,
    /// infinity when it never runs out.
    fn spell_left(&self, spell: u32) -> Option<f32> {
        self.longest_left(|e| e.spell_id as u32 == spell)
    }

    /// Seconds left on any enchantment of this category at least as
    /// strong as `power`: Strength Self VI already up means Strength
    /// Self IV is not wanted, and the other way round it is.
    fn category_left(&self, category: u32, power: u32) -> Option<f32> {
        self.longest_left(|e| e.category as u32 == category && e.power >= power)
    }

    /// The longest any enchantment passing `keep` has left. A quest or
    /// item enchantment with no end has a duration below zero and is
    /// worth infinity here: treating it as run out had a character
    /// recasting a permanent buff every two seconds. Without the
    /// server's clock nothing can be said, and nothing is due.
    fn longest_left(&self, keep: impl Fn(&ac_world::stats::Enchantment) -> bool) -> Option<f32> {
        let now = self.session.server_time()?;
        self.world
            .stats
            .enchantments
            .iter()
            .filter(|e| keep(e))
            .map(|e| match e.remaining(now) {
                Some(left) => left as f32,
                None => f32::INFINITY,
            })
            .fold(None, |acc: Option<f32>, left| {
                Some(acc.map_or(left, |a| a.max(left)))
            })
    }

    /// Seconds left on an enchantment of `category` at `power` or more on an item: from when we
    /// cast it and how long the spell lasts. An appraisal lists an item's enchantments with no time
    /// left on them (AppraiseInfo.cs:494-502), so one put on before this session is due; only a
    /// stronger one listed keeps a weaker cast off, which it would "surpass" for nothing.
    fn item_buff_left(&self, item: u32, category: u32, power: u32, now: Instant) -> Option<f32> {
        let cast = self
            .autoplay
            .item_buffs
            .iter()
            .filter(|(g, c, _, _, over)| {
                *g == item && *c == category && self.is_worn_under(*g, over)
            })
            .map(|(_, _, when, lasts, _)| lasts - now.duration_since(*when).as_secs_f32())
            .fold(None, |acc: Option<f32>, left| {
                Some(acc.map_or(left, |a| a.max(left)))
            });
        if cast.is_some() {
            return cast;
        }
        // Cast and not yet answered: neither up nor due until the server says which.
        let awaited = self
            .autoplay
            .item_buff_sent
            .is_some_and(|(g, c, when, _, _)| {
                g == item && c == category && now.duration_since(when) < ITEM_BUFF_ANSWER
            });
        if awaited {
            return Some(f32::INFINITY);
        }
        // The answers to a look just sent are still on their way: nothing is due until they land.
        (self.is_armour_answering(now) || self.is_worn_above(category, power))
            .then_some(f32::INFINITY)
    }

    /// Whether the answers to the last look at the worn pieces are still on their way.
    fn is_armour_answering(&self, now: Instant) -> bool {
        self.autoplay
            .armour_looked
            .is_some_and(|t| now.duration_since(t) < ARMOUR_ANSWERS)
    }

    /// Whether a buff cast at `item` over the pieces `over` covers every piece worn now: one cast
    /// at the character lands on each piece worn then, and a piece put on after has none.
    fn is_worn_under(&self, item: u32, over: &[u32]) -> bool {
        self.world.player_guid != Some(item) || self.worn_pieces().iter().all(|p| over.contains(p))
    }

    /// The pieces worn that item buffs cast at the character land on: its armour and clothing
    /// (`inventory()` is the packs only).
    fn worn_pieces(&self) -> Vec<u32> {
        let kinds = ac_world::item_type::ARMOR | ac_world::item_type::CLOTHING;
        self.world
            .wielded()
            .filter(|o| o.item_type & kinds != 0)
            .map(|o| o.guid)
            .collect()
    }

    /// The server's answer `err` to the last cast: an item buff is up from when it was cast only
    /// if it ended unrefused (too busy just after login is 0x1D) and unfizzled; else it is due.
    pub(crate) fn hear_buff_answer(&mut self, err: u32) {
        let Some((g, category, when, lasts, fizzled)) = self.autoplay.item_buff_sent.take() else {
            return;
        };
        self.autoplay
            .item_buffs
            .retain(|(i, c, _, _, _)| !(*i == g && *c == category));
        if err == 0 && !fizzled {
            let over = if self.world.player_guid == Some(g) {
                self.worn_pieces()
            } else {
                Vec::new()
            };
            self.autoplay
                .item_buffs
                .push((g, category, when, lasts, over));
        } else {
            tracing::info!(
                "buff: the item buff (category {category}) did not land ({}); due again",
                if fizzled {
                    "fizzled".to_string()
                } else {
                    format!("error {err:#x}")
                }
            );
        }
    }

    /// A weenie error `code`: a fizzle marks the item buff in the air as not landed.
    pub(crate) fn hear_buff_error(&mut self, code: u32) {
        if code == SPELL_FIZZLED {
            if let Some(sent) = self.autoplay.item_buff_sent.as_mut() {
                sent.4 = true;
            }
        }
    }

    /// Whether an appraisal of a worn piece lists an enchantment of `category` above `power`:
    /// ACE puts each one on an item in its spell book with the top bit set (AppraiseInfo.cs:494-502).
    fn is_worn_above(&self, category: u32, power: u32) -> bool {
        let Ok(table) = self.assets.spell_table() else {
            return false;
        };
        self.worn_pieces().iter().any(|g| {
            self.appraisals.get(g).is_some_and(|a| {
                a.spells
                    .iter()
                    .filter(|id| *id & ENCHANTMENT_BIT != 0)
                    .filter_map(|id| table.get(*id & !ENCHANTMENT_BIT))
                    .any(|sp| sp.category == category && sp.power > power)
            })
        })
    }

    /// Appraise the worn pieces, for the enchantments on them, every [`ARMOUR_LOOKS`]: a stronger
    /// one put on before is known only so, and a weaker cast under it is "surpassed" for nothing.
    fn look_at_armour(&mut self, now: Instant) {
        if self
            .autoplay
            .armour_looked
            .is_some_and(|t| now.duration_since(t) < ARMOUR_LOOKS)
        {
            return;
        }
        let pieces = self.worn_pieces();
        if pieces.is_empty() {
            return;
        }
        self.autoplay.armour_looked = Some(now);
        for g in pieces {
            self.appraise(g);
        }
    }

    /// The buffs this character should be wearing right now, worked out
    /// from what it is (see `crate::buffs::wanted`).
    pub fn wanted_buffs(&self) -> Vec<crate::buffs::Want> {
        // With the components and mana to try: a wand not yet in hand
        // is the one lack that does not count, since wielding one is
        // the first thing done. The pack is counted once, not per spell.
        let carried = self.components();
        self.wanted_buffs_if(|id| {
            matches!(
                self.can_cast_well_from(id, Some(&carried)),
                crate::magic::CastCheck::Ok | crate::magic::CastCheck::NoCaster
            )
        })
    }

    /// The same, with `ready` saying which spells may be counted on
    /// besides being likely enough to land. The buffing asks for what
    /// can be cast this moment; the restock list asks for what would
    /// be cast once the pack were filled (`growth::spells_cast`), which
    /// is a different question with the same answer otherwise.
    pub(crate) fn wanted_buffs_if(&self, ready: impl Fn(u32) -> bool) -> Vec<crate::buffs::Want> {
        let Ok(table) = self.assets.spell_table() else {
            return Vec::new();
        };
        let trained = crate::buffs::trained_skills(&self.world.stats.skills);
        let least = self.autoplay.config.buffs.least_chance;
        // Likely enough to land, and ready by the caller's measure.
        let usable = |id: u32| self.cast_chance(id) >= least && ready(id);
        // Anything the armour spells could harden: armour, clothing or
        // a shield, since a cast at ourselves lands on all of it.
        let wears_armour = self.world.wielded().any(|o| {
            o.item_type & (ac_world::item_type::ARMOR | ac_world::item_type::CLOTHING) != 0
                || o.valid_locations & ac_world::equip::SHIELD != 0
        });
        // The weapon in hand decides which weapon skill is worth a buff.
        let weapon_skill = match self.combat_stance() {
            Stance::Magic => Some(0),
            _ => self
                .world
                .wielded()
                .find(|o| {
                    o.item_type
                        & (ac_world::item_type::MELEE_WEAPON | ac_world::item_type::MISSILE_WEAPON)
                        != 0
                })
                .and_then(|o| self.stats_of(o.guid))
                .map(|i| i.weapon_skill_id)
                .filter(|id| *id != 0),
        };
        let me = crate::buffs::Character {
            known: &self.world.stats.spells,
            trained: &trained,
            stance: self.combat_stance(),
            guid: self.world.player_guid.unwrap_or(0),
            wears_armour,
            usable: &usable,
            weapon_skill,
        };
        crate::buffs::wanted(&table, &me)
    }

    /// Whether a target is being fought, by weapon or by spell: a fight, to the buff passes.
    fn has_target(&self) -> bool {
        self.attack_target.is_some() || self.autoplay.casting_at.is_some()
    }

    /// `buff_within` for this moment, the fight and the hands read as the passes read them.
    fn buff_within_now(&self, urgent: bool) -> f32 {
        let wand_in_hand = self.combat_stance() == Stance::Magic;
        buff_within(
            &self.autoplay.config.buffs,
            urgent,
            self.has_target(),
            wand_in_hand,
        )
    }

    /// Whether the urgent pass would put a buff back now, by its own `buff_within` and
    /// [`Self::buff_held_back`]: a weapon put down for one waits on nothing that pass would leave down.
    pub(crate) fn has_urgent_buff_due(&self, now: Instant) -> bool {
        let wants = self.auto_buffs();
        let within = self.queue_window(self.buff_within_now(true), &wants, now);
        let due = self.due_buff_among(&wants, within, now);
        due.is_some_and(|(spell, ..)| self.buff_held_back(spell, self.in_a_fight()).is_none())
    }

    /// Whether an item is on its way to the character: a fetch's act or a giver's answer is
    /// awaited. A top-up then waits, so the character is not busy as it comes.
    fn is_expecting_item(&self) -> bool {
        self.quest_asked.is_some()
            || self
                .autoplay
                .growth
                .fetching
                .as_ref()
                .is_some_and(|f| f.is_bringing())
    }

    /// The window `base`, widened so that the buffs coming due together all go back up before the
    /// first of them lapses, in a fight too: a buff never runs out.
    fn queue_window(&self, base: f32, wants: &[crate::buffs::Want], now: Instant) -> f32 {
        let lefts: Vec<f32> = self
            .buff_times(wants, now)
            .into_iter()
            .map(|(left, ..)| left)
            .collect();
        widened(base, &lefts)
    }

    /// The buff pass `urgent` (or the top-up) has looked at `now`; it looks again a
    /// [`BUFF_CHECK_EVERY`] on.
    fn stamp_buff_look(&mut self, urgent: bool, now: Instant) {
        if urgent {
            self.autoplay.urgent_buffs_checked = Some(now);
        } else {
            self.autoplay.top_ups_checked = Some(now);
        }
    }

    /// Put a buff back up. True when it cast one.
    ///
    /// Two passes share this. The urgent one runs before anything else
    /// each tick and puts back whatever is under `never_below`, in a
    /// fight or out of one, swapping to a wand if the hands hold
    /// something else: a buff is never allowed to run out. The other
    /// runs last, in quiet moments, and tops up whatever is under the
    /// much wider `top_up_within`, a cast or two at a time, so the set
    /// is refreshed a little at every lull rather than all at once.
    pub(crate) fn autoplay_buff(&mut self, now: Instant, urgent: bool) -> bool {
        let cfg = self.autoplay.config.buffs.clone();
        if cfg.spells.is_empty() && !cfg.auto {
            return false;
        }
        if cfg.auto {
            self.look_at_armour(now);
        }
        let fighting = self.has_target();
        // At a counter every cast waits, urgent or not, for the reason
        // the top-ups wait on a journey and one more: a cast roots the
        // character where it stands, and here it also has the counter
        // turn us away. ACE will not open a window for, sell for or
        // buy for a character in a cast's recoil (`Vendor.ActOnUse`,
        // `Player_Commerce.cs`: IsBusy is YoureTooBusy), and the answer
        // reads as the counter's own refusal. +Vesperi arrived at
        // Archmage Cindrue with eight protections lapsing, cast them
        // one after another, and the run gave the counter up as one
        // that "would not trade" with every pea still in the pack. A
        // cast does not close the window -- the server keeps none, and
        // `open_vendor` is ours -- but a sale sent during one is thrown
        // away the same way, so nothing goes up between the acts
        // either: the visit is short, and what lapses in it goes back
        // up the moment the window closes. A fight at the counter is
        // the one exception (see `counter_holding_casts`).
        //
        // Judged before the other holds so that every call not made at
        // a counter lets go of the note's flag, whatever else keeps the
        // pass from casting: cleared only on the way past the hold, it
        // outlived a visit that the fight hold ended, and the next
        // visit's wait went unsaid.
        if let Some(counter) = self.counter_holding_casts() {
            if !self.autoplay.buffs_held_at_counter {
                self.autoplay.buffs_held_at_counter = true;
                self.autoplay.note(
                    format!("buffs wait for the counter: a cast would have {counter} turn us away"),
                    now,
                );
            }
            return false;
        }
        self.autoplay.buffs_held_at_counter = false;
        if !urgent && cfg.out_of_combat_only && fighting {
            return false;
        }
        // On a journey the top-ups wait: every cast roots the character
        // where it stands, and a character with a hundred buffs to put
        // back would never leave town. What is about to run out still
        // goes back up on the way.
        if !urgent && self.traveling() {
            return false;
        }
        if self
            .autoplay
            .last_buff
            .is_some_and(|t| now.duration_since(t) < BUFF_EVERY)
        {
            return false;
        }
        // The character is busy until the server answers what was sent; a cast sent meanwhile is
        // turned away busy (0x1D) and the one in the air's record lost (regression: the bane loop).
        if self.autoplay.cast_in_flight(now) {
            return false;
        }
        // Each pass looks once a BUFF_CHECK_EVERY on its own clock, so a
        // top-up that holds off cannot stop the urgent one looking. A top-up
        // paced out in a shorter lull waits for a later one, perhaps a fight
        // on: top_up_within, far wider than never_below, leaves that room.
        let checked = if urgent {
            self.autoplay.urgent_buffs_checked
        } else {
            self.autoplay.top_ups_checked
        };
        if checked.is_some_and(|t| now.duration_since(t) < BUFF_CHECK_EVERY) {
            return false;
        }
        // Find what is due before touching the hands: a pass with nothing
        // to cast holds no swing back. Worked out once, for the pick and
        // for saying why none is due.
        let wants = self.auto_buffs();
        // Widened for a cluster coming due together, the top-up too: put back a cast or two a lull
        // ahead of it, not all at once at its end.
        let within = self.buff_within_now(urgent);
        let within = self.queue_window(within, &wants, now);
        let mut due = self.due_buff_among(&wants, within, now);
        let mut topping_up = !urgent;
        // Between fights the urgent pass tops up as well, one at a time, journey or not: the
        // quiet moment the top-up waits for hardly comes to a character always on the move.
        // A step waiting to send an act (a use, a take) goes first: a top-up can wait, and one
        // cast after another left the slot never free for it.
        let yielding = self.autoplay.is_slot_wanted(now) || self.is_expecting_item();
        if yielding && !urgent {
            return false;
        }
        if due.is_none() && urgent && !fighting && !yielding {
            let top_up = self.queue_window(cfg.top_up_within, &wants, now);
            due = self.due_buff_among(&wants, top_up, now);
            topping_up = true;
        }
        let Some((spell, target, category, name, lasts)) = due else {
            self.stamp_buff_look(urgent, now);
            if !urgent {
                self.autoplay_explain_buffs(&wants, now);
            }
            return false;
        };
        // A buff is never worth a cancelled swing: with one due and the
        // hands to change, it goes up in the gap after the swing (see
        // `change_of_hands_waits`), and the look is not stamped, so the
        // pass is there for that gap rather than a second later.
        if change_of_hands_waits(self.combat_stance(), Stance::Magic, self.mid_attack()) {
            self.wait_for_the_swing();
            self.autoplay.note(
                format!("waiting for the swing to land before reaching for a wand to cast {name}"),
                now,
            );
            return false;
        }
        self.stamp_buff_look(urgent, now);
        if let Some(why) = self.buff_held_back(spell, topping_up || self.in_a_fight()) {
            self.autoplay
                .note(format!("holding off {name}: {why}"), now);
            return false;
        }
        // A wand is needed to cast. Out of a fight the arming code sorts
        // the hands out afterwards; in one, remember what was put down
        // so it is taken up again the moment the buffing is done.
        if self.combat_stance() != Stance::Magic {
            let held = self
                .world
                .wielded()
                .find(|o| {
                    o.item_type
                        & (ac_world::item_type::MELEE_WEAPON | ac_world::item_type::MISSILE_WEAPON)
                        != 0
                })
                .map(|o| o.guid);
            if !self.wield_for(Stance::Magic) {
                // A wand that is carried but held off after a refusal is
                // a wait, not a want: saying "no wand" for it sent an
                // earlier reader looking through the pack for one.
                //
                // Noted, not said: this rule is standing aside, and the
                // step that does claim the tick writes the status line
                // next. Setting it here only made the two flap, which a
                // live run turned into 667 identical lines in five
                // minutes -- twice a second, enough to bury anything
                // worth reading. `note` says it once a window.
                self.autoplay.note(
                    if self.carries_a_caster() {
                        format!("waiting to take a wand up to cast {name}")
                    } else {
                        format!("no wand to cast {name} with")
                    },
                    now,
                );
                return false;
            }
            if fighting && self.autoplay.put_down.is_none() {
                self.autoplay.put_down = held;
            }
            // The wield takes a moment; cast next tick.
            self.autoplay.last_buff = Some(now);
            return true;
        }
        if !matches!(self.can_cast_well(spell), crate::magic::CastCheck::Ok) {
            return false;
        }
        // Casting a low level of something we know a better version of
        // is worth saying once: it is nearly always components for the
        // higher formula, and a character quietly buffing at level one
        // looks like a bug rather than an empty pack.
        if let Some((better, why)) = self.better_buff_blocked(spell) {
            self.autoplay
                .note(format!("buffing with a weaker spell: {better} {why}"), now);
        }
        use crate::buffs::Target;
        match target {
            Target::Me => {
                self.cast(spell);
                self.autoplay.say(Doing::Buffing, format!("casting {name}"));
            }
            Target::Item(g) => {
                self.cast_at(spell, g);
                // Up only once the server answers it landed (`hear_buff_answer`).
                self.autoplay.item_buff_sent = Some((g, category, now, lasts, false));
                let on = self.world.name_of(g).unwrap_or_default().to_string();
                self.autoplay
                    .say(Doing::Buffing, format!("casting {name} on {on}"));
            }
        }
        // A buff is a cast like any other as far as the pacing goes:
        // an attack thrown over it would be dropped.
        self.autoplay.last_buff = Some(now);
        self.autoplay.cast_sent = Some(now);
        true
    }

    /// The counter a cast that can wait is waiting for, by name: the
    /// one the character stands at (see `Client::counter_at_hand`),
    /// unless a fight is on there. A fight at the counter is fought as
    /// anywhere: the run is not stepped while the fight claims the
    /// tick, so a cast in it meets no Use of ours, and one that does
    /// costs a busy re-ask (see `growth::on_opening`) -- while a
    /// protection that lapsed in it, held for a window nobody is
    /// trading at, would not go back up until the fight was over.
    pub(crate) fn counter_holding_casts(&self) -> Option<String> {
        if self.in_a_fight() {
            return None;
        }
        self.counter_at_hand()
    }

    /// A stronger spell than `spell` that we know, do the same thing
    /// with, and cannot cast: its name and why. `None` when the one we
    /// are about to cast is already the best we know.
    fn better_buff_blocked(&self, spell: u32) -> Option<(String, String)> {
        use crate::magic::CastCheck;
        let table = self.assets.spell_table().ok()?;
        let mine = table.get(spell)?;
        let mut best: Option<(u32, String, String)> = None;
        for &id in &self.world.stats.spells {
            let Some(sp) = table.get(id) else { continue };
            // The same buff, only stronger: the category is the family
            // and the power is the level within it.
            if sp.category != mine.category || sp.power <= mine.power {
                continue;
            }
            let check = self.can_cast_well(id);
            if matches!(check, CastCheck::Ok) {
                continue;
            }
            let why = cast_problem(&check);
            if best.as_ref().is_none_or(|b| sp.power > b.0) {
                best = Some((sp.power, sp.name.clone(), why));
            }
        }
        best.map(|(_, name, why)| (name, why))
    }

    /// When buffs are wanted but none can be cast, say why for the
    /// first of them, so a character standing unbuffed is not a mystery.
    /// `wants` is `wanted_buffs()` as the pass that found none due saw it.
    fn autoplay_explain_buffs(&mut self, wants: &[crate::buffs::Want], now: Instant) {
        use crate::buffs::Target;
        use crate::magic::CastCheck;
        if !self.autoplay.config.buffs.auto {
            return;
        }
        let top_up = self.autoplay.config.buffs.top_up_within;
        for want in wants {
            let left = match want.target {
                Target::Me => self.category_left(want.category, want.power),
                Target::Item(g) => self.item_buff_left(g, want.category, want.power, now),
            };
            if left.is_some_and(|l| l > top_up) {
                continue;
            }
            let check = self.can_cast_well(want.spell);
            if matches!(check, CastCheck::Ok | CastCheck::NoCaster) {
                continue;
            }
            let why = cast_problem(&check);
            let name = self
                .assets
                .spell_table()
                .ok()
                .and_then(|t| t.get(want.spell).map(|s| s.name.clone()))
                .unwrap_or_default();
            self.autoplay
                .note(format!("cannot buff: {name}, {why}"), now);
            return;
        }
    }

    /// A wanted buff not up at all that could go up here, by name: nothing sets off without every
    /// buff in place, the player's rule; one up and running low is the urgent pass's, not a hold
    /// (a_journey_waits_for_a_buff_that_is_down). A wand left on the corpse with none carried is no bar.
    pub(crate) fn buff_down(&self, now: Instant) -> Option<String> {
        if !self.has_buff_clock() {
            return Some("every buff (the server's clock not in yet)".into());
        }
        // Item buffs read as up while the worn pieces' answers are on their way: not yet known.
        let items = || {
            (self.auto_buffs().iter()).any(|w| matches!(w.target, crate::buffs::Target::Item(_)))
        };
        if self.is_armour_answering(now) && items() {
            return Some("the item buffs (the worn pieces not yet answered)".into());
        }
        let (spell, _, _, name, _) = self.due_buff(0.0, now)?;
        let no_caster = matches!(self.can_cast(spell), crate::magic::CastCheck::NoCaster);
        let carries_one = self
            .world
            .inventory()
            .any(|o| o.item_type & ac_world::item_type::CASTER != 0);
        (!no_caster || carries_one).then_some(name)
    }

    /// Whether what is up can be told from what is not: a buff not up counts as due only against
    /// the server's clock (`buff_times`), which arrives a few seconds after login.
    pub(crate) fn has_buff_clock(&self) -> bool {
        let cfg = &self.autoplay.config.buffs;
        let wants_any = (cfg.auto && !self.wanted_buffs().is_empty()) || !cfg.spells.is_empty();
        !wants_any || self.session.server_time().is_some()
    }

    /// A journey about to set off held while a buff is down: the urgent pass, a reflex ahead of
    /// every row, puts it back meanwhile (a_journey_waits_for_a_buff_that_is_down).
    pub(crate) fn held_for_buffs(&mut self, now: Instant) -> Option<crate::did::Did> {
        if !self.autoplay.config.enabled {
            return None;
        }
        // The server has us in the air (0x4eb): nothing goes up till the body moves and ACE's
        // physics finds its feet (Player.cs:49-61), so standing to buff waits for ever.
        if self.autoplay.in_the_air_until.is_some_and(|t| now < t) {
            return None;
        }
        let Some(name) = self.buff_down(now) else {
            self.autoplay.buffing_to_leave = None;
            return None;
        };
        let since = *self.autoplay.buffing_to_leave.get_or_insert(now);
        if now.duration_since(since) >= BUFFED_TO_LEAVE {
            tracing::warn!(
                "buff: {name} would not go up in {BUFFED_TO_LEAVE:?}; setting off without it"
            );
            return None;
        }
        let why = format!("putting {name} up before setting off");
        self.autoplay.say(Doing::Buffing, why.clone());
        Some(crate::did::Did::waiting(why))
    }

    /// The buff with the least time left of those under `within`
    /// seconds, castable or not: the most pressing one is put back
    /// first. `(spell, target, category, name, seconds it lasts)`.
    pub(crate) fn due_buff(
        &self,
        within: f32,
        now: Instant,
    ) -> Option<(u32, crate::buffs::Target, u32, String, f32)> {
        self.due_buff_among(&self.auto_buffs(), within, now)
    }

    /// `wanted_buffs()` when the config's `auto` is on, else none.
    fn auto_buffs(&self) -> Vec<crate::buffs::Want> {
        if self.autoplay.config.buffs.auto {
            self.wanted_buffs()
        } else {
            Vec::new()
        }
    }

    /// The same as `due_buff`, from `wants` as `auto_buffs` gave them.
    fn due_buff_among(
        &self,
        wants: &[crate::buffs::Want],
        within: f32,
        now: Instant,
    ) -> Option<(u32, crate::buffs::Target, u32, String, f32)> {
        use crate::buffs::Target;
        let table = self.assets.spell_table().ok();
        // (rank, left, ...): creature magic goes first. Its buffs raise
        // the skills and attributes the other schools cast from, so a
        // character that buffs them first can land higher levels of
        // everything after.
        let mut due: Option<(u8, f32, u32, Target, u32)> = None;
        let creature_first = |spell: u32| -> u8 {
            let school = table.as_ref().and_then(|t| t.get(spell)).map(|s| s.school);
            u8::from(school != Some(ac_formats::spell_table::school::CREATURE))
        };
        for (left, spell, target, category) in self.buff_times(wants, now) {
            if left > within {
                continue;
            }
            // One that cannot be cast must not stand in front of the
            // rest: short of components or mana it is passed over. No
            // wand is different, since wielding one is the cure.
            match self.can_cast_well(spell) {
                crate::magic::CastCheck::Ok | crate::magic::CastCheck::NoCaster => {}
                _ => continue,
            }
            let rank = creature_first(spell);
            if due.as_ref().is_some_and(|d| (d.0, d.1) <= (rank, left)) {
                continue;
            }
            due = Some((rank, left, spell, target, category));
        }
        due.map(|(_, _, spell, target, category)| {
            let sp = table.as_ref().and_then(|t| t.get(spell));
            let name = sp.map(|s| s.name.clone()).unwrap_or_default();
            let lasts = sp.and_then(|s| s.duration()).unwrap_or(1800.0) as f32;
            (spell, target, category, name, lasts)
        })
    }

    /// Every buff wanted, `(seconds left, spell, target, category)`, a stronger one's time counting:
    /// cast as it nears its end, the weaker goes on the next layer and holds on after it
    /// (`EnchantmentManager.cs:154-175`). One not up is 0 s left; with no server clock, none.
    fn buff_times(
        &self,
        wants: &[crate::buffs::Want],
        now: Instant,
    ) -> Vec<(f32, u32, crate::buffs::Target, u32)> {
        use crate::buffs::Target;
        let cfg = &self.autoplay.config.buffs;
        let table = self.assets.spell_table().ok();
        let clock = self.session.server_time().is_some();
        let mut out = Vec::new();
        let mut offer = |left: Option<f32>, spell: u32, target: Target, category: u32| match left {
            Some(l) => out.push((l, spell, target, category)),
            None if clock => out.push((0.0, spell, target, category)),
            None => {}
        };
        for want in wants {
            let left = match want.target {
                Target::Me => self.category_left(want.category, want.power),
                Target::Item(g) => self.item_buff_left(g, want.category, want.power, now),
            };
            offer(left, want.spell, want.target, want.category);
        }
        for name in &cfg.spells {
            let Some(spell) = self.spell_by_name(name) else {
                continue;
            };
            let category = table
                .as_ref()
                .and_then(|t| t.get(spell))
                .map_or(0, |s| s.category);
            offer(self.buff_left(spell), spell, Target::Me, category);
        }
        out
    }
}

#[cfg(test)]
mod tests;
