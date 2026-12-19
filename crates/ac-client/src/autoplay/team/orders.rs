use std::time::Instant;

use super::shuts::DEAL_WINDOW;
use super::turns::CLAIM_STALE;
use crate::autoplay::{corpse_within_reach, Autoplay, Doing, Fight, Role};
use crate::Client;

impl Autoplay {
    /// Take in the leader's plan, heard at `now`.
    pub fn take_orders(&mut self, plan: crate::plan::Plan, now: Instant) {
        self.orders = Some(crate::plan::Orders { plan, heard: now });
    }

    /// The plan this character is under, while it is fresh (see
    /// `crate::plan::ORDERS_LAST`) and from whoever leads the team as
    /// this character now sees it. A plan from a leader since replaced,
    /// or from before the team was left, is nobody's to obey.
    pub fn current_plan(&self, now: Instant) -> Option<&crate::plan::Plan> {
        if !self.config.team.enabled {
            return None;
        }
        let plan = self.orders.as_ref()?.current(now)?;
        let leader = if self.team.leader {
            self.team.me.as_ref().map(|m| m.name.as_str())
        } else {
            self.team.leader_mate().map(|m| m.name.as_str())
        };
        (leader == Some(plan.leader.as_str())).then_some(plan)
    }

    /// This character's orders under the plan, `me` being its player guid.
    pub fn order_for(&self, me: u32, now: Instant) -> Option<crate::plan::Order> {
        self.current_plan(now)?.order_for(me)
    }

    /// Whom the plan deals the body `body` to, if it is fresh and deals it.
    pub fn body_dealt_to(&self, body: u32, now: Instant) -> Option<u32> {
        self.current_plan(now)?.body_dealt_to(body)
    }

    /// A body this character, leading, dealt to one of the others and
    /// that still lies there (`there`) unemptied: `(body, whom)`. The
    /// leader's next chosen fight waits on it the way its own kill's body
    /// holds it (see `Client::waits_for_a_corpse`).
    ///
    /// Measured without this: the deal gave each body to one hand, so
    /// the leader owed none and walked off to the next creature the
    /// moment one fell, the party followed it, and the hand dealt the
    /// body was left forty metres behind or gave the body up. The
    /// party walked twice as far and took a quarter of the loot. Only
    /// while the plan is fresh: a leader that has stopped planning holds
    /// nothing for a deal it is no longer making.
    pub fn body_dealt_to_another(
        &self,
        me: u32,
        now: Instant,
        there: impl Fn(u32) -> bool,
    ) -> Option<(u32, u32)> {
        self.current_plan(now)?;
        self.planner
            .deals
            .iter()
            .filter(|(body, to, _)| *to != me && there(*body))
            .filter(|(body, _, _)| !self.looted.contains(body) && !self.shut_by_anyone(*body))
            .map(|(body, to, _)| (*body, *to))
            .min()
    }

    /// The leader's fresh plan saw the body `body` and dealt it to nobody yet.
    pub fn is_body_undealt(&self, body: u32, now: Instant) -> bool {
        self.current_plan(now).is_some_and(|p| p.is_undealt(body))
    }
}

impl Client {
    /// The party as the planner reads it: this character first, from
    /// what it knows of itself, then each mate from its row on the board
    /// (see `crate::plan::Hand`).
    fn hands_of_team(&self, now: Instant, with_me: bool) -> Vec<crate::plan::Hand> {
        let alive = |g: u32| {
            self.world
                .objects
                .get(&g)
                .is_some_and(|o| o.alive_or_unknown())
        };
        let me = self.world.player_guid.unwrap_or(0);
        let mine = self.my_position();
        let mut hands = Vec::with_capacity(self.autoplay.team.mates.len() + 1);
        if let Some(mine) = mine.filter(|_| me != 0 && with_me) {
            let supplies = self.supplies(&self.autoplay.config.growth);
            hands.push(crate::plan::Hand {
                guid: me,
                name: self.world.stats.name.clone(),
                world: mine,
                health: self.health_fraction(),
                fights: self.autoplay.config.enabled,
                target: self
                    .attack_target
                    .or(self.autoplay.casting_at())
                    .filter(|g| alive(*g)),
                looting: self.autoplay.corpse_claim(now).map(|(g, _)| g),
                opens: self.autoplay.config.enabled
                    && self.opens_bodies()
                    && self.duty(now).allows("loot")
                    && !supplies.pack_full
                    && !supplies.laden,
                following: false,
                turns: self.autoplay.planner.turns_of(me, now, DEAL_WINDOW),
                hit_by: self.attackers_lately(),
            });
        }
        for m in &self.autoplay.team.mates {
            if m.guid == 0 {
                continue;
            }
            hands.push(crate::plan::Hand {
                guid: m.guid,
                name: m.name.clone(),
                world: m.world,
                health: m.health,
                fights: m.autoplay && m.health > 0.0,
                target: m.target,
                looting: m.looting.filter(|_| m.looting_for < CLAIM_STALE),
                opens: m.turn().is_some_and(|t| t.room) && !m.kept_off_bodies,
                following: m.following,
                turns: self.autoplay.planner.turns_of(m.guid, now, DEAL_WINDOW),
                hit_by: m.hit_by.clone(),
            });
        }
        hands
    }

    /// The leader's plan for the party (see `crate::plan`): who fights
    /// what, whose turn each body is, and whom the leader is waiting
    /// for. Made from what the leader sees of the field and what the
    /// others have said on the board, and kept as the leader's own orders
    /// too. The team plugin asks for it once a board round and posts it.
    pub fn plan_for_team(&mut self, now: Instant) -> crate::plan::Plan {
        let cfg = self.autoplay.config.fight.clone();
        let hands = self.hands_of_team(now, true);
        let me = self.my_position();
        let underground = self.underground();
        // The creatures the party would fight, within the leader's own
        // radius and the one a follower fights within of its leader
        // (`Team::fight_radius`): further off, an order would draw a
        // follower away just as picking for itself would have.
        let within = cfg
            .radius
            .min(self.autoplay.config.team.fight_radius.max(1.0));
        let named: Vec<(u32, String, glam::Vec3)> = self
            .world
            .objects
            .values()
            .filter(|o| self.would_fight(o, &cfg, underground, now))
            .filter_map(|o| {
                let at = o.world_pos()?;
                (me.is_none_or(|m| at.distance(m) <= within)).then(|| (o.guid, o.name.clone(), at))
            })
            .collect();
        let by_name: Vec<(u32, &str, glam::Vec3)> = named
            .iter()
            .map(|(g, n, at)| (*g, n.as_str(), *at))
            .collect();
        let hunted: Vec<(u32, Vec<u32>)> = hands
            .iter()
            .map(|h| (h.guid, crate::plan::hunted_by(&by_name, h)))
            .collect();
        let foes: Vec<crate::plan::Foe> = named
            .iter()
            .map(|(guid, _, at)| {
                let mut after: Vec<u32> = self
                    .world
                    .objects
                    .get(guid)
                    .and_then(|o| o.walked_at)
                    .filter(|w| hands.iter().any(|h| h.guid == *w))
                    .into_iter()
                    .collect();
                after.extend(
                    hunted
                        .iter()
                        .filter(|(_, foes)| foes.contains(guid))
                        .map(|(h, _)| *h),
                );
                after.sort_unstable();
                after.dedup();
                crate::plan::Foe {
                    guid: *guid,
                    world: *at,
                    after,
                }
            })
            .collect();
        // The bodies nobody has opened: not emptied by this character,
        // not shut by any of the others, and no player's remains.
        let bodies: Vec<crate::plan::Body> = self
            .world
            .objects
            .values()
            .filter(|o| o.object_desc_flags & ac_world::object_desc_flags::CORPSE != 0)
            .filter(|o| !self.corpse_is_someone_elses(&o.name))
            .filter(|o| !self.autoplay.looted.contains(&o.guid))
            .filter(|o| !self.autoplay.shut_by_anyone(o.guid))
            .filter_map(|o| {
                Some(crate::plan::Body {
                    guid: o.guid,
                    world: o.world_pos()?,
                })
            })
            .collect();
        // What each was last told to fight, so that nobody is moved for
        // nothing (see `plan::assign_targets`).
        let prior: std::collections::BTreeMap<u32, u32> = self
            .autoplay
            .current_plan(now)
            .map(|p| {
                p.orders
                    .iter()
                    .filter_map(|(who, o)| Some((*who, o.target?)))
                    .collect()
            })
            .unwrap_or_default();
        let targets = crate::plan::assign_targets(&hands, &foes, &prior);
        let standing = self.autoplay.planner.standing(now);
        let passed = self.autoplay.planner.passed();
        let dealt =
            crate::plan::deal_bodies(&hands, &bodies, &standing, &passed, corpse_within_reach);
        for (body, to) in &dealt.lapsed {
            let who = hands
                .iter()
                .find(|h| h.guid == *to)
                .map(|h| h.name.clone())
                .unwrap_or_default();
            self.autoplay.note(
                format!("{who} did not come for the body {body:#010x}; dealing it on"),
                now,
            );
        }
        self.autoplay.planner.dealt(&dealt, now, DEAL_WINDOW);
        let undealt = dealt.waiting;
        let deals = dealt.deals;
        self.autoplay.planner.n = self.autoplay.planner.n.wrapping_add(1);
        let mut orders: std::collections::BTreeMap<u32, crate::plan::Order> =
            std::collections::BTreeMap::new();
        for h in &hands {
            let order = crate::plan::Order {
                target: targets.get(&h.guid).copied(),
                body: deals
                    .iter()
                    .find(|(_, to)| *to == h.guid)
                    .map(|(body, _)| *body),
            };
            if order != crate::plan::Order::default() {
                orders.insert(h.guid, order);
            }
        }
        let waiting_for = match (self.autoplay.straggling_since, me) {
            (Some(_), Some(mine)) => {
                crate::plan::stragglers_past(mine, self.too_far_behind(), &hands)
                    .into_iter()
                    .map(|s| s.name)
                    .collect()
            }
            _ => Vec::new(),
        };
        let plan = crate::plan::Plan {
            leader: self.world.stats.name.clone(),
            n: self.autoplay.planner.n,
            orders,
            waiting_for,
            undealt,
        };
        self.autoplay.take_orders(plan.clone(), now);
        plan
    }

    /// What the leader's plan has this character fight, while the plan
    /// is fresh and the creature is alive and not one this character is
    /// walking past on its way somewhere (see [`Self::joins_the_team_on`]).
    /// Only with focus fire on: that is the switch for fighting as a
    /// party rather than each for itself. A proposal: a fight takes it
    /// only through [`Self::can_take_on`].
    pub(crate) fn ordered_target(&self, cfg: &Fight, now: Instant) -> Option<(u32, String)> {
        let team = &self.autoplay.config.team;
        if !team.enabled || !team.focus_fire {
            return None;
        }
        let me = self.world.player_guid?;
        let guid = self.autoplay.order_for(me, now)?.target?;
        let o = self.world.objects.get(&guid)?;
        (o.alive_or_unknown() && !self.passing_by(o, cfg)).then(|| (guid, o.name.clone()))
    }

    /// Whether an order to fight something other than `current` is to be
    /// followed now: it names a live creature, and the one in hand is not
    /// hitting this character. What is hitting us is fought to the end
    /// whatever the plan says, since that fight is already happening.
    pub(crate) fn ordered_elsewhere(
        &self,
        current: u32,
        cfg: &Fight,
        underground: bool,
        now: Instant,
    ) -> bool {
        let Some((ordered, _)) = self.ordered_target(cfg, now) else {
            return false;
        };
        // Nor for an order the fight would refuse (see `can_take_on`): the
        // fight in hand would be let go every tick and picked again.
        if ordered == current || !self.can_take_on(ordered, cfg, underground, now) {
            return false;
        }
        let hitting_us = self
            .world
            .objects
            .get(&current)
            .is_some_and(|o| self.hit_lately_by(&o.name));
        !hitting_us
    }

    /// Whether the leader holds the party where it is, for a follower
    /// still fighting or too far behind (see `crate::plan::stragglers`),
    /// and says so. Up to `crate::plan::STRAGGLE_PATIENCE`; past that the
    /// party moves and the following brings the straggler along.
    pub(crate) fn waits_for_stragglers(&mut self, now: Instant) -> bool {
        let team = &self.autoplay.config.team;
        // An escort hunts alone, his squad parked at the stone: on a job `squad_behind` waits.
        let escort = team.role == Role::Escort;
        if !team.enabled
            || escort
            || !self.autoplay.team.leader
            || self.autoplay.team.mates.is_empty()
        {
            self.autoplay.straggling_since = None;
            return false;
        }
        let Some(me) = self.my_position() else {
            self.autoplay.straggling_since = None;
            return false;
        };
        let hands = self.hands_of_team(now, false);
        let behind = crate::plan::stragglers_past(me, self.too_far_behind(), &hands);
        if behind.is_empty() {
            self.autoplay.straggling_since = None;
            return false;
        }
        let since = *self.autoplay.straggling_since.get_or_insert(now);
        if now.duration_since(since) >= crate::plan::STRAGGLE_PATIENCE {
            let names: Vec<&str> = behind.iter().map(|s| s.name.as_str()).collect();
            self.autoplay.note(
                format!("waited long enough for {}; moving on", names.join(", ")),
                now,
            );
            self.autoplay.straggling_since = None;
            return false;
        }
        self.autoplay
            .say(Doing::Idle, crate::plan::waiting_line(&behind));
        true
    }

    /// How far behind a follower may fall before the leader waits, metres: an escort's
    /// `plan::ESCORT_BEHIND`, any other's `plan::STRAGGLE_TIMES` following distances.
    fn too_far_behind(&self) -> f32 {
        let team = &self.autoplay.config.team;
        match team.role {
            Role::Escort => crate::plan::ESCORT_BEHIND,
            _ => team.follow_distance.max(1.5) * crate::plan::STRAGGLE_TIMES,
        }
    }

    /// An escort on a job with its squad: those more than `plan::ESCORT_BEHIND` behind it, or once
    /// it waits for them, more than `squad_inner()` (hysteresis: a squad at its pace never flaps).
    pub(crate) fn squad_behind(&self, now: Instant) -> Vec<crate::plan::Straggler> {
        if self.escort_job().is_none() || !self.autoplay.team.leader {
            return Vec::new();
        }
        let Some(me) = self.my_position() else {
            return Vec::new();
        };
        let mut hands = self.hands_of_team(now, false);
        // One hovering out of reach above the errand he clears waits there, not behind him. One he
        // sent to it walks his route there, the party's one journey: behind like any.
        let mates = &self.autoplay.team.mates;
        let with_job = |m: &crate::autoplay::Mate| m.squad.hovering || self.is_hidden(m);
        hands.retain(|h| !mates.iter().any(|m| m.guid == h.guid && with_job(m)));
        // A row is as old as when it was heard: measured against where he stood then, a member
        // beside him is not a board round of the one run rate (15 m) behind.
        for h in &mut hands {
            let mate = self.autoplay.team.mates.iter().find(|m| m.guid == h.guid);
            // Where it is exactly, read off its own client when played here; nearer by his route
            // only past a portal of his (it counts nothing). Squad D on him was "253 m off" by it.
            h.world = mate
                .and_then(|m| self.offset_of(m))
                .map_or(h.world, |d| me + d);
            let exact = (h.world - me).truncate().length();
            if let Some(b) = mate.and_then(|m| m.live.as_ref()).and_then(|l| l.behind) {
                if b < exact {
                    let toward = (h.world - me).truncate().normalize_or(glam::Vec2::X);
                    h.world = me + (toward * b).extend(0.0);
                }
            }
        }
        let limit = if self.autoplay.squad_waiting {
            self.squad_inner()
        } else {
            crate::plan::ESCORT_BEHIND
        };
        crate::plan::stragglers_past(me, limit, &hands)
    }
}

#[cfg(test)]
mod tests;
