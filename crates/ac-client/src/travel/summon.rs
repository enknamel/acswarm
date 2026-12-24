//! A journey's summon step: a tied portal summoned 3 m in front of the caster for a whole party
//! (Summon Primary Portal, WorldObject_Magic.cs:1185-1266). The caster faces open ground, casts,
//! holds while the party uses the portal, then uses it last; one led uses its leader's portal.
use std::time::{Duration, Instant};

use ac_formats::spell_table::TypeData;
use ac_world::Place;

use crate::{Client, Goal};

/// A cast this long out with no portal in front is cast again.
const SUMMON_RECAST: Duration = Duration::from_secs(12);
/// Casts before the summon is left out of the journey.
const SUMMON_TRIES: u32 = 3;
/// How long before its portal's end the caster goes through, whoever is still this side.
const SUMMON_SPARE: Duration = Duration::from_secs(15);
/// A summoned portal is used again this long after a use that did not carry the body off.
const USE_EVERY: Duration = Duration::from_secs(3);
/// Uses of a summoned portal before it is given up on.
const USE_TRIES: u32 = 8;
/// How long one led waits for a portal of a leader no longer on the summon before its own way.
const PORTAL_AWAITED: Duration = Duration::from_secs(20);
/// Metres on the flat from the caster within which a party member is beside it for the cast:
/// one hovering out of reach over it is with it.
pub(crate) const BESIDE: f32 = 20.0;
/// Metres from a summoned portal within which one led uses it; further, it goes to it first.
const USE_WITHIN: f32 = 4.0;

impl Client {
    /// The portal this character's summon step has standing, for those it leads.
    pub(crate) fn summoned_for_party(&self) -> Option<u32> {
        self.travel.state.summoned.map(|(guid, _)| guid)
    }

    /// A summon step, a frame at a time; the one walk it asks is the step to face open ground.
    pub(super) fn travel_summon_wait(
        &mut self,
        spell: u32,
        name: &str,
        exit: Place,
        now: Instant,
    ) -> Option<Goal> {
        let since = *self.travel.state.recall_since.get_or_insert(now);
        if let Some(leader) = self.followed_leader() {
            let live = leader.live.as_ref();
            let his = live.and_then(|l| l.summoned);
            // Waited for while he is still on the summon, however long the party takes to gather.
            let summoning = live.is_some_and(|l| {
                matches!(&l.hop, Some(ac_world::trip::Step::Recall { spell: s, .. }) if *s == spell)
            });
            if summoning {
                self.travel.state.recall_since = Some(now);
            }
            return self.use_leaders_portal(his, since, now);
        }
        match self.travel.state.summoned {
            Some((portal, seen)) => self.hold_summoned(spell, portal, seen, exit, now),
            None => return self.summon_portal(spell, name, exit, now),
        }
        None
    }

    /// One led: use its leader's portal `his` once it stands, again while it does not carry.
    fn use_leaders_portal(
        &mut self,
        his: Option<u32>,
        since: Instant,
        now: Instant,
    ) -> Option<Goal> {
        let Some(portal) = his.filter(|g| self.world.objects.contains_key(g)) else {
            if now.duration_since(since) >= PORTAL_AWAITED {
                tracing::warn!("travel: no portal of the leader's to take; going another way");
                self.travel_recall_refused();
            }
            return None;
        };
        // Hovering over him, or a few paces off: down to the portal first.
        let at = self.world.objects.get(&portal).and_then(|o| o.world_pos());
        let me = self.my_position()?;
        if at.is_some_and(|at| at.distance(me) > USE_WITHIN) {
            let within = USE_WITHIN - 1.0;
            return Some(Goal::Near {
                guid: portal,
                within,
            });
        }
        self.use_summoned(portal, now);
        None
    }

    /// Use `portal`, every [`USE_EVERY`] up to [`USE_TRIES`]; then the summon is left out.
    fn use_summoned(&mut self, portal: u32, now: Instant) {
        let state = &self.travel.state;
        if (state.summoned_used).is_some_and(|t| now.duration_since(t) < USE_EVERY) {
            return;
        }
        if state.summoned_uses >= USE_TRIES {
            tracing::warn!("travel: the summoned portal did not take us; going another way");
            self.travel_recall_refused();
            return;
        }
        if self.hands_busy(now) {
            return;
        }
        tracing::info!("travel: using the summoned portal");
        self.travel.state.summoned_uses += 1;
        self.travel.state.summoned_used = Some(now);
        // The landing counts as this step's once a use is out (`recall_casts`).
        self.travel.state.recall_casts = self.travel.state.recall_casts.max(1);
        // Sent straight to the server: `interact` would stop the journey, and this use is it.
        self.session
            .send_action(ac_net::messages::action::USE, &portal.to_le_bytes());
        self.hop_sent(now, crate::autoplay::cast::HOP_LANDS);
    }

    /// The caster, its portal standing: hold while the party goes through, then go last, or
    /// [`SUMMON_SPARE`] before the portal's end with whoever is left.
    fn hold_summoned(&mut self, spell: u32, portal: u32, seen: Instant, exit: Place, now: Instant) {
        let lifetime = (self.assets.spell_table().ok())
            .and_then(|t| match t.get(spell)?.type_data {
                TypeData::PortalSummon { portal_lifetime } => Some(portal_lifetime),
                _ => None,
            })
            .unwrap_or(60.0);
        let hold = Duration::from_secs_f64(lifetime).saturating_sub(SUMMON_SPARE);
        let through = |cell: u32| cell >> 16 == exit.cell >> 16;
        let waiting = (self.party_mates().iter())
            .filter(|m| !through(m.cell))
            .count();
        if waiting > 0 && now.duration_since(seen) < hold {
            self.autoplay.say(
                crate::autoplay::Doing::Traveling,
                format!("holding the portal for {waiting} of the party"),
            );
            return;
        }
        self.use_summoned(portal, now);
    }

    /// The caster, no portal yet: wait for the party beside it, face open ground, cast, and take
    /// the portal that appears; cast again [`SUMMON_RECAST`] on, [`SUMMON_TRIES`] in all.
    fn summon_portal(&mut self, spell: u32, name: &str, exit: Place, now: Instant) -> Option<Goal> {
        let cast = self.travel.state.gem_used;
        if cast.is_some() {
            let before = self.travel.state.portals_before.clone();
            if let Some(portal) = self.summoned_portal(&before) {
                tracing::info!("travel: {name} opened a portal");
                self.travel.state.summoned = Some((portal, now));
                (
                    self.travel.state.summoned_used,
                    self.travel.state.summoned_uses,
                ) = (None, 0);
                return None;
            }
        }
        if cast.is_some_and(|t| now.duration_since(t) < SUMMON_RECAST) {
            return None;
        }
        if self.travel.state.gem_uses >= SUMMON_TRIES {
            tracing::warn!("travel: {name} opened no portal");
            self.travel_recall_refused();
            return None;
        }
        let me = self.my_position()?;
        // One where the portal leads already is not waited for (two hidden in the dungeon, live).
        let through = |cell: u32| cell >> 16 == exit.cell >> 16;
        let away = (self.party_mates().iter())
            .filter(|m| !through(m.cell))
            .filter(|m| m.world.truncate().distance(me.truncate()) > BESIDE)
            .count();
        if away > 0 {
            self.autoplay.say(
                crate::autoplay::Doing::Traveling,
                format!("waiting for {away} of the party before {name}"),
            );
            return None;
        }
        if !self.travel.state.faced {
            match self.face_open_ground(name) {
                Err(()) => {
                    tracing::warn!("travel: no room to summon a portal here");
                    self.travel_recall_refused();
                    return None;
                }
                Ok(Some(goal)) => return Some(goal),
                Ok(None) => {}
            }
        }
        if self.hands_busy(now) {
            return None;
        }
        self.travel.state.portals_before = self.portals_in_reach();
        self.travel.state.portals_at = Some(me.truncate());
        self.travel.state.gem_spot = None;
        let sent = match self.world.player_guid {
            Some(guid) => self.cast_at(spell, guid),
            None => self.try_cast(spell),
        };
        match sent {
            crate::magic::CastCheck::Ok => {
                self.travel.state.gem_uses += 1;
                tracing::info!("travel: casting {name} ({})", self.travel.state.gem_uses);
                self.travel.state.gem_used = Some(now);
                self.travel.state.recall_casts += 1;
                self.autoplay.cast_sent = Some(now);
            }
            why => {
                tracing::warn!("travel: cannot cast {name}: {why:?}");
                self.travel_recall_refused();
            }
        }
        None
    }
}
