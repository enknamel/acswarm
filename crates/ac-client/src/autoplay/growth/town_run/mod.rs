pub(super) mod calls;
pub(super) mod counter;
pub(super) mod gift_calls;
pub(super) mod panel;
pub(super) mod vendor;

use std::time::{Duration, Instant};

use glam::Vec2;

#[cfg(doc)]
use self::counter::on_opening;
use self::panel::hand_has_let_go;
use self::vendor::{nearest_way, spot, Forecast, Stop};
use crate::autoplay::growth::needs::Need;
use crate::autoplay::growth::policy::restocks_as_a_party;
#[cfg(doc)]
use crate::autoplay::growth::road::on_the_way;
use crate::autoplay::growth::road::RETRY_AFTER;
use crate::autoplay::growth::{a_few, about, Growth};
use crate::autoplay::Doing;
use crate::logistics::Stage;
use crate::trip_planner::Working;
use crate::Client;

/// Standing this close to a vendor is close enough to use it: the
/// server walks the character the last stretch itself.
pub(super) const VENDOR_REACH: f32 = 35.0;

/// How close to stand before asking a counter to open. A vendor will
/// not trade with somebody across the room, and says so by telling the
/// character to walk there rather than by refusing.
pub(crate) const COUNTER_REACH: f32 = 3.0;

/// A vendor that does not answer a Use in this long is tried once more,
/// then left.
const VENDOR_OPEN_TIMEOUT: Duration = Duration::from_secs(12);

/// Longest the selling and buying at one counter's window may take, from the first act: a big
/// sale is a few dozen acts of one round trip each, and no act is asked for without end
/// (test: the_selling_at_a_counter_ends_on_its_own_clock).
const SELLING_TIMEOUT: Duration = Duration::from_secs(3 * 60);

/// How long after a counter turned the Use away as busy it is asked
/// over, once nothing of ours is in flight. ACE is busy with a cast
/// for its recoil only -- `IsBusy` is set in `FinishCast` and cleared
/// when the Ready motion ends, about a second later (`Player_Magic.cs`)
/// -- and this comfortably outlasts one. The cast slot alone cannot be
/// trusted for it: ACE answers the turned-away Use with a UseDone of
/// its own (`Player_Use.cs`, `TryUseItem`), and that frees the slot
/// here while the recoil that made the character busy is still
/// running.
const BUSY_REASK: Duration = Duration::from_secs(3);

/// How many times a Use turned away as busy is sent over before the
/// refusals are taken for the counter's own. A counter that keeps
/// saying busy with nothing of ours in flight is busy with something
/// this client does not track, and is left to the ordinary timeout.
pub(super) const BUSY_ASKS: u32 = 3;

/// How long to wait for the server to take the items sold, the
/// appraisals to come back, or the purchases to arrive.
const SETTLE: Duration = Duration::from_secs(5);

/// How long to leave it after a trip to town that bought and sold
/// nothing. Long enough that a character which cannot afford what it
/// needs goes back to earning instead of shuttling between counters.
const FUTILE_RUN_WAIT: Duration = Duration::from_secs(300);

/// How long a counter in reach but not yet seen is waited for before it is "not here" (seconds):
/// out of a portal the server describes the objects round the landing over the next moments.
pub(super) const DESCRIBED_WITHIN: Duration = Duration::from_secs(10);

/// How often a character that has stopped in town looks to see whether
/// its luck has changed.
const STOPPED_LOOK_EVERY: Duration = Duration::from_secs(5);

/// What a run to town is for, which decides which counter it goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Errand {
    /// To buy what the character is short of. A counter is chosen on
    /// what it stocks; what it pays for the loot carried along is a
    /// tiebreak, and with nothing on the list the nearest counter will
    /// do.
    Buy,
    /// To sell what is carried: a full or heavy pack, or loot tagged for
    /// a counter. A counter is chosen on what it pays for that, and one
    /// that buys none of it is never chosen -- that was the walk to a
    /// tailor with a pack of peas, and home again with the peas.
    Sell,
    /// To pack loose coin into MMDs at a counter that stocks them, the run's last stop: coin
    /// takes a slot per 25,000, and a run is for room (a_run_ends_packing_its_coin_into_notes).
    Notes,
}

impl Errand {
    /// Whether a trip with this forecast does what the errand is for.
    fn served_by(self, look: &Forecast) -> bool {
        match self {
            Errand::Buy => look.worth_going(),
            Errand::Sell => look.selling > 0,
            Errand::Notes => look.notes,
        }
    }
}

/// Where a town run stands.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Phase {
    /// Walking to the vendor.
    Going,
    /// The vendor was used; waiting for its stock. `busy` is when the
    /// counter last turned the Use away for our own doing -- a cast in
    /// the air, not the counter refusing -- and `asked_over` how many
    /// times the Use has gone out again for that (see [`on_opening`]).
    Opening {
        guid: u32,
        tries: u32,
        busy: Option<Instant>,
        asked_over: u32,
    },
    /// The pack's items are being appraised before the sale.
    Appraising,
    /// Selling. `sent` is what has gone over the counter and not yet
    /// left the pack -- nothing else is remembered, because what there
    /// is to sell is asked of the pack afresh every turn.
    Selling { sent: Vec<u32> },
    /// On the way to a quest giver at `at` (a visit), the `tries`th time.
    ToGiver {
        row: &'static ac_world::quests::Row,
        at: ac_world::Place,
        tries: u32,
    },
    /// Handing the giver its items: `taken` so far, the last give with the count carried then.
    HandingIn {
        row: &'static ac_world::quests::Row,
        at: ac_world::Place,
        giver: u32,
        taken: u32,
        last: Option<(Instant, u32)>,
        stalls: u32,
    },
    /// A call on an NPC a give rule names: on the way, the `tries`th time, then `handing` it over.
    Gift {
        gift: gift_calls::GiftCall,
        at: ac_world::Place,
        tries: u32,
        handing: bool,
    },
}

/// A run to town in progress.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Run {
    pub(super) vendor: String,
    pub(super) at: Vec2,
    pub(super) phase: Phase,
    /// When the phase began.
    pub(super) since: Instant,
    pub(super) last_sell: Option<Instant>,
    /// Where the run started. Later stops are looked for from every way
    /// out the character has; this is only the fallback for when its
    /// own position is not known.
    pub(super) town: Vec2,
    pub(super) stops: u32,
    /// How many items were sold at all the stops so far.
    pub(super) sold: u32,
    /// Why the run was made.
    pub(super) reason: String,
    /// What it is for: to sell, or to buy (see [`Errand`]).
    pub(super) errand: Errand,
    /// The vendors already called on this run, by position.
    pub(super) visited: Vec<Vec2>,
    /// When the walk to this counter was last planned again after
    /// something broke it off (see [`on_the_way`]).
    pub(super) walked_on: Option<Instant>,
    /// Journeys to this call that ended short and were planned again ([`counter::SHORT_ENDS`]).
    pub(super) short_ends: u8,
    /// On the walk up to the counter itself, which then judges getting there: the way up to one
    /// on a deck leaves its spot far behind round by the ramp.
    pub(super) walking_up: bool,
    /// The calls still to make after this one, in the order planned (see [`calls`]).
    pub(super) calls: Vec<calls::Call>,
    /// A pursued quest's call on its giver (`Client::start_quest_call`): kept with town runs
    /// off, and never futile.
    pub(super) for_quest: bool,
    /// The purse a counter on this run could not pay for a wanted ware from: the run buys on
    /// only with more, else it ends and the character hunts.
    pub(super) short_with: Option<u32>,
    /// The buy lines found full on leaving a counter this run, by name: each is stocked once.
    pub(super) stocked: Vec<String>,
    /// When the counter was first looked for in reach: absent then, it is waited for
    /// [`DESCRIBED_WITHIN`], as the server describes what stands round a teleport's landing.
    pub(super) looked_from: Option<Instant>,
}

/// What one turn of a run to town came to.
///
/// Autoplay only asks whether the run goes on. The vendoring panel's
/// Step asks more: it carries the run on until one act has gone out
/// and then holds, so a trip can be read a line at a time. An act is
/// something sent to the world -- a walk begun or planned again, a
/// counter used, the pack put up for appraisal, a pour, an armful, a
/// purchase -- or a walk on to the next counter. Waiting on the walk,
/// on the window, on the appraisals, on the counter's answer to the
/// last thing it was handed, and moving from one phase to the next
/// without sending anything, are not: a Step that lands on a wait
/// waits it out, and takes the act that follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Something went out.
    Acted,
    /// Nothing did; the world has not answered yet.
    Waited,
    /// The run is over.
    Over,
}

impl Turn {
    /// True while the run goes on, which is all autoplay's tick asks.
    pub fn goes_on(self) -> bool {
        self != Turn::Over
    }

    /// What leaving a counter came to: a walk to the next one begun, or
    /// the run over (see [`Client::grow_run_next`]).
    fn after_stop(goes_on: bool) -> Turn {
        if goes_on {
            Turn::Acted
        } else {
            Turn::Over
        }
    }
}

/// Who steps the run to town in progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    /// Autoplay's own tick, at its own pace.
    Autoplay,
    /// The vendoring panel, one act or one frame at a time.
    Hand,
}

/// How long after one run the next waits: nothing, since a recall makes the trip free, unless the
/// last run bought and sold nothing (`futile`), which a run that never reached its counter has.
fn wait_between_runs(futile: bool) -> Duration {
    if futile {
        FUTILE_RUN_WAIT
    } else {
        Duration::ZERO
    }
}

/// Whether a new town run is wanted now (`Client::run_wanted`), the decider's fact.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum RunWanted {
    /// None: nothing due, or held (the reason said once, `held_back`).
    #[default]
    Not,
    /// A pursued quest's giver to call on.
    Call,
    /// The mule first, for room for the pyreal; why the run goes after it.
    MuleFirst(String),
    /// A run to set off on, and why.
    Start(String),
}

impl Client {
    /// The town-run step: carry on the run under way, or start one that is due (`grow_town_run`).
    /// True when it acted. It outranks starting a fight (`steps::STEPS`), never a fight in hand.
    pub fn autoplay_town_run(&mut self, now: Instant) -> bool {
        let cfg = self.autoplay.config.growth.clone();
        if self.world.player_guid.is_none() {
            return false;
        }
        self.grow_settle(now, &cfg);
        // A run the vendoring panel is driving is the panel's to step,
        // and has the tick whether or not town runs are on: the
        // character is on a run, and nothing below -- the hunting, with
        // its patrols and roams -- walks it off the counter in the
        // middle of one. Held for a while with town runs on, it is
        // autoplay's again and stepped below; with them off, the panel
        // is the one thing running it, and the status line says so.
        if self.autoplay.growth.run_by_hand() {
            if !hand_has_let_go(self.autoplay.growth.hand_stepped, now) {
                return true;
            }
            if !cfg.town_runs {
                let vendor = self.autoplay.growth.run.as_ref().map(|r| r.vendor.clone());
                self.autoplay.say(
                    Doing::Shopping,
                    format!(
                        "the run to {} is held by the vendoring panel",
                        vendor.unwrap_or_default()
                    ),
                );
                return true;
            }
            self.autoplay.growth.by_hand = false;
            self.autoplay.note(
                "the vendoring panel let go of its run: autoplay takes it on",
                now,
            );
        }
        // A pursued quest's call on its giver goes with town runs off (`start_quest_call`).
        let for_quest = self.pursuit_call().is_some() || self.autoplay.growth.is_quest_run();
        (cfg.town_runs || for_quest) && self.grow_town_run(now, &cfg)
    }

    /// The order a stop's counter is looked for in, the first stop and every one after: the buy
    /// list first unless the pack is full or laden, then the loot: the buying counter takes what
    /// loot it buys too (a_run_buys_first_where_the_whole_list_is). One rule for every stop.
    pub(super) fn errands_for(&self, cfg: &Growth, needs: &[Need]) -> Vec<Errand> {
        let to_buy = needs.iter().any(|n| n.want > 0 && n.buyable);
        let to_sell = !self.salables(cfg).is_empty();
        let pressed = self.pack_low_on_room() || self.laden(cfg);
        match (to_sell, to_buy && !pressed, to_buy) {
            (true, true, _) => vec![Errand::Buy, Errand::Sell],
            (true, false, true) => vec![Errand::Sell, Errand::Buy],
            (true, false, false) => vec![Errand::Sell],
            (false, ..) => vec![Errand::Buy],
        }
    }

    /// The counter a stop goes to: the first of `errands` a counter answers, from every way out
    /// (`ways`), passing the counters this run has `visited`; [`Working`] while a journey to one
    /// is planned off the frame.
    pub(super) fn choose_stop(
        &mut self,
        cfg: &Growth,
        needs: &[Need],
        ways: &[(Vec2, String)],
        errands: &[Errand],
        visited: &[Vec2],
        now: Instant,
    ) -> Result<Option<(Errand, String, Vec2, Forecast)>, Working> {
        for &errand in errands {
            let stop = Stop { errand, visited };
            if let Some((vendor, at, look)) = self.pick_vendor(cfg, needs, ways, stop, now)? {
                return Ok(Some((errand, vendor, at, look)));
            }
        }
        Ok(None)
    }

    /// Whether the character is stuck: short of something it needs to
    /// go on hunting, with no money to buy it and nothing left to sell.
    ///
    /// This is the one thing it gives up over, and giving up means
    /// stopping in town rather than going back to the hunt: without
    /// supplies there is nothing to earn out there, and the shops,
    /// the party and the player are all here.
    fn stranded(&self, needs: &[Need], cfg: &Growth) -> bool {
        needs.iter().any(|n| n.urgent) && self.spendable() == 0 && self.salables(cfg).is_empty()
    }

    /// Say, once, why no run to town is being started, and answer that
    /// none is. There is nothing to see when a character stands about
    /// doing nothing, so this is how it explains itself.
    /// The last run achieved nothing: the next waits `FUTILE_RUN_WAIT`, or until there is more coin.
    fn mark_run_futile(&mut self, now: Instant) {
        let purse = self.spendable();
        let st = &mut self.autoplay.growth;
        st.last_run = Some(now);
        st.run_was_futile = true;
        st.futile_purse = purse;
    }

    /// [`Self::held_back`] by a clock only: the frame is marked, and a pursued buy waits for it.
    fn held_back_awhile(&mut self, why: impl Into<String>, now: Instant) -> bool {
        self.autoplay.growth.run_waits = Some(now);
        self.held_back(why)
    }

    fn held_back(&mut self, why: impl Into<String>) -> bool {
        let why = why.into();
        if self.autoplay.growth.held_back != why {
            // Said when the reason changes, not its count of seconds: why no run was made is
            // what a report of "he never went to town" needs, and it was debug only.
            let kind = |s: &str| {
                s.chars()
                    .filter(|c| !c.is_ascii_digit())
                    .collect::<String>()
            };
            if kind(&self.autoplay.growth.held_back) != kind(&why) {
                tracing::info!("no town run: {why}");
                self.events
                    .push(crate::Event::Noted(format!("no town run: {why}")));
            }
            self.autoplay.growth.held_back = why;
        }
        false
    }

    /// [`Self::held_back`], as a run not wanted.
    fn not_wanted(&mut self, why: impl Into<String>) -> RunWanted {
        self.held_back(why);
        RunWanted::Not
    }

    /// [`Self::held_back_awhile`], as a run not wanted.
    fn not_awhile(&mut self, why: impl Into<String>, now: Instant) -> RunWanted {
        self.held_back_awhile(why, now);
        RunWanted::Not
    }

    /// Whether a new run is wanted now, and why (`RunWanted`): the decider's fact, so a run is
    /// planned only when one would start, and every hold on one is here: the waits between runs,
    /// a pack with no slot, a quest under way, the party's mode. `with_call` asks a pursued
    /// quest's giver first.
    pub(crate) fn run_wanted(&mut self, now: Instant, cfg: &Growth, with_call: bool) -> RunWanted {
        // Stopped in town for want of money: it stays put. Something
        // has to change from outside -- coin or goods handed over, a
        // quartermaster's delivery -- and when it does it picks the
        // shopping straight back up.
        if self.autoplay.growth.stopped_in_town {
            if self
                .autoplay
                .growth
                .stopped_looked
                .is_some_and(|t| now.duration_since(t) < STOPPED_LOOK_EVERY)
            {
                return RunWanted::Not;
            }
            self.autoplay.growth.stopped_looked = Some(now);
            let needs = self.needs_now(now, cfg);
            if self.stranded(&needs, cfg) {
                return RunWanted::Not;
            }
            let st = &mut self.autoplay.growth;
            st.stopped_in_town = false;
            st.stopped_looked = None;
            st.run_was_futile = false;
            st.last_run = None;
            self.autoplay
                .note("something to spend again: shopping", now);
        }
        // A fight in hand, or a journey the growth rules did not plan, holds a new run back
        // (`decide::run_rank`).
        // A pursued quest's giver is called on at once, ahead of the waits between runs, once the
        // server's quest log has had its say: from the board before it, a stipend on cooldown was
        // set off for at every login (a_quest_call_waits_for_the_servers_quest_log).
        // A squad member calls only once its escort stands at the giver with it (section 10).
        // A giver refused lately is not called on again, whatever the pursuit's step still says.
        if with_call && self.quest_call(now).is_some() {
            return RunWanted::Call;
        }
        if !cfg.town_runs {
            return RunWanted::Not;
        }
        // A pursued quest's buy goes at once, as its giver's call does: no wait between runs.
        let quest_buy = self.pursued_buy();
        if quest_buy.is_some() && !self.is_quest_section_counted() {
            return self.not_awhile("a quest's buy waits for the server's quest log", now);
        }
        // After a run that came back with nothing, a wait: without it a character that cannot buy
        // what it needs walks between counters for ever. More coin than it had then ends the wait.
        if self.autoplay.growth.run_was_futile
            && self.spendable() > self.autoplay.growth.futile_purse
        {
            let st = &mut self.autoplay.growth;
            st.run_was_futile = false;
            st.last_run = None;
            self.autoplay
                .note("more coin than the last run had: shopping", now);
        }
        let wait = wait_between_runs(self.autoplay.growth.run_was_futile);
        if let Some(t) = self
            .autoplay
            .growth
            .last_run
            .filter(|t| quest_buy.is_none() && now.duration_since(*t) < wait)
        {
            let left = wait.saturating_sub(now.duration_since(t));
            let why = format!("{} s to wait since the last run", left.as_secs());
            return self.not_awhile(why, now);
        }
        if self.autoplay.growth.next_run.is_some_and(|t| now < t) {
            return self.not_awhile("waiting to try a vendor again", now);
        }
        // Loot for a counter: what a full or laden pack is sold of, and the only reason either is.
        let salables = self.salables(cfg);
        // Low on room, not out of it: a run that waited for the last slot
        // arrived with nowhere for the money to go. Full of what it keeps, a counter cannot help.
        let full = self.pack_low_on_room() && !salables.is_empty();
        // The player's rule: a run that sells loads the mule first, for room for the pyreal.
        let mule_first = self.is_mule_first(!salables.is_empty());
        if self.room_anywhere() == 0 && !mule_first {
            // No counter anywhere can pay out into a pack with no slot, and
            // buying needs one too: walking to one achieves nothing.
            self.autoplay.note(
                "no free slot in the pack: a counter has nowhere to put the money, \
                 so a slot has to be freed before anything can be sold",
                now,
            );
            return self.not_wanted("no free slot for a counter's money");
        }
        // A pack runs out of room two ways, and weight is the one that
        // creeps up unnoticed: slots stay free while the character
        // grows too heavy to lift anything, tidy anything, or move at
        // any speed. It is as good a reason to go and sell as a pack
        // with no slots left.
        //
        // Laden means the loot has filled the working limit, or has taken
        // the character to twice its capacity, or the server's wall
        // leaves no room for any more -- not merely that the character
        // is heavy. What it wears and keeps does not count towards the
        // limit: a counter cannot lighten that, and counting it sent a
        // character whose own gear filled the limit off to sell with
        // nothing to sell.
        let laden = self.laden(cfg) && !salables.is_empty();
        let needs = self.needs_now(now, cfg);
        // The player's rule: a pursued quest is left only when it cannot go on -- its own buy, a
        // pack the server lets take nothing more, or a supply its spells burn run out.
        if (self.is_pursuing() || self.kept_waiting().is_some()) && quest_buy.is_none() {
            // The wall only once Strength is known: no capacity is no burden known yet.
            let walled = self.burden().1 > 0 && self.burden_room() == 0;
            let packed = self.packs().for_a_take() == 0 || walled;
            // An escort's at its urgent level: his jobs park for it (`has_supplies_for_job`).
            let escort = self.autoplay.config.team.enabled
                && self.autoplay.config.team.role == crate::autoplay::Role::Escort;
            let out = (needs.iter()).any(|n| n.buyable && (n.have == 0 || escort && n.urgent));
            if !packed && !out {
                return self.not_wanted("a quest is under way");
            }
        }
        // On a team that restocks together, the party's mode decides:
        // one character does not walk off to a vendor while the rest
        // are fighting, and none of them stays behind when the party
        // has agreed to go. Alone, the older rule stands -- something
        // urgent, a pack with no room left, as much loot as it means
        // to carry, or loot enough tagged for a counter. Alone includes
        // a character set to restock together with nobody else on the
        // team, which is how Blargerton never went to sell.
        let party_mode = self.autoplay.growth.mode;
        let together =
            restocks_as_a_party(&self.autoplay.config.team, self.autoplay.team.mates.len());
        let urgent: Vec<&Need> = needs.iter().filter(|n| n.urgent).collect();
        // Why the run is made; which counter it goes to is `errands_for`'s, the same for every
        // stop. Any counter will do, however far: a recall makes the trip.
        let reason = if together {
            match party_mode.stage() {
                None => return self.not_wanted("the party is hunting"),
                // Only the runner walks to town; the rest hold their
                // place at the hunting ground and wait for it.
                Some(Stage::HandOver | Stage::Away | Stage::HandOut)
                    if self.autoplay.config.team.restock.plan
                        == crate::logistics::Plan::Quartermaster
                        && !self.is_quartermaster(cfg) =>
                {
                    return self.not_wanted("the quartermaster is doing the shopping")
                }
                Some(_) => {
                    let because = self.autoplay.growth.mode_because.clone();
                    if because.is_empty() {
                        "the party is restocking".to_string()
                    } else {
                        because
                    }
                }
            }
        } else if full {
            "the pack is full".to_string()
        } else if laden {
            "carrying as much as it means to".to_string()
        } else if let Some((title, name)) = quest_buy.as_ref().filter(|(_, name)| {
            let named = |n: &&Need| n.buyable && n.name.eq_ignore_ascii_case(name);
            urgent.is_empty() && needs.iter().any(|n| named(&n))
        }) {
            format!("for {title}: to buy {name}")
        } else if !urgent.is_empty() {
            // A supply run out comes before loot that adds up: the
            // counter with the arrows may stand further from a way out
            // than a second stop is allowed, and the loot is sold on
            // the way at whichever counter takes it (see
            // [`Self::grow_run_next`]).
            let short: Vec<&str> = urgent
                .iter()
                .filter(|n| n.buyable)
                .map(|n| n.name.as_str())
                .collect();
            format!("short of {}", a_few(&short))
        } else {
            let short: Vec<&str> = needs.iter().map(|n| n.name.as_str()).collect();
            let sale = match salables.len() {
                0 => String::new(),
                n => format!("; {n} thing(s) for a counter, sold on the next run"),
            };
            match self.autoplay.growth.after_mule.clone() {
                // Loaded, the run the mule was called for goes, though the pack reads full no more.
                Some(why) if !salables.is_empty() => why,
                _ => {
                    let why = format!("nothing urgent (short of {}{sale})", a_few(&short));
                    return self.not_wanted(why);
                }
            }
        };
        if mule_first {
            return RunWanted::MuleFirst(reason);
        }
        RunWanted::Start(reason)
    }

    /// Start a run when one is due, or carry the current one on: the decision is `run_wanted`'s.
    /// True while a run is in progress.
    pub(super) fn grow_town_run(&mut self, now: Instant, cfg: &Growth) -> bool {
        if self.autoplay.growth.run.is_some() {
            // A run the panel is driving never gets here: it keeps the
            // tick in [`Client::autoplay_grow`] without being stepped.
            return self.grow_run_step(now, cfg).goes_on();
        }
        let wanted = self.run_wanted(now, cfg, true);
        self.run_as_wanted(wanted, now, cfg)
    }

    /// A pursued quest's giver to call on now: once the server's quest log has had its say (from
    /// the board before it, a stipend on cooldown was set off for at every login:
    /// a_quest_call_waits_for_the_servers_quest_log); a squad member only once its escort stands at
    /// the giver with it (section 10); never a giver refused lately.
    fn quest_call(
        &self,
        now: Instant,
    ) -> Option<(&'static ac_world::quests::Row, ac_world::Place)> {
        let call = self.pursuit_call().filter(|_| self.may_call_on_giver());
        let call = call.filter(|(row, at)| !self.is_giver_refused(row, at, now));
        call.filter(|_| self.quests_synced(now))
    }

    /// Do what `run_wanted` said: call on the giver, load the mule first, or set off. True while
    /// acting.
    fn run_as_wanted(&mut self, wanted: RunWanted, now: Instant, cfg: &Growth) -> bool {
        let reason = match wanted {
            RunWanted::Not => return false,
            RunWanted::Call => {
                if let Some((row, at)) = self.quest_call(now) {
                    if self.start_quest_call(row, at, now) {
                        return true;
                    }
                    let line = self.pursuit.iter().find(|l| l.working);
                    let (id, title): (String, String) = line
                        .map(|l| (l.id.clone(), l.title.clone()))
                        .unwrap_or_default();
                    // What opens a way to the giver first, as for a fetch: the Qin Xikit tomb's
                    // Sarcophagus lies past the temple
                    // (the_sarcophagus_past_the_temple_is_worked_towards).
                    if !self.want_way_to((&id, &title), row.giver, at, now) {
                        self.hold_pursuit(&id, format!("no way to {}", row.giver), now);
                    }
                }
                let wanted = self.run_wanted(now, cfg, false);
                return self.run_as_wanted(wanted, now, cfg);
            }
            RunWanted::MuleFirst(reason) => {
                self.autoplay.muling.before_sale = true;
                self.autoplay.growth.after_mule = Some(reason);
                return self.held_back("the mule first, for room for the pyreal");
            }
            RunWanted::Start(reason) => reason,
        };
        let quest_buy = self.pursued_buy();
        let needs = self.needs_now(now, cfg);
        // Know before setting off whether the trip can achieve anything.
        // A counter with nothing the character needs, or nothing it can
        // pay for, is a walk to town and back for its own sake -- and
        // repeated, it is the party pacing between vendors for ever.
        //
        // One reason overrides it: a character with nothing to spend and nothing to sell goes
        // anyway, because town is where it stops ([`Self::stranded`]). A full pack is not one: a
        // counter that buys none of it empties nothing (a_full_pack_goes_only_to_a_counter_that_helps).
        let go_anyway = self.stranded(&needs, cfg);
        let errands = self.errands_for(cfg, &needs);
        match self.start_town_run(now, cfg, needs, reason, &errands, go_anyway) {
            Ok(true) => {
                // The next run's mule is looked for again.
                self.autoplay.growth.after_mule = None;
                self.autoplay.muling.missed = false;
                self.autoplay.muling.before_sale = false;
                // Ordered once, at the start, with no later tick to take an answer on: planned now.
                self.planned_now(|c| {
                    c.add_hand_ins(now);
                    c.add_gift_calls(now);
                });
                true
            }
            Ok(false) => {
                self.autoplay
                    .say(Doing::Shopping, "working out a way to a counter");
                true
            }
            Err(why) => {
                // Skipping the waits, a quest's buy would look for a counter every frame: its
                // pursuit is passed over instead, as a giver's call with no way is.
                let id = quest_buy.and(self.working_pursuit().map(|l| l.id.clone()));
                if let Some(id) = id {
                    self.hold_pursuit(&id, why.clone(), now);
                }
                self.held_back(why)
            }
        }
    }

    /// Set off for a counter: choose one (`choose_stop`, trying `errands` in
    /// order), plan the walk and open the run. `go_anyway` takes the trip whether
    /// or not the forecast says it is worth making. The throttles --
    /// how long since the last run, whether anything is urgent, whether
    /// the party agrees -- are the caller's: autoplay's tick applies
    /// them ([`Self::grow_town_run`]) and the vendoring panel does not
    /// ([`Self::town_run_by_hand`]). False, nothing set off, while a journey to a counter is
    /// planned off the frame: asked again, it goes on.
    fn start_town_run(
        &mut self,
        now: Instant,
        cfg: &Growth,
        needs: Vec<Need>,
        reason: String,
        errands: &[Errand],
        go_anyway: bool,
    ) -> Result<bool, String> {
        let Some(me) = self.my_position() else {
            return Err("not placed in the world yet".into());
        };
        let me = Vec2::new(me.x, me.y);
        // Underground, "nearest" is measured from where the character
        // will come up, not from where it is standing.
        //
        // A dungeon lies under the landblock it belongs to, so the
        // counter nearest a character in Holtburg Dungeon is one in
        // Holtburg -- a hundred metres away and a hundred metres of
        // rock in between. The way out is a recall, and a recall lands
        // somewhere particular; the shops worth considering are the
        // ones near *that*.
        let ways = self.ways_out(me);
        let Ok(picked) = self.choose_stop(cfg, &needs, &ways, errands, &[], now) else {
            return Ok(false);
        };
        let Some((errand, vendor, at, look)) = picked else {
            // Said with the count, so "nothing to sell" and "nothing anyone buys" differ.
            let selling = self.salables(cfg).len();
            let why = if errands == [Errand::Sell] && selling > 0 {
                format!("no counter buys any of the {selling} thing(s) for sale")
            } else {
                "no vendor to run to".to_string()
            };
            self.autoplay.note(why.clone(), now);
            // Futile, so the next look waits `FUTILE_RUN_WAIT` rather than searching every tick.
            self.mark_run_futile(now);
            return Err(why);
        };
        // Why this counter and not another, in the log. The choice is a
        // ring search outwards from `from`, taking the best shop in the
        // first ring with anything worth the walk, so the answer is
        // always some mixture of what it stocks and how far off it is.
        self.autoplay.note(
            format!(
                "{vendor} it is: {}; {} ({:.0} m from {})",
                look.why_it_was_picked(),
                look.route,
                nearest_way(&ways, at).1,
                nearest_way(&ways, at).2
            ),
            now,
        );
        if !go_anyway && !look.worth_going() {
            let why = format!("not worth a trip to {vendor}: {}", look.tell());
            self.autoplay.note(why.clone(), now);
            // Nothing to buy and nothing to sell is exactly what a
            // futile run comes home with, and the party reads it the
            // same way: this one is broke, carry on without it.
            self.mark_run_futile(now);
            return Err(why);
        }
        if !self.grow_travel(vendor::counter_place(at), VENDOR_REACH) {
            // Not the next one straight away: a character somewhere no
            // journey can start from would try every vendor in the
            // world, one a frame.
            let st = &mut self.autoplay.growth;
            st.skip_vendors.note(
                spot(at),
                &crate::did::Did::blocked("no way there from here"),
                now,
            );
            st.next_run = Some(now + RETRY_AFTER);
            let why = format!("no way to {vendor} from here");
            self.autoplay.note(why.clone(), now);
            return Err(why);
        }
        let st = &mut self.autoplay.growth;
        st.drop_ground_walk();
        st.needs = needs;
        st.by_hand = false;
        st.window_unwanted = None;
        st.run = Some(Run {
            vendor: vendor.clone(),
            at,
            phase: Phase::Going,
            since: now,
            last_sell: None,
            town: at,
            stops: 1,
            sold: 0,
            reason: reason.clone(),
            errand,
            visited: vec![at],
            walked_on: None,
            short_ends: 0,
            walking_up: false,
            calls: Vec::new(),
            for_quest: false,
            short_with: None,
            stocked: Vec::new(),
            looked_from: None,
        });
        self.autoplay.say(
            Doing::Shopping,
            format!(
                "{reason}: going to {vendor} ({}) -- {}",
                about(at.distance(me)),
                look.tell()
            ),
        );
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
