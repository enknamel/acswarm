use std::time::{Duration, Instant};

use super::judge::{judge_loot, meant_for, takers_with, Taker};
use super::take::only_so_often;
#[cfg(doc)]
use super::take::refused_item;
use super::walk::{loot_wait, still_holding_at};
use crate::autoplay::{shut_line, Autoplay, Doing, Release, ShutFor};
use crate::did::Did;
#[cfg(test)]
use crate::refusals::refused;
use crate::refusals::{self, Answer, OpenRefusal, Refusal};
use crate::Client;

/// How long to wait for a corpse to open before asking again, when it
/// is right under our feet. A corpse further off is given time for the
/// walk as well (see [`loot_wait`]).
///
/// Short, because the character now walks to the corpse itself (see
/// [`CORPSE_REACH`]) and asks from on top of it. The first ask is
/// nonetheless often ignored -- the server still has us moving -- so
/// what matters is how quickly the second one follows.
pub(crate) const LOOT_TIMEOUT: Duration = Duration::from_millis(2500);

/// How many times to ask again before leaving a corpse alone for
/// [`CORPSE_AGAIN`]: two asks in all.
const LOOT_TRIES: u32 = 1;

/// A corpse that did not open is not asked at again for at least this long.
pub(crate) const CORPSE_AGAIN: Duration = Duration::from_secs(60);

/// How long after it appears a monster's body opens to everyone: ACE lets anyone in once fewer than
/// 180 s of its 300 s rot timer are left (Corpse.cs:188, :206; WorldObject_Decay.cs:18). Counted from first seen.
pub(crate) const CORPSE_OPEN_TO_ALL: Duration = Duration::from_secs(120);

/// A wait that has doubled this far means the stack has been asked to
/// come apart half a dozen times and has not. The party gets on
/// without that hand-over.
pub(crate) const WILL_NOT_SPLIT: Duration = Duration::from_secs(8);

/// Whether an ask to open a corpse `away` metres off, sent on the tick
/// `asked`, came back the way the server answers for a thing it does not
/// have: a `UseDone` with no error (`done`), and not a word (`told`) since.
///
/// Blargerton, in the Holtburg Dungeon: ACE lets an object go once it
/// has been out of the character's sight for twenty-five seconds, and a
/// body that rots after that sends its delete only to the players who
/// still know it. The client kept such bodies for the session. It walked
/// back to one, asked, set it aside, came back to ask again, and held the
/// next fight for it meanwhile. A corpse that is there and within reach
/// opens, or says why it will not ("You do not yet have the right to
/// loot"); only one that is not there says nothing at all. From further
/// off the server walks the character over first, and a walk it cannot
/// finish ends just as quietly.
///
/// A quiet answer can also be an earlier ask's walk cut short by this
/// one, so one is not enough: every ask at a body has to come back so
/// (see `Autoplay::nothing_came_back`). Answers are stamped with the tick
/// they came in on and the ask with the tick it went out on, so an
/// answer that came in on that same tick was to an earlier ask.
pub(crate) fn answered_with_nothing(
    away: f32,
    asked: Instant,
    done: Option<(u32, Instant)>,
    told: Option<Instant>,
) -> bool {
    away <= CORPSE_REACH
        && done.is_some_and(|(err, at)| err == 0 && at > asked)
        && told.is_none_or(|at| at <= asked)
}

/// A corpse this close is looted, wherever it came from.
pub(crate) const LOOT_NEAR: f32 = 20.0;

/// How long after a killing blow its corpse is taken to be on the way.
/// The server makes the body a moment after the creature dies.
pub(crate) const CORPSE_APPEARS: Duration = Duration::from_secs(3);

/// How long a monster's corpse lasts before it rots away. ACE gives an
/// unlooted corpse no timer at all until its first heartbeat, when it
/// takes the default of five minutes and counts down from there
/// (`WorldObject_Decay`), so this is the whole window there is.
pub(crate) const CORPSE_LIFE: Duration = Duration::from_secs(300);

/// How close to rotting a corpse has to be before it is worth breaking
/// off for. Inside this there is no second chance.
pub(crate) const CORPSE_URGENT: Duration = Duration::from_secs(75);

/// How close the character has to stand before a corpse will open.
///
/// The server will not hand over a container we are not standing at: a
/// use from across the room is answered by being told to walk there,
/// and it waits for us to arrive. A client that never walks waits for
/// ever, which is what every corpse that "did not open" turned out to
/// be. Two and a half metres is inside the use radius of everything
/// that leaves a body.
pub(crate) const CORPSE_REACH: f32 = 2.5;

impl Autoplay {
    /// Whether the loot rules have the corpse `guid` in hand, opening or emptying it.
    pub(crate) fn is_at_corpse(&self, guid: u32) -> bool {
        self.corpse.is_some_and(|(g, ..)| g == guid)
    }

    /// Start on a corpse: asked to open just now, with `allow` for it
    /// to do so. The loot rules start afresh with it.
    pub(crate) fn take_up_corpse(&mut self, guid: u32, now: Instant, allow: Duration) {
        self.fresh_loot_run();
        self.corpse = Some((guid, now, allow, 0));
        self.quiet_answers = 0;
    }

    /// Start the loot rules afresh, first counting what the body before
    /// came to. Every run ends here however its corpse was let go, so
    /// each body opened and each thing taken is counted once.
    fn fresh_loot_run(&mut self) {
        let run = std::mem::take(&mut self.loot_run);
        self.loot_tally.count(&run);
    }

    /// The ask to open the corpse in hand has had its wait and it has not
    /// opened: note whether that ask came back with nothing (`quiet`, see
    /// [`answered_with_nothing`]), and say whether every ask at this body
    /// so far has.
    fn nothing_came_back(&mut self, quiet: bool) -> bool {
        let Some((_, _, _, tries)) = self.corpse else {
            return false;
        };
        self.quiet_answers += u32::from(quiet);
        // One ask to start with, and one more for each try.
        self.quiet_answers > tries
    }

    /// Put down the corpse in hand, however it ended: emptied, given up
    /// on, not opening, or out of reach. Everything about emptying it
    /// goes with it. The loot rules' clock once outlived a corpse let go
    /// any way but a shut, and the next body, opened more than
    /// forty-five seconds after the first, was shut on its first step.
    pub(crate) fn let_go_of_corpse(&mut self) {
        self.corpse = None;
        self.appraising = false;
        self.fresh_loot_run();
    }

    /// Words from the server in answer to the ask to open the body in
    /// hand, `in_hand` being that body's name as the world has it: let
    /// the body go and leave it alone for as long as the words are
    /// worth. True if the words were about it.
    ///
    /// The server says why it will not open a body, and the client used
    /// to throw the words away and wait out [`loot_wait`] instead, then
    /// ask again three more times and be refused in the same words. Nine
    /// characters hunting one spot sent nine hundred and thirty such
    /// asks against a thousand refusals that had already arrived, each
    /// about a third of a second after the ask.
    ///
    /// Guarded as tightly as a quiet answer is (see
    /// [`answered_with_nothing`]): only words the server stamped after
    /// this ask went out -- `told` is when it last put anything in words
    /// -- and only words naming the body in hand. Words about a chest,
    /// or about a body one of the others is working, change nothing.
    pub(crate) fn corpse_refused(
        &mut self,
        named: &str,
        why: OpenRefusal,
        in_hand: &str,
        told: Option<Instant>,
        now: Instant,
    ) -> bool {
        let Some((guid, asked, ..)) = self.corpse else {
            return false;
        };
        if named != in_hand || told.is_none_or(|at| at <= asked) {
            return false;
        }
        let said = match why {
            OpenRefusal::InUse => "someone else has it open",
            OpenRefusal::NotYetOurs => "not ours yet",
            OpenRefusal::NeverOurs => "it is the killer's alone",
        };
        // The table's decision: a short doubling wait while someone has
        // it or it is not ours yet, and for good when it never will be
        // -- it still lies there, and every wait that runs out would be
        // another walk back to it.
        let answer = refusals::answer(&Refusal::Open { name: named, why });
        answer.hold(&mut self.shelved, guid, said, now);
        // Not ours yet: asked at again no sooner than it opens to everyone.
        if why == OpenRefusal::NotYetOurs {
            let open = self.corpse_first_seen(guid, now) + CORPSE_OPEN_TO_ALL;
            let wait = open.saturating_duration_since(now);
            if self.shelved.waited(&guid).is_some_and(|w| w < wait) {
                self.shelved.forget(&guid);
                self.shelved.hold(guid, wait, now);
            }
        }
        match (answer, self.shelved.waited(&guid)) {
            (Answer::Never, _) | (_, None) => {
                tracing::info!("autoplay: {in_hand} ({guid:#010x}): {said} -- leaving it");
            }
            (_, Some(wait)) => tracing::info!(
                "autoplay: {in_hand} ({guid:#010x}): {said} -- trying again in {} s",
                wait.as_secs().max(1)
            ),
        }
        self.let_go_of_corpse();
        true
    }

    /// [`Autoplay::corpse_refused`] from the server's own words, for
    /// the tests, which are written in them.
    #[cfg(test)]
    pub(crate) fn corpse_refused_in_words(
        &mut self,
        text: &str,
        in_hand: &str,
        told: Option<Instant>,
        now: Instant,
    ) -> bool {
        match refused(text) {
            Some(Refusal::Open { name, why }) => self.corpse_refused(name, why, in_hand, told, now),
            _ => false,
        }
    }
}

impl Client {
    /// Drop the corpse `guid` the server no longer has, as its delete would have: ACE sends none
    /// for a body it let go of out of sight (`ObjectMaint.DestructionTime`, ObjectMaint.cs:21).
    pub(crate) fn forget_corpse(&mut self, guid: u32) {
        if self.autoplay.is_at_corpse(guid) {
            self.autoplay.let_go_of_corpse();
            self.stop_walking_to_loot();
        }
        self.forget_kill_spot(guid);
        self.world.forget(guid);
        self.autoplay.corpse_seen.forget(&guid);
        self.autoplay.shelved.forget(&guid);
    }

    /// Whether `guid` is this character's own corpse ("Corpse of" its name).
    pub(crate) fn is_own_corpse(&self, guid: u32) -> bool {
        let me = self.world.stats.name.to_lowercase();
        !me.is_empty()
            && self
                .world
                .objects
                .get(&guid)
                .is_some_and(|o| o.name.to_lowercase() == format!("corpse of {me}"))
    }

    /// The corpse `guid` holding `items`, asked to open at `asked`, and
    /// the character standing over it, as the loot rules see them.
    pub(crate) fn corpse_now(
        &mut self,
        guid: u32,
        items: &[u32],
        profile: &crate::profile::Profile,
        asked: Instant,
        now: Instant,
    ) -> ac_loot::Open {
        use crate::profile::Verdict as Judged;
        let away = match (
            self.my_position(),
            self.world.objects.get(&guid).and_then(|o| o.world_pos()),
        ) {
            (Some(me), Some(at)) => at.distance(me),
            _ => 0.0,
        };
        let name = self
            .world
            .objects
            .get(&guid)
            .map(|o| o.name.clone())
            .unwrap_or_else(|| "the corpse".to_string());
        // Our own body: everything on it is ours, and the wand and the
        // components are what the character needs to fight again.
        let mine = self.is_own_corpse(guid);
        let wielder = self.wielder();
        let who = self.world.stats.name.clone();
        let my_guid = self.world.player_guid.unwrap_or(0);
        // The fellows a thing here may be meant for instead of this
        // character (see `called_to`): nobody off its own body, or under
        // rules that mean nothing for anyone in particular. An escort's
        // bodies are its squad's to loot what their quests want off.
        let escort = self.autoplay.config.team.role == crate::autoplay::Role::Escort;
        let fellows = if mine || !(escort || profile.sends_to_the_best()) {
            Vec::new()
        } else {
            self.callable_to(guid)
        };
        let salvager = if fellows.is_empty() {
            None
        } else {
            self.best_salvager().map(|(_, g)| g)
        };
        // What has already been spoken for off this body counts towards
        // a cap (see `ac_loot::Claimed`).
        let mut claimed = ac_loot::corpse::Claimed::default();
        let mut junk_room = self.junk_room();
        // Listed but not described yet: the server sends the items a
        // pass after the list. Dropped silently, they made a full body
        // read as empty (see `ac_loot::Open::arriving`).
        let mut arriving = Vec::new();
        // Where a take can go, as the rules must see it: a thing that
        // pours onto a carried pile needs no slot. Judged here from the
        // same room the take is sent from (`Client::how_to_take`), so
        // the two cannot disagree. The stacks carried are copied by
        // name, and only when something on the body could pour.
        let packs = self.packs();
        let carried = if items
            .iter()
            .filter_map(|g| self.world.objects.get(g))
            .any(|o| Self::loose(o).pours)
        {
            self.pack_stacks()
        } else {
            Vec::new()
        };
        let lying: Vec<ac_loot::Lying> = items
            .iter()
            .filter_map(|g| {
                let Some(stats) = self.stats_of(*g) else {
                    arriving.push(*g);
                    return None;
                };
                let needs_no_slot = self.world.objects.get(g).is_some_and(|o| {
                    let loose = Self::loose(o);
                    loose.pours
                        && matches!(
                            crate::room::how_to_take(&loose, &carried, &packs),
                            Some(crate::room::Take::Merge { .. })
                        )
                });
                // A kind the server has lately said cannot be had yet
                // is left alone for a while (see `loot_refused`); never off our own body.
                if !mine && self.refused_lately(stats.wcid, now) {
                    return None;
                }
                let key = self.cap_key(&stats);
                let held = self.held_like(&stats) + claimed.of(key);
                // Judged once, here, whoever the body belongs to.
                let judged = judge_loot(
                    &stats,
                    self.appraisals.get(g),
                    Some(profile),
                    &wielder,
                    &who,
                    held,
                );
                // Mana junk one piece per stone waiting to be filled: taken past that, it filled
                // the pack, and the town run went every few minutes to sell it.
                let judged = match judged {
                    // Our own body's things are ours: none of it is junk.
                    Judged::Decided(ac_loot::profile::LootAction::Drain, rule)
                        if mine && rule == ac_loot::profile::MANA_JUNK =>
                    {
                        Judged::None
                    }
                    Judged::Decided(ac_loot::profile::LootAction::Drain, rule) if !mine => {
                        if junk_room == 0 {
                            Judged::Decided(ac_loot::profile::LootAction::Skip, rule)
                        } else {
                            junk_room -= 1;
                            Judged::Decided(ac_loot::profile::LootAction::Drain, rule)
                        }
                    }
                    // The same for a stone, past what the backup and one to fill need: fourteen.
                    Judged::Decided(ac_loot::profile::LootAction::Keep, rule)
                        if !mine
                            && rule == ac_loot::profile::MANA_STONES
                            && !self.wants_mana_stone() =>
                    {
                        Judged::Decided(ac_loot::profile::LootAction::Skip, rule)
                    }
                    other => other,
                };
                let why = match &judged {
                    Judged::Decided(_, rule) => rule.clone(),
                    Judged::NeedsId(_) | Judged::None => String::new(),
                };
                let verdict = if mine {
                    // Our own body: everything on it comes back, but
                    // what each thing is for is still what the rules
                    // said (see `ac_loot::corpse::recovered`).
                    let took = match judged {
                        Judged::Decided(action, _) => Some(action),
                        Judged::NeedsId(_) | Judged::None => None,
                    };
                    ac_loot::Verdict::Take(ac_loot::corpse::recovered(took))
                } else {
                    match judged {
                        Judged::Decided(action, _) if action.takes() => {
                            // Meant for a fellow better at what the rule
                            // asks: left for that one, and the shut says
                            // so (see `Client::shut_for`).
                            let meant_for = if fellows.is_empty() {
                                None
                            } else {
                                let me = Taker {
                                    guid: my_guid,
                                    name: &who,
                                    sheet: &wielder,
                                    held,
                                };
                                let takers = takers_with(me, &fellows);
                                meant_for(
                                    &stats,
                                    self.appraisals.get(g),
                                    profile,
                                    &takers,
                                    salvager,
                                    escort,
                                )
                            };
                            if meant_for.is_some_and(|to| to != my_guid) {
                                ac_loot::Verdict::Leave
                            } else {
                                ac_loot::Verdict::Take(action)
                            }
                        }
                        Judged::Decided(_, _) => ac_loot::Verdict::Leave,
                        // Only worth asking about when asking is allowed
                        // and might answer.
                        Judged::NeedsId(_) if profile.looting.appraise => ac_loot::Verdict::MustAsk,
                        Judged::NeedsId(_) | Judged::None => ac_loot::Verdict::Leave,
                    }
                };
                if matches!(verdict, ac_loot::Verdict::Take(_)) {
                    claimed.take(key, stats.stack.max(1));
                }
                Some(ac_loot::Lying {
                    guid: *g,
                    name: stats.name.clone(),
                    burden: stats.burden,
                    verdict,
                    why,
                    needs_no_slot,
                })
            })
            .collect();
        ac_loot::Open {
            guid,
            name,
            away,
            open: true,
            items: lying,
            slots_free: self.free_space(),
            room_anywhere: self.room_anywhere(),
            // Off our own body everything comes back: no slots kept for coin, no loot weight limit,
            // only what the server itself turns down stays.
            keep_free: if mine {
                0
            } else {
                self.autoplay.config.team.restock.money_slots
            },
            carry_room: if mine {
                u32::MAX
            } else {
                self.carry_room(&self.autoplay.config.growth)
            },
            may_ask: profile.looting.appraise,
            asking: self.appraise_inflight.iter().map(|(g, _)| *g).collect(),
            // What the server has turned down since the corpse was asked
            // to open (see `ac_loot::Open::refused`). One turned down
            // before is not held against this opening.
            refused: items
                .iter()
                .filter(|g| {
                    self.move_refused
                        .get(g)
                        .is_some_and(|(_, when)| *when >= asked)
                })
                .copied()
                .collect(),
            arriving,
        }
    }

    /// The server has refused something with `code`. When the reason is
    /// one that will not change today -- a thing that can only be had
    /// so many times a day -- the *kind* of thing is remembered, not
    /// the one on this corpse: the next corpse's copy would be refused
    /// for the same reason, and asking again is a round trip spent to
    /// be told no twice.
    ///
    /// `guid` is the item turned down, as the refusal named it or as the
    /// take in flight (see [`refused_item`]). This used to look up the
    /// front of a take queue that nothing filled any more, so no kind was
    /// ever remembered.
    pub(crate) fn loot_refused(&mut self, guid: u32, code: u32) {
        // Both are waits -- the first will certainly lift, and a solve
        // cap can be raised -- so neither is a `Refused`, which would
        // mean never.
        if !only_so_often(code) {
            return;
        }
        let Some(o) = self.world.objects.get(&guid) else {
            return;
        };
        let (wcid, name) = (o.weenie_class_id, o.name.clone());
        if wcid != 0 {
            let now = Instant::now();
            // The wait doubles with each refusal, so a cooldown of an
            // hour is picked up within the hour and a daily one costs a
            // handful of wasted asks a day -- nothing against missing
            // the thing for a day.
            self.autoplay.refused_kinds.note(
                wcid,
                &crate::did::Did::Blocked(crate::did::Because::server(code)),
                now,
            );
            tracing::info!("autoplay: {name} cannot be had yet; leaving its kind for a while");
            // A pickup limit's wait: the server's quest log says how long, for the pursuit.
            if ac_world::quests::pickup_limit(wcid).is_some() {
                self.server_quests_due = true;
            }
        }
    }

    /// Whether this kind of thing is still inside the wait a refusal
    /// put on it.
    fn refused_lately(&self, wcid: u32, now: Instant) -> bool {
        self.autoplay.refused_kinds.held(&wcid, now)
    }

    /// Open the corpse of something we killed and take what is worth
    /// taking. True while looting.
    pub(crate) fn autoplay_loot(&mut self, now: Instant) -> bool {
        // No profile, no looting: it is what says what to take. Our own body needs none.
        let own = self
            .autoplay
            .corpse
            .is_some_and(|(g, ..)| self.is_own_corpse(g));
        let Some(profile) = self
            .loot_profile()
            .or_else(|| own.then(|| std::sync::Arc::new(crate::profile::Profile::default())))
        else {
            return false;
        };
        // Already at one: wait for its contents, then empty it.
        if let Some((guid, since, allow, tries)) = self.autoplay.corpse {
            // The clock is on the opening, not on the emptying. Once
            // the corpse is open the character is taking from it an
            // item at a time, and asking the server to open it again
            // in the middle of that pulls the container out from under
            // the take in flight -- which is what "Source item not
            // found!" is.
            let opened = self
                .world
                .open_container
                .as_ref()
                .is_some_and(|(g, _)| *g == guid);
            // How long to keep at an open corpse is the loot rules' to say
            // (`ac_loot::run::KEEP_AT_IT`), counting only the time spent
            // at it, and they set a body that will not empty aside. This
            // used to give up first, forty-five seconds after the open was
            // asked for -- a Drudge pack fought off in between counted
            // too -- and wrote the body off for good with its loot still
            // on it, so the rules' own close could never be reached.
            // The server's walk to it has no way there (`server_walk_refused`): set aside at once.
            if !opened && self.server_walk_refused == Some(guid) {
                self.server_walk_refused = None;
                tracing::info!("autoplay: no way to corpse {guid:#010x}; leaving it");
                self.autoplay.let_go_of_corpse();
                self.stop_walking_to_loot();
                self.autoplay.set_aside_out_of_reach(guid, now);
                return false;
            }
            if !opened && now.duration_since(since) > allow && self.autoplay.cast_in_flight(now) {
                // A spell went out meanwhile, and the use was most likely
                // turned away as too busy: that is not the corpse refusing.
                // Wait for the cast, and do not count it as a try.
                self.autoplay.corpse = Some((guid, now, allow, tries));
                return true;
            }
            if !opened && now.duration_since(since) > allow {
                // How this ask came back, from where the character stands
                // now: nothing walks it while nothing comes back.
                let me = self.my_position();
                let away = self
                    .world
                    .objects
                    .get(&guid)
                    .and_then(|o| o.world_pos())
                    .zip(me)
                    .map_or(f32::INFINITY, |(at, me)| at.distance(me));
                let quiet = answered_with_nothing(away, since, self.use_done, self.told);
                let nothing_there = self.autoplay.nothing_came_back(quiet);
                self.autoplay.let_go_of_corpse();
                self.stop_walking_to_loot();
                // Opening a corpse asks the server to walk us to it,
                // and indoors that walk goes round corners. Giving up
                // once and never asking again left loot on the floor,
                // so ask again before writing it off.
                if tries < LOOT_TRIES {
                    tracing::info!(
                        "autoplay: corpse {guid:#010x} did not open; asking again ({tries})"
                    );
                    self.interact(guid);
                    self.autoplay.corpse = Some((guid, now, allow, tries + 1));
                    return true;
                }
                // Every ask, from within reach, came back with nothing: the
                // server has no such body. It let it go while the
                // character was out of sight and never said so (see
                // [`answered_with_nothing`]). Setting it aside only brought
                // the character back to ask again, and held the next fight
                // for it meanwhile, so it is forgotten the way its delete
                // would have had it. One the server still has but cannot
                // walk the character to answers the same way, and is no
                // more to be had; should the server describe it again, it
                // is back.
                if nothing_there {
                    tracing::info!(
                        "autoplay: corpse {guid:#010x} is not there any more; forgetting it"
                    );
                    self.forget_corpse(guid);
                    return false;
                }
                // Not "done with": set aside. A corpse belongs to
                // whoever killed it until it has rotted a while, so one
                // that will not open now may well open later, and
                // writing it off for good leaves a boss's loot on the
                // floor. It is tried again while it is still there.
                tracing::info!(
                    "autoplay: corpse {guid:#010x} will not open yet; trying again later"
                );
                self.autoplay.shelved.hold(guid, CORPSE_AGAIN, now);
                return false;
            }
            let open = self.world.open_container.clone();
            let Some((open_guid, items)) = open else {
                self.autoplay.say(Doing::Looting, "opening a corpse");
                return true;
            };
            if open_guid != guid {
                return true;
            }
            // What to ask about, what to take, in what order and when
            // to stop is decided in `ac-loot`, which knows nothing of
            // sockets or packs: it is handed the body and the character
            // standing over it and answers with one thing to do. The
            // judging stays here, where the profile and the character's
            // own skills are (see `corpse_now`).
            let at = self.corpse_now(guid, &items, &profile, since, now);
            let next = self.autoplay.loot_run.step(&at, now);
            // Any walk back to this body is over the moment the rules
            // stop asking for one (see the branch below).
            if !matches!(
                next.act,
                Some(ac_loot::Act::Approach) | Some(ac_loot::Act::Open)
            ) {
                self.stop_walking_to_loot();
            }
            match next.act {
                Some(ac_loot::Act::Approach) | Some(ac_loot::Act::Open) => {
                    // Out of reach of a body it is holding: the
                    // character drifted while it worked, or a fight came
                    // to it and moved it.
                    //
                    // The body is still open on the server, whatever the
                    // distance. ACE shuts a container when its viewer
                    // stops viewing it, when that viewer uses another,
                    // or on the container's own reset -- and a corpse
                    // has no reset interval. Shutting it here therefore
                    // gave a body the character was already holding back
                    // to everyone else standing over it, and the walk
                    // back had to win it again: fifty times in one
                    // nine-character run.
                    //
                    // So walk back still holding it, and put it down
                    // only once the character has really gone
                    // ([`HOLD_ON_WITHIN`]) or the walk cannot arrive.
                    let setting_off = self.autoplay.walking_to.map(|w| w.guid) != Some(guid);
                    let going_back = still_holding_at(at.away)
                        && !matches!(
                            self.walk_to_corpse(guid, &at.name, at.away, now),
                            Did::Blocked(_)
                        );
                    if going_back {
                        if setting_off {
                            tracing::info!(
                                "autoplay: corpse {guid:#010x} is {} m off; walking back to it \
                                 without shutting it",
                                at.away.round()
                            );
                        }
                        return true;
                    }
                    tracing::info!(
                        "autoplay: corpse {guid:#010x} is out of reach for good; letting it go"
                    );
                    self.close_container();
                    self.autoplay.let_go_of_corpse();
                    self.stop_walking_to_loot();
                    self.autoplay.say(Doing::Looting, next.saying);
                    return true;
                }
                Some(ac_loot::Act::Ask(ids)) => {
                    let n = ids.len();
                    self.appraise_many(ids);
                    self.autoplay.appraising = true;
                    self.autoplay.say(
                        Doing::Looting,
                        format!("looking over {n} of {} item(s)", items.len()),
                    );
                    return true;
                }
                Some(ac_loot::Act::Take(g)) => {
                    // What it is being taken for was settled when the
                    // lid came up; it is not asked again here, because
                    // asking again is how the two answers came to
                    // differ.
                    let lying = at.items.iter().find(|i| i.guid == g);
                    let took = lying.and_then(|i| i.took());
                    let why = lying.map(|i| i.why.clone()).unwrap_or_default();
                    if let (Some(action), Some(stats)) = (took, self.stats_of(g)) {
                        self.autoplay.tag_why(&stats, action, Some(&why));
                        if !self.is_own_corpse(guid) {
                            self.autoplay.ledger.mark_looted(&stats);
                            self.autoplay.off_corpses.push((g, action, now));
                        }
                    }
                    self.take(g);
                    self.autoplay.say(Doing::Looting, next.saying);
                    return true;
                }
                // Nothing to do yet: the rules are waiting on appraisals,
                // or on the things the corpse lists to be described. The
                // corpse stays open and in hand, and the rules' own clock
                // is still the limit. Reading this as done
                // closed a corpse the moment its items went off to be
                // appraised, marked it looted, and sent the character to the
                // next body -- which closed the first on the server and left
                // both, and everything worth taking on them, behind.
                None => {
                    self.autoplay.say(Doing::Looting, next.saying);
                    return true;
                }
                Some(ac_loot::Act::Close) => {
                    let done = matches!(next.did, crate::did::Did::Done);
                    // What it is for the others is judged on what is still
                    // on it, so before the lid goes down, and only for a
                    // body finished with (see `Autoplay::corpse_shut`).
                    let shut = if done {
                        self.shut_for(guid, &items, &profile)
                    } else {
                        ShutFor::default()
                    };
                    self.close_container();
                    // A body set aside is still this character's to come
                    // back to, however far off it fell.
                    if done {
                        self.forget_kill_spot(guid);
                        tracing::info!(
                            "{}",
                            shut_line(
                                &self.world.stats.name,
                                &at.name,
                                guid,
                                self.autoplay.loot_run.taken,
                                &self.names_of(&shut.done_for),
                                &self.names_of(&shut.left_for),
                                &self.names_of(&shut.stand_by),
                            )
                        );
                    } else {
                        tracing::info!(
                            "autoplay: corpse {guid:#010x} set aside; trying again later"
                        );
                    }
                    let left_for = self.names_of(&shut.left_for);
                    self.autoplay
                        .corpse_shut(guid, &next.did, next.left_for_weight, shut, now);
                    self.stop_walking_to_loot();
                    // Whom something is left for says why the others go on
                    // standing by a body this one has shut.
                    let saying = if left_for.is_empty() {
                        next.saying
                    } else {
                        format!("{}; left for {}", next.saying, left_for.join(", "))
                    };
                    self.autoplay.say(Doing::Looting, saying);
                    return true;
                }
            }
        }
        // Look for one nearby that we have not emptied.
        //
        // Mid-fight the loot waits: a corpse keeps for five minutes and
        // the thing hitting us does not. The exception is a corpse
        // about to rot, which is worth breaking off for because there
        // is no second chance at it.
        //
        // A cast in progress is different from a fight in progress: a
        // spell half thrown is wasted, and the corpse keeps for the
        // second it takes to finish. Whether the fight itself is worth
        // breaking off is not decided here any more -- the worth of
        // looting says that, and it rises as bodies age and pile up
        // (see `crate::steps`).
        // Only a cast at something still alive: the fight forgets a dead
        // target when it next runs, and while it waits for this very
        // body it does not run.
        let pressed = self
            .autoplay
            .casting_at()
            .and_then(|g| self.world.objects.get(&g))
            .is_some_and(|o| o.alive_or_unknown());
        let me = self.my_position();
        let Some(me) = me else { return false };
        // Kills go stale with the bodies they leave.
        self.autoplay
            .kill_spots
            .retain(|(_, t)| now.duration_since(*t) < CORPSE_LIFE);
        (self.autoplay.growth.sought_spots).retain(|(_, t)| now.duration_since(*t) < CORPSE_LIFE);
        // A corpse set aside is tried again once its wait is up, and its
        // wait is remembered until the corpse is gone (see
        // `Autoplay::forget_corpses_gone`).
        let objects = &self.world.objects;
        self.autoplay
            .forget_corpses_gone(|g| objects.contains_key(&g));
        // A body stood by for a fellow that is not coming is this
        // character's to open again, and one emptied long ago is forgotten.
        self.autoplay.stop_standing_by(now);
        self.autoplay.looted.forget_old(now);
        // When each corpse turned up, so the ones running out can be
        // emptied first. Noted by the housekeeping rather than here (see
        // [`Client::autoplay_watch_the_ground`]): a body this character
        // is standing off from never reaches this step, and a body it
        // never noted is for ever newly fallen.
        // A corpse no walk reaches is set aside and the next one picked, this tick.
        loop {
            let Some((left, away, guid, name)) = self.corpse_to_open(me, now) else {
                // Nothing left to go to, so any walk that was going to one is over: left
                // standing, it went on being said as a claim on a body given up on.
                self.stop_walking_to_loot();
                // A body stood off from only because it is one of the others' turn says so:
                // one character opens it while the rest stand by, and without a word that
                // reads as a hang.
                let room = self.room_for_loot();
                if let Some((corpse, who)) = self.turn_of_another(me, now, room) {
                    self.autoplay.note(format!("{corpse} is {who}'s turn"), now);
                }
                return false;
            };
            // Never mid-cast, unless the body will not be there when the
            // spell lands. Between casts a body opened under blows is gone to even so (the
            // player's rule, `can_open_under_blows`), and a spell on its way is let land first.
            let under_blows = self
                .world
                .objects
                .get(&guid)
                .is_some_and(|o| self.can_open_under_blows(o, me));
            if pressed && left > CORPSE_URGENT && !under_blows {
                return false;
            }
            if (pressed || self.under_attack()) && self.autoplay.cast_in_flight(now) {
                return false;
            }
            // Breaking off a fight means breaking it off. The server marks
            // a character swinging or shooting as busy and refuses to open
            // anything for it, so letting the attack run while walking to a
            // corpse buys "You're too busy" and nothing else -- the target
            // goes first, then the combat stance.
            self.let_go(Release::Targets);
            self.autoplay.armed_for = None;
            if self.combat {
                self.toggle_combat();
            }
            // Stand over it first (see [`CORPSE_REACH`]).
            if away > CORPSE_REACH {
                match self.walk_to_corpse(guid, &name, away, now) {
                    Did::Done => {}
                    Did::Blocked(why) => {
                        tracing::info!(
                            "autoplay: no way to corpse {guid:#010x} ({}); leaving it",
                            why.what
                        );
                        self.stop_walking_to_loot();
                        self.autoplay.set_aside_out_of_reach(guid, now);
                        self.autoplay
                            .say(Doing::Looting, format!("no way to {name}; leaving it"));
                        continue;
                    }
                    _ => return true,
                }
            }
            // Not while a spell is on its way: the server turns the use away
            // as too busy.
            if self.autoplay.cast_in_flight(now) {
                return true;
            }
            self.stop_walking_to_loot();
            // Opening a corpse is "using something", which ends a journey.
            self.remember_journey();
            self.interact(guid);
            self.autoplay.take_up_corpse(guid, now, loot_wait(away));
            self.autoplay.say(Doing::Looting, format!("looting {name}"));
            return true;
        }
    }

    /// The corpse to open next and how long it has left, how far off it is and its name: a
    /// pursued hunt's creature's body first (a_sought_body_is_opened_before_the_nearer_ones), then
    /// the one closest to rotting, then the nearest; hit lately, only one opened under blows.
    fn corpse_to_open(&self, me: glam::Vec3, now: Instant) -> Option<(Duration, f32, u32, String)> {
        let seen_at = &self.autoplay.corpse_seen;
        let room = self.room_for_loot();
        let sought = self.sought_body();
        // Hit lately, only a body opened under blows (`can_open_under_blows`), as the worth says.
        let hit = self.under_attack() && self.world.open_container.is_none();
        self.world
            .objects
            .values()
            .filter(|o| !hit || self.can_open_under_blows(o, me))
            // Not emptied, not set aside, something there is room for,
            // close by on this floor or where one of this character's
            // kills fell, not one of the others' to open, and not another
            // player's remains. The one rule every part of this asks, so
            // what the looting goes to and what the next fight waits on
            // cannot come apart (see [`Client::corpse_for_us`]).
            .filter(|o| self.corpse_for_us(o, me, now, room))
            .filter_map(|o| Some((o.world_pos()?.distance(me), o)))
            .map(|(d, o)| {
                let seen = seen_at.since(&o.guid).unwrap_or(now);
                let left = CORPSE_LIFE.saturating_sub(now.duration_since(seen));
                let it = sought == Some(o.guid)
                    || o.world_pos().is_some_and(|at| self.is_sought_corpse(at));
                (left, d, o.guid, o.name.clone(), it)
            })
            .min_by(|a, b| {
                let urgent = |l: Duration| l <= CORPSE_URGENT;
                (b.4)
                    .cmp(&a.4)
                    .then_with(|| urgent(b.0).cmp(&urgent(a.0)))
                    .then_with(|| a.1.total_cmp(&b.1))
            })
            .map(|(left, d, guid, name, _)| (left, d, guid, name))
    }
}

#[cfg(test)]
mod tests;
