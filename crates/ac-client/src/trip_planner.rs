//! Journeys planned off the frame thread. A few threads a process take each question a session
//! asks of [`ac_world::trip`]; the frame asks again until the answer is in ([`TripPlanner::ask`]),
//! holding meanwhile and saying it is working out a way. An answer is kept by the question and
//! where it was asked from, to within [`ANSWER_REACH`]: one planned from elsewhere is not followed.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ac_world::trip::{self, Gem, NoWalk, Prefs, Recall, Trip, Ways};
use ac_world::Place;
use glam::Vec2;

/// Planner threads a process: a Hizk Ri board asks hundreds of 6-450 ms plans (sampled live).
const THREADS: usize = 2;
/// Metres: a question asked from within this square of where it was planned shares the answer.
const ANSWER_REACH: f32 = 20.0;
/// A question not asked again this long is dropped unplanned: the asker chose meanwhile.
const UNASKED: Duration = Duration::from_secs(3);
/// An answer not asked for this long is forgotten.
const KEEP: Duration = Duration::from_secs(60);
/// A plan sent this long ago and not answered is taken as lost (its thread gone) and sent again.
const LOST: Duration = Duration::from_secs(120);
/// How often the kept answers are swept of those no longer asked for.
const SWEEP_EVERY: Duration = Duration::from_secs(5);

/// A journey still being planned on a planner thread: asked again, it is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Working;

/// No standing portals and no NPC ways: what a question with none asks with.
pub(crate) static NO_WAYS: Ways = Ways {
    portals: Vec::new(),
    npcs: Vec::new(),
};

/// One question of the trip planner: `trip::plan_with_ways`' inputs, each of `prefs` tried in
/// turn until one reaches the goal.
#[derive(Clone, Copy)]
pub(crate) struct TripAsk<'a> {
    pub from: Place,
    pub goal: Place,
    pub level: u32,
    pub quests: &'a [String],
    pub avoid: &'a [Vec2],
    pub no_walks: &'a [NoWalk],
    pub recalls: &'a [Recall],
    pub gems: &'a [Gem],
    pub prefs: &'a [Prefs],
    pub ways: &'a Ways,
}

impl<'a> TripAsk<'a> {
    /// A question with no refusals, recalls, gems or standing ways.
    pub(crate) fn bare(
        from: Place,
        goal: Place,
        level: u32,
        quests: &'a [String],
        prefs: &'a [Prefs],
    ) -> Self {
        TripAsk {
            from,
            goal,
            level,
            quests,
            avoid: &[],
            no_walks: &[],
            recalls: &[],
            gems: &[],
            prefs,
            ways: &NO_WAYS,
        }
    }

    /// The journey, planned here and now.
    pub(crate) fn plan(&self) -> Option<Trip> {
        self.prefs.iter().find_map(|&p| {
            trip::plan_with_ways(
                self.from,
                self.goal,
                self.level,
                self.quests,
                self.avoid,
                self.no_walks,
                self.recalls,
                self.gems,
                p,
                self.ways,
            )
        })
    }

    /// The question as one number: every input, and where it is asked from to [`ANSWER_REACH`].
    fn key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let from = self.from;
        let square = from.at.truncate() / ANSWER_REACH;
        (
            from.cell >> 16,
            from.is_indoors(),
            square.round().to_array().map(|v| v as i32),
        )
            .hash(&mut h);
        (self.goal.cell, self.goal.at.to_array().map(f32::to_bits)).hash(&mut h);
        (self.level, self.quests).hash(&mut h);
        for a in self.avoid {
            a.to_array().map(f32::to_bits).hash(&mut h);
        }
        // Small lists of plain values: their words are the cheapest whole key.
        format!(
            "{:?}{:?}{:?}{:?}",
            self.no_walks, self.recalls, self.gems, self.prefs
        )
        .hash(&mut h);
        for p in &self.ways.portals {
            let ends = [p.from, p.to].map(|v| v.to_array().map(f32::to_bits));
            (p.from_cell, p.to_cell, ends).hash(&mut h);
        }
        for n in &self.ways.npcs {
            (n.npc, n.item).hash(&mut h);
        }
        h.finish()
    }

    fn owned(&self) -> OwnedAsk {
        OwnedAsk {
            from: self.from,
            goal: self.goal,
            level: self.level,
            quests: self.quests.to_vec(),
            avoid: self.avoid.to_vec(),
            no_walks: self.no_walks.to_vec(),
            recalls: self.recalls.to_vec(),
            gems: self.gems.to_vec(),
            prefs: self.prefs.to_vec(),
            ways: self.ways.clone(),
        }
    }
}

/// [`TripAsk`] owned, sent to a planner thread.
struct OwnedAsk {
    from: Place,
    goal: Place,
    level: u32,
    quests: Vec<String>,
    avoid: Vec<Vec2>,
    no_walks: Vec<NoWalk>,
    recalls: Vec<Recall>,
    gems: Vec<Gem>,
    prefs: Vec<Prefs>,
    ways: Ways,
}

impl OwnedAsk {
    fn plan(&self) -> Option<Trip> {
        TripAsk {
            from: self.from,
            goal: self.goal,
            level: self.level,
            quests: &self.quests,
            avoid: &self.avoid,
            no_walks: &self.no_walks,
            recalls: &self.recalls,
            gems: &self.gems,
            prefs: &self.prefs,
            ways: &self.ways,
        }
        .plan()
    }
}

/// A question sent to the planner threads.
struct Job {
    key: u64,
    ask: OwnedAsk,
    /// When the asker last asked ([`stamp`]): one past [`UNASKED`] is dropped unplanned.
    asked: Arc<AtomicU64>,
    reply: Sender<Reply>,
}

/// A planner thread's answer: `None` when the question was dropped unplanned.
struct Reply {
    key: u64,
    trip: Option<Option<Trip>>,
}

/// Milliseconds since the process first asked, as the planner threads read an asker's clock.
fn stamp(at: Instant) -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let epoch = *EPOCH.get_or_init(Instant::now);
    at.saturating_duration_since(epoch).as_millis() as u64
}

/// The planner threads' line, started by the first question sent, so a process that never plans
/// a journey never pays for them.
static DESK: Mutex<Option<Sender<Job>>> = Mutex::new(None);

fn desk() -> Option<Sender<Job>> {
    let mut slot = DESK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(line) = slot.as_ref() {
        return Some(line.clone());
    }
    let (line, jobs) = std::sync::mpsc::channel::<Job>();
    let jobs = Arc::new(Mutex::new(jobs));
    let mut started = 0;
    for i in 0..THREADS {
        let jobs = jobs.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("trip-planner-{i}"))
            .spawn(move || plan_forever(&jobs));
        match spawned {
            Ok(_) => started += 1,
            Err(e) => tracing::warn!("trip planner: could not start a thread: {e}"),
        }
    }
    if started == 0 {
        return None;
    }
    *slot = Some(line.clone());
    Some(line)
}

/// Forget the threads' line, whose threads have all gone, so the next question starts them again.
fn desk_gone() {
    *DESK.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn plan_forever(jobs: &Mutex<Receiver<Job>>) {
    loop {
        let job = {
            let jobs = jobs.lock().unwrap_or_else(|e| e.into_inner());
            match jobs.recv() {
                Ok(job) => job,
                Err(_) => return,
            }
        };
        let since = stamp(Instant::now()).saturating_sub(job.asked.load(Ordering::Relaxed));
        let trip = (since <= UNASKED.as_millis() as u64).then(|| {
            let t0 = Instant::now();
            let planned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.ask.plan()));
            let trip = planned.unwrap_or_else(|_| {
                tracing::warn!(
                    "trip planner: the plan to {:?} panicked; no way",
                    job.ask.goal.at
                );
                None
            });
            tracing::debug!(
                "trip planner: to {:?} in {:#010x} planned in {:?}",
                job.ask.goal.at,
                job.ask.goal.cell,
                t0.elapsed()
            );
            trip
        });
        // The asker gone (its session closed) is no reason to stop.
        let _ = job.reply.send(Reply { key: job.key, trip });
    }
}

/// What a session asked and what came of it.
struct Kept {
    answer: Option<Option<Trip>>,
    /// When it went to the planner threads, while unanswered.
    sent: Option<Instant>,
    asked: Instant,
    /// [`Self::asked`] as the planner threads read it.
    stamp: Arc<AtomicU64>,
}

/// The trip planner's progress while a session waits on it, for the window and telemetry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Routing {
    /// Journeys being planned.
    pub plans: usize,
    /// How long, without a pause, there has been one.
    pub for_secs: f32,
}

impl Routing {
    /// "routing 3 (4 s)".
    pub fn words(&self) -> String {
        format!("routing {} ({:.0} s)", self.plans, self.for_secs.floor())
    }
}

/// What a session asked, what came of it, and since when it has waited.
#[derive(Default)]
struct Asked {
    kept: HashMap<u64, Kept>,
    /// Since when a question has been in flight without a pause.
    thinking_since: Option<Instant>,
    swept: Option<Instant>,
}

impl Asked {
    fn take_answers(&mut self, replies: &Receiver<Reply>, now: Instant) {
        while let Ok(Reply { key, trip }) = replies.try_recv() {
            if let Some(kept) = self.kept.get_mut(&key) {
                kept.sent = None;
                if trip.is_some() {
                    kept.answer = trip;
                }
            }
        }
        if self.in_flight(now) == 0 {
            self.thinking_since = None;
        }
    }

    /// Questions sent and not answered that are still asked.
    fn in_flight(&self, now: Instant) -> usize {
        let wanted = |k: &&Kept| now.saturating_duration_since(k.asked) < UNASKED;
        let live = |k: &&Kept| {
            k.sent
                .is_some_and(|t| now.saturating_duration_since(t) < LOST)
        };
        self.kept.values().filter(wanted).filter(live).count()
    }
}

/// A session's handle on the planner threads. Asked through `&self` (a cell inside): the quest
/// board asks from closures that hold the client shared.
pub struct TripPlanner {
    asked: std::cell::RefCell<Asked>,
    replies: (Sender<Reply>, Receiver<Reply>),
    /// Offline runs: each question is planned on the asking thread before it is answered.
    in_place: bool,
    /// Inside [`Client::planned_now`]: questions are answered at once.
    here: std::cell::Cell<bool>,
}

impl Default for TripPlanner {
    fn default() -> Self {
        TripPlanner {
            asked: Default::default(),
            replies: std::sync::mpsc::channel(),
            in_place: false,
            here: Default::default(),
        }
    }
}

impl crate::Client {
    /// The autoplay status as a window shows it: with the planning under way, so a wait on it
    /// reads as thinking ("working out a way to Zixki -- routing 3 (4 s)").
    pub fn shown_status(&self) -> String {
        match self.trip_planner.routing(Instant::now()) {
            Some(r) => format!("{} -- {}", self.autoplay.status, r.words()),
            None => self.autoplay.status.clone(),
        }
    }

    /// `f` with every journey it asks answered at once, planned on the frame unless the answer is
    /// in: a choice made once (a run's next counter, a button), with no later tick to take one on.
    pub(crate) fn planned_now<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let was = self.trip_planner.here.replace(true);
        let r = f(self);
        self.trip_planner.here.set(was);
        r
    }
}

impl TripPlanner {
    /// Offline runs only: questions are planned in place, as a live frame has its answer a frame
    /// or two later, so no test hangs on the threads' timing.
    #[cfg(any(test, feature = "testkit"))]
    pub fn plan_in_place(&mut self, in_place: bool) {
        self.in_place = in_place;
    }

    /// Whether questions are planned on the asking thread (offline runs).
    pub(crate) fn is_in_place(&self) -> bool {
        self.in_place
    }

    /// The journey `q` asks for, `None` when nothing reaches its goal; [`Working`] while it is
    /// planned on a planner thread, sent there the first time it is asked.
    pub(crate) fn ask(&self, q: &TripAsk<'_>) -> Result<Option<Trip>, Working> {
        self.answer(q, self.in_place || self.here.get())
    }

    /// [`Self::ask`] answered at once, planned on the frame unless the answer is in: for a choice
    /// made once, with no later tick to take an answer on.
    pub(crate) fn plan_now(&self, q: &TripAsk<'_>) -> Option<Trip> {
        self.answer(q, true).unwrap_or_else(|_| q.plan())
    }

    fn answer(&self, q: &TripAsk<'_>, here: bool) -> Result<Option<Trip>, Working> {
        let now = Instant::now();
        let mut asked = self.asked.borrow_mut();
        asked.take_answers(&self.replies.1, now);
        let key = q.key();
        let kept = asked.kept.entry(key).or_insert_with(|| Kept {
            answer: None,
            sent: None,
            asked: now,
            stamp: Arc::new(AtomicU64::new(0)),
        });
        kept.asked = now;
        kept.stamp.store(stamp(now), Ordering::Relaxed);
        if let Some(answer) = &kept.answer {
            return Ok(answer.clone());
        }
        if !here {
            if kept
                .sent
                .is_some_and(|t| now.saturating_duration_since(t) < LOST)
            {
                return Err(Working);
            }
            let job = Job {
                key,
                ask: q.owned(),
                asked: kept.stamp.clone(),
                reply: self.replies.0.clone(),
            };
            let sent = desk().is_some_and(|line| match line.send(job) {
                Ok(()) => true,
                Err(_) => {
                    desk_gone();
                    false
                }
            });
            if sent {
                kept.sent = Some(now);
                asked.thinking_since.get_or_insert(now);
                return Err(Working);
            }
        }
        let answer = q.plan();
        kept.answer = Some(answer.clone());
        Ok(answer)
    }

    /// Read the answers come in, and forget what is no longer asked; once a frame, so the
    /// progress shown ends with the last plan whether or not anything asks again.
    pub(crate) fn tick(&self) {
        let now = Instant::now();
        let mut asked = self.asked.borrow_mut();
        asked.take_answers(&self.replies.1, now);
        if asked
            .swept
            .is_none_or(|t| now.saturating_duration_since(t) >= SWEEP_EVERY)
        {
            asked.swept = Some(now);
            asked
                .kept
                .retain(|_, k| k.sent.is_some() || now.saturating_duration_since(k.asked) < KEEP);
        }
    }

    /// The planning under way for this session, if any is.
    pub fn routing(&self, now: Instant) -> Option<Routing> {
        let asked = self.asked.borrow();
        let plans = asked.in_flight(now);
        let since = asked.thinking_since?;
        (plans > 0).then(|| Routing {
            plans,
            for_secs: now.saturating_duration_since(since).as_secs_f32(),
        })
    }
}

#[cfg(test)]
mod tests;
