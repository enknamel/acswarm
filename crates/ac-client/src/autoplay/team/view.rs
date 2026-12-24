use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::turns::{deal, Shut, Turn, CLAIM_STALE, SAME_MOMENT};
#[cfg(doc)]
use crate::autoplay::{called_to, Autoplay};
use crate::autoplay::{corpse_within_reach, skills_asked_of, Role};
use crate::Client;

/// The mate the fleet should be following instead of this character,
/// when this character leads a fellowship it founded and that mate has
/// one of its own: the second fellowship this character gives up (see
/// [`Client::autoplay_yield_fellowship`]).
///
/// A session learns of another fellowship from two words that have to
/// agree. The world's own record says who is in *this* fellowship,
/// first-hand (`members`). The board's row for each mate says whether
/// it is in *a* fellowship (`Mate::in_fellowship`), up to a round old.
/// A mate whose row says it is in one and whom the world does not list
/// is in another. Only the mate the settled roster says leads counts:
/// the leader of the team is the one to gather it, and a leader that
/// let itself be recruited into this fellowship instead is a working
/// party, not a rival. And only one whose session will do the
/// gathering: one playing on its own, or one that asked to lead. A
/// person standing in a fellowship of their own with autoplay off
/// would recruit nobody, and a fleet given up to them would stand
/// unfellowshipped.
pub(crate) fn rival_leader<'a>(view: &'a TeamView, members: &[u32]) -> Option<&'a Mate> {
    if !view.settled || view.leader {
        return None;
    }
    view.leader_mate()
        .filter(|m| m.in_fellowship && !members.contains(&m.guid) && (m.autoplay || m.leads))
}

/// What one of the others has told us about itself. The host fills this
/// in from the bus every frame (see `ac_plugin::team`); the rules here
/// only read it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mate {
    pub name: String,
    pub guid: u32,
    /// Its session index in its own process.
    pub session: usize,
    pub world: glam::Vec3,
    pub health: f32,
    pub role: Role,
    pub target: Option<u32>,
    pub target_name: String,
    pub in_fellowship: bool,
    /// Items it is short of, by buy-line name, and how many short. Named apart from an older
    /// build's `wants` (names only), whose rows still read: a field of another shape would not.
    pub short_of: Vec<(String, u32)>,
    /// Targets it has already debuffed.
    pub debuffed: Vec<u32>,
    /// The body it has open or is walking to, and how long it has been
    /// at that one: its claim on it. The others leave a claimed body
    /// alone (see [`TeamView::working`]). The age travels with the
    /// claim because it is the claimant's own clock that says whether
    /// the claim is still good, not the clock of whoever reads it.
    pub looting: Option<u32>,
    pub looting_for: Duration,
    /// True for the one that picks the targets.
    pub leader: bool,
    /// Its Life Magic as it stands, buffs counted: what decides who
    /// softens a hard target.
    pub life_magic: u32,
    /// It knows a vulnerability or an imperil it can cast right now.
    pub can_soften: bool,
    /// It fights with a weapon, which an imperil helps; spells ignore armour.
    pub hits_with_weapons: bool,
    /// It asked to lead (see `Team::lead`).
    pub leads: bool,
    /// It is flying (no-clip); followers fly too.
    pub flying: bool,
    /// It is in the air, flying freely or on a route's flown leg: one chasing it is not landed.
    #[serde(default)]
    pub aloft: bool,
    /// The cell it stands in: indoors (a hub, a dungeon) is somewhere
    /// a journey cannot be planned to from outside.
    pub cell: u32,
    /// Level and experience, total and unspent, as the sheet has them
    /// (0 before it arrives). The fleet view works XP an hour out of
    /// the total over time.
    pub level: i32,
    pub total_xp: i64,
    pub available_xp: i64,
    /// Stamina and mana as fractions of their maximum, like `health`.
    pub stamina: f32,
    pub mana: f32,
    /// Its rules are on: it plays on its own.
    pub autoplay: bool,
    /// It follows the leader about (`Team::follow`, and not leading).
    pub following: bool,
    /// Its Salvaging as it stands, buffs counted, and whether it carries
    /// an Ust: what decides who salvages for the team.
    pub salvaging: u32,
    pub has_ust: bool,
    /// How close to empty it is, what it still has to buy and what that
    /// will cost: what the party decides hunting and restocking from.
    pub supplies: crate::logistics::Supplies,
    /// The hunting ground it is on or heading for: landblock, where,
    /// and what it is called. What the party goes back to together
    /// after a trip to town.
    pub ground: Option<(u32, glam::Vec2, String)>,
    /// It is on its way somewhere, or keeping up with a leader that is
    /// (see `Client::on_its_way`). A party on the road walks past what its
    /// leader walks past and stops for what any of it on the road is
    /// fighting, so it neither scatters to fight nor walks off and leaves
    /// one of its own behind.
    pub on_its_way: bool,
    /// Its skills that its loot rules ask about (see
    /// `Profile::skills_asked`), as `(id, base, current, advancement)`:
    /// what another character needs to judge a body on its behalf (see
    /// [`Mate::wielder`]). Empty when its rules ask about none.
    pub skills: Vec<(u32, u32, u32, u32)>,
    /// What its active quests still want, less what it carries (`Client::quest_wants_left`).
    pub quest_wants: Vec<ac_loot::QuestWant>,
    /// The bodies it shut lately as emptied, and what each is for the
    /// others (see [`Shut`], [`Autoplay::shuts_to_say`]).
    pub shut: Vec<Shut>,
    /// How many bodies it opened first lately, within `DEAL_WINDOW`:
    /// its turns at the bodies (see [`TeamView::opens_first`]). Going back
    /// for what one of the others shut first and left for it is no turn.
    pub opened_first: u16,
    /// It opens bodies at all: it has loot rules to go by, and its pack is
    /// neither down to the slots kept for a counter's money nor past the
    /// server's wall (see `Client::opens_bodies`). One that does not is
    /// never dealt a body nor left anything on one: an Ust carrier with no
    /// loot profile never came, and the salvage left for it rotted.
    pub opens_bodies: bool,
    /// Its duty keeps it off bodies for now (`Client::duty`): the leader's deal passes it by.
    pub kept_off_bodies: bool,
    /// The names of what has attacked it lately (see
    /// `Autoplay::attacked_by`): what the leader's plan reads to give
    /// it the creature that is on it rather than the party's.
    pub hit_by: Vec<String>,
    /// What it says for an escort's jobs (`Client::squad_word`).
    pub squad: crate::autoplay::SquadWord,
    /// The group it is seated in (`Client::group_seat`), empty in none: who shares its board.
    pub group: String,
    /// When this process heard the row, which its place is as old as (`ac_plugin::team`); unsaid.
    #[serde(skip)]
    pub heard: Option<std::time::Instant>,
    /// A mate played in this process as its own `Client` stands this tick ([`Mate::see_live`]);
    /// `None` for one only heard on the board. Unsaid.
    #[serde(skip)]
    pub live: Option<Live>,
}

/// What a mate played in this process is doing this tick, read off its own `Client`, never the
/// board or the server (docs/movement-plan.md, a follower walks its leader's route).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    /// Its course, read for a leader only: the route its followers walk.
    pub course: Option<LiveCourse>,
    /// Its journey's step under way when its followers can take it after it: a portal, a recall
    /// or a gem (each then its own that lands alike, `Client::own_hop`).
    pub hop: Option<ac_world::trip::Step>,
    /// The portal its summon step has put in front of it, for its followers to use.
    pub summoned: Option<u32>,
    /// Walking its leader's route, it is taking his hop after him (`LeadTrack::hopping`).
    pub hopping: bool,
    /// Read for a follower only: its recalls and gems, what its leader's journey may use.
    pub recalls: Vec<ac_world::trip::Recall>,
    pub gems: Vec<ac_world::trip::Gem>,
    /// When the server last carried it off (PlayerTeleport): a portal gone through.
    pub teleported_at: Option<std::time::Instant>,
    /// Walking its leader's route, how far behind him along it (metres; a portal counts nothing).
    pub behind: Option<f32>,
    /// Read for a follower only: the quest flags it holds and its portal bars, what its leader's
    /// journey may use (`Client::party_means`). Flying every one always may.
    pub quests_done: Vec<String>,
    pub traveller: ac_world::portals::Traveller,
    /// Flying now (no-clip), on a route's flown leg or held in the air: its route there is flown.
    pub aloft: bool,
    /// Where its `/lifestone` lands, if learnt: a squad member with none learnt takes its escort's.
    pub stone: Option<ac_world::Place>,
}

/// A leader's course as its steering holds it (`ac_nav::steering::Course`).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveCourse {
    /// When it was planned: which course this is.
    pub planned: std::time::Instant,
    /// Where it was planned from: the start of its first leg.
    pub start: glam::Vec3,
    pub waypoints: Vec<ac_nav::routing::Waypoint>,
    /// The waypoint walked at.
    pub next: usize,
}

impl Mate {
    /// This mate as `c`, its session in this process, stands at `now`: place, cell and flight off
    /// the body, never the row's; with `course`, its course too, for its followers.
    pub fn see_live(&mut self, c: &Client, now: std::time::Instant, course: bool) {
        let Some(pl) = c.player.as_ref() else { return };
        self.world = pl.world_position();
        self.cell = pl.cell;
        self.flying = c.flies_freely();
        self.aloft = c.noclip();
        self.heard = Some(now);
        self.live = Some(c.live(course));
        // Its word and health are this tick's, never its row's a round old: an order is heard as
        // he gives it, and he decides on what each member has done, hovers at and has left.
        self.squad = c.squad_said();
        self.health = c.health_fraction();
    }

    /// The mate as the turns at a newly fallen body read it; `None` for
    /// one that would not open a body at all: played by hand, dead, not
    /// in the world yet, or not opening bodies ([`Mate::opens_bodies`]).
    pub fn turn(&self) -> Option<Turn> {
        (self.autoplay && self.health > 0.0 && self.guid != 0 && self.opens_bodies).then(|| Turn {
            guid: self.guid,
            world: self.world,
            looting: self.looting.is_some(),
            fighting: self.target.is_some(),
            room: !self.supplies.pack_full && !self.supplies.laden,
            opened: self.opened_first,
        })
    }

    /// Whether the mate could come for something left for it on a body at
    /// `at` (see [`called_to`]): it would open a body at all, it stands
    /// within reach of this one, and it has room to carry what is left.
    /// One at another body or fighting still could, once it is done. One
    /// dead, across the field, with no loot rules or a pack its own looting
    /// would not take from could not, and nothing is left waiting on it;
    /// nor on one gone from the board, which is not asked about at all.
    pub fn could_come_for(&self, at: glam::Vec3) -> bool {
        self.turn()
            .is_some_and(|t| t.room && corpse_within_reach(t.world, at))
    }

    /// The mate as a loot rule sees the character reading it: its level, the skills
    /// it said its rules ask about and its quests' wants; else only its name is asked.
    pub fn wielder(&self) -> crate::weapons::Wielder {
        crate::weapons::Wielder {
            level: self.level.max(0) as u32,
            skills: self.skills.clone(),
            quest_wants: self.quest_wants.clone(),
            ..Default::default()
        }
    }
}

/// Who leads among `mates`: the first by name of those that asked to,
/// else the first by name of all. `None` when nobody has a name.
pub fn leader_name<'a>(mates: impl Iterator<Item = &'a Mate> + Clone) -> Option<String> {
    let named = |lead_only: bool| {
        mates
            .clone()
            .filter(|m| !lead_only || m.leads)
            .map(|m| m.name.as_str())
            .filter(|n| !n.is_empty())
            .min()
            .map(str::to_string)
    };
    named(true).or_else(|| named(false))
}

/// The team as the host last saw it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TeamView {
    pub mates: Vec<Mate>,
    /// Whether this character is the one picking targets.
    pub leader: bool,
    /// What this character said about itself as the view was made (see
    /// `ac_plugin::team::describe`): what the others read it by, and so
    /// what the turns at a newly fallen body read it by too (see
    /// `Autoplay::ours_to_open`). `None` in a view nobody said anything
    /// into.
    pub me: Option<Mate>,
    /// The roster behind this view has stood unchanged for a full board
    /// round (see `ac_plugin::team::Settling`). Until it has, `leader`
    /// is only what this session knows so far: a session that has just
    /// come onto the team has heard nobody and leads a roster of one.
    /// The fellowship rules found or give up a fellowship on the leader
    /// flag only once the view has settled; everything else reads the
    /// flag as it comes.
    pub settled: bool,
}

impl TeamView {
    /// The team as `me` sees it: everyone else `heard`, and whether `me`
    /// leads. The leader is the character that asked to lead (the one
    /// played by hand), or else the one whose name sorts first, `me`
    /// included. What the session said about itself goes with it, so that
    /// the turns at a newly fallen body read it as the others read it.
    pub fn seen_by(me: &Mate, heard: impl Iterator<Item = Mate>) -> TeamView {
        // Groups do not mix: only `me`'s own group, or the ungrouped for one in none, is its team.
        let mut mates: Vec<Mate> = heard
            .filter(|m| !(m.name == me.name && m.guid == me.guid))
            .filter(|m| m.group == me.group)
            .collect();
        let first = leader_name(mates.iter().chain(std::iter::once(me)));
        let leader = first.as_deref() == Some(me.name.as_str());
        for m in &mut mates {
            m.leader = first.as_deref() == Some(m.name.as_str());
        }
        TeamView {
            mates,
            leader,
            me: Some(me.clone()),
            // Whether the roster has stood a round is the plugin's to say
            // (`ac_plugin::team`); a view read straight off the roster has not.
            settled: false,
        }
    }

    /// The one leading, if it is one of the others.
    pub fn leader_mate(&self) -> Option<&Mate> {
        self.mates.iter().find(|m| m.leader)
    }

    /// The target the team is on: the leader's, else the first anyone has.
    pub fn target(&self) -> Option<(u32, String)> {
        let leader = self
            .mates
            .iter()
            .find(|m| m.leader)
            .and_then(|m| m.target.map(|t| (t, m.target_name.clone())));
        leader.or_else(|| {
            self.mates
                .iter()
                .find_map(|m| m.target.map(|t| (t, m.target_name.clone())))
        })
    }

    /// Whether anyone has already landed the debuffs on `target`.
    pub fn debuffed(&self, target: u32) -> bool {
        self.mates.iter().any(|m| m.debuffed.contains(&target))
    }

    /// Whether one of the others has the body `guid` open or is on its
    /// way to it.
    ///
    /// The server hands a container to one viewer and refuses everyone
    /// else outright (ACE `Container.CheckUseRequirements`), so a body
    /// two characters want is a body one of them empties and the other
    /// asks about until it rots. Nine characters standing on one tile
    /// see the same bodies and rank them by the same rule, so without
    /// this they all open the same one: a nine-character run opened 41
    /// bodies 1,386 times, against 2.75 times each for one character
    /// hunting alone.
    ///
    /// A claim goes stale (`CLAIM_STALE`): one that never did would
    /// let a claimant that stalled lock a body for its whole life. One
    /// that has died is dropped at once rather than waited out: its
    /// client keeps saying what it was working, and the same board row
    /// that says so already says its health is nothing.
    pub fn working(&self, guid: u32) -> bool {
        self.mates
            .iter()
            .any(|m| m.health > 0.0 && m.looting == Some(guid) && m.looting_for < CLAIM_STALE)
    }

    /// Whether one of the others has a better claim on `guid` than this
    /// character's own, which has stood for `ours`; `me` is this
    /// character's player guid.
    ///
    /// Better is older. Two claims made within a board round of each
    /// other are the same moment -- each session ages its own claim on
    /// its own clock and hears the others' a board round late, so
    /// nothing finer than that can be told apart -- and there the lower
    /// player guid wins, which is an answer both sides reach.
    ///
    /// Without this a body two characters chose in the same tick was
    /// opened by neither: each heard the other's claim half a second
    /// later, each read it as "someone else has it", and each stood
    /// off, while the walk both had started went on being published as
    /// a claim until every claim in it aged out at once.
    pub fn outranks_our_claim(&self, guid: u32, ours: Duration, me: u32) -> bool {
        self.mates.iter().any(|m| {
            m.health > 0.0
                && m.looting == Some(guid)
                && m.looting_for < CLAIM_STALE
                && match m.looting_for.checked_sub(ours) {
                    Some(older) if older > SAME_MOMENT => true,
                    _ => ours.saturating_sub(m.looting_for) <= SAME_MOMENT && m.guid < me,
                }
        })
    }

    /// Whose turn it is to open the body `guid`, lying at `at`, `me` being
    /// this character as the others read it: the player guid of one of
    /// those standing over it.
    ///
    /// This is only for the moment before a claim can have reached the
    /// board -- the word goes out every half second and a body is
    /// chosen within a tick of falling -- and in that moment the fleet
    /// needs an answer every session reaches on its own. All of them work
    /// this one out of the same roster, so there is nothing to negotiate
    /// and nothing to vote on, which is how the leader is settled too
    /// (`ac_plugin::team`).
    ///
    /// Turns go round, a body a turn: the one that has opened the fewest
    /// bodies first lately ([`Mate::opened_first`]), and among those the
    /// first in the deal for this body ([`deal`]), so bodies falling
    /// together go to different characters. It used to be the lowest
    /// guid, which opened every body that fell while it stood over one
    /// and carried the whole party's loot.
    ///
    /// Best effort. Only one free to open it is dealt a turn: playing on
    /// its own, alive, in the world, standing over it, not at another body,
    /// not fighting, and with room in its pack. With nobody free in reach
    /// it is ours to walk to, as it is everyone's, since standing off from
    /// a body nobody will open leaves it lying. And the turn only holds
    /// for the first second (`CLAIM_SETTLE`): one dealt a body that does
    /// not claim it by then loses it to whoever is free first.
    ///
    /// That only holds while every session judges the same candidates,
    /// so this character passes the same tests as the others, reach among
    /// them. A body is owed to a character out to the fight radius when
    /// one of its own kills fell there, which is further than
    /// `LOOT_NEAR`: without the test on ourselves, a caster twenty-two
    /// metres off called a body its own while every mate's roster had it
    /// too far away to count, and two of them opened it in the same second.
    pub fn opens_first(&self, guid: u32, at: glam::Vec3, me: Turn) -> u32 {
        self.mates
            .iter()
            .filter_map(Mate::turn)
            .chain(std::iter::once(me))
            .filter(|t| !t.looting && !t.fighting && t.room)
            .filter(|t| corpse_within_reach(t.world, at))
            .min_by_key(|t| (t.opened, deal(guid, t.guid)))
            .map_or(me.guid, |t| t.guid)
    }

    /// The others a body this character empties is judged for as it is
    /// shut (see `Client::shut_for`): everyone in the world, or, while
    /// this character is in a fellowship (`fellows`, its members' player
    /// guids), its fellows only. One outside it is left to open the body
    /// or not by its own lights, as before.
    pub fn judged_at_a_shut<'a>(
        &'a self,
        fellows: Option<&'a [u32]>,
    ) -> impl Iterator<Item = &'a Mate> {
        self.mates
            .iter()
            .filter(move |m| m.guid != 0 && fellows.is_none_or(|f| f.contains(&m.guid)))
    }

    /// The mate nearest `me` that is short of something we could hand
    /// over, within `radius` metres.
    pub fn wanting(&self, me: glam::Vec3, radius: f32) -> Option<&Mate> {
        self.mates
            .iter()
            .filter(|m| m.short_of.iter().any(|(_, n)| *n > 0) && m.world.distance(me) <= radius)
            .min_by(|a, b| a.world.distance(me).total_cmp(&b.world.distance(me)))
    }

    /// The mate in the worst shape, for a healer.
    pub fn worst_hurt(&self) -> Option<&Mate> {
        self.mates
            .iter()
            .filter(|m| m.health > 0.0 && m.health < 1.0)
            .min_by(|a, b| a.health.total_cmp(&b.health))
    }
}

/// How long a character's own trail is kept: past a board round (`ac_plugin::team`, 500 ms).
const TRAIL_FOR: Duration = Duration::from_secs(2);

impl Client {
    /// A mate the world holds dead that says it is alive is alive: ACE tells a death to all near
    /// (PlayerKilled, Player_Death.cs:62-68) and a rising to none unasked; the team plugin calls
    /// this with each view (a_mate_risen_from_the_dead_is_protected).
    pub fn take_in_mates_alive(&mut self) {
        for m in (self.autoplay.team.mates.iter()).filter(|m| m.guid != 0 && m.health > 0.0) {
            let o = self.world.objects.get_mut(&m.guid);
            if let Some(o) = o.filter(|o| o.health.is_some_and(|h| h <= 0.0)) {
                o.health = Some(m.health);
            }
        }
    }

    /// Note where the body stands now on its trail (`Autoplay::trail`), the oldest past `TRAIL_FOR`
    /// let go.
    pub(crate) fn keep_trail(&mut self, now: std::time::Instant) {
        let Some(me) = self.my_position() else { return };
        let trail = &mut self.autoplay.trail;
        trail.push_back((now, me));
        while trail
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > TRAIL_FOR)
        {
            trail.pop_front();
        }
    }

    /// Where the body stood at `t`, by its trail: the last place before it, else the oldest.
    pub(crate) fn stood_at(&self, t: std::time::Instant) -> Option<glam::Vec3> {
        let trail = &self.autoplay.trail;
        let before = trail.iter().rev().find(|(at, _)| *at <= t);
        before.or(trail.front()).map(|(_, p)| *p)
    }

    /// Where `mate` stands from this character as its row says: the row's place against where the
    /// body stood when it was heard; a row a board round old at the one run rate is 15 m stale.
    pub(crate) fn offset_of(&self, mate: &Mate) -> Option<glam::Vec3> {
        let me = (mate.heard.and_then(|t| self.stood_at(t))).or(self.my_position())?;
        Some(mate.world - me)
    }

    /// What this character is doing this tick for a mate's view of it ([`Mate::see_live`]).
    pub fn live(&self, course: bool) -> Live {
        let follower = !course;
        let (recalls, gems) = match course {
            true => Default::default(),
            false => (self.castable_recalls(), self.carried_gems()),
        };
        let course = (self.steering.route.as_ref())
            .filter(|_| course)
            .map(|c| LiveCourse {
                planned: c.planned,
                start: c.start,
                waypoints: c.waypoints.clone(),
                next: c.next,
            });
        use ac_world::trip::Step;
        let hop = (self.travel_step()).filter(|s| {
            matches!(
                s,
                Step::Portal { .. } | Step::Recall { .. } | Step::Gem { .. }
            )
        });
        let track = self.autoplay.lead_track.as_ref();
        Live {
            course,
            hop: hop.cloned(),
            summoned: self.summoned_for_party(),
            hopping: track.is_some_and(|t| t.hopping),
            recalls,
            gems,
            teleported_at: self.teleported_at,
            behind: track.and_then(|t| t.gap),
            quests_done: if follower {
                self.travel.quests_done.clone()
            } else {
                Vec::new()
            },
            traveller: self.traveller(),
            stone: self.bound_stone(),
            aloft: self.noclip(),
        }
    }

    /// The walk to `mate`, to within `within`: where the world shows it, else where the team says
    /// (its cell, or the block under it when the team names none).
    pub(crate) fn mate_goal(&self, mate: &Mate, within: f32) -> crate::Goal {
        // One played here is where its own body stands, not where the server last relayed it.
        if mate.live.is_none() && self.world.objects.contains_key(&mate.guid) {
            return crate::Goal::Near {
                guid: mate.guid,
                within,
            };
        }
        let place = match mate.cell {
            0 => self.place_at(mate.world),
            cell => ac_world::Place {
                at: mate.world,
                cell,
            },
        };
        crate::Goal::At { place, within }
    }

    /// This character's skills that its loot rules ask about, for the
    /// others to judge a body on its behalf (see [`Mate::skills`]).
    pub fn skills_its_rules_ask_about(&self) -> Vec<(u32, u32, u32, u32)> {
        let asked = self
            .loot_profile()
            .map(|p| p.skills_asked())
            .unwrap_or_default();
        if asked.is_empty() {
            return Vec::new();
        }
        skills_asked_of(&self.wielder(), &asked)
    }

    /// Whether this character opens bodies at all: it has loot rules to go
    /// by, and a pack its looting takes from (see
    /// `Autoplay::corpse_waiting`). What it says about itself as
    /// [`Mate::opens_bodies`].
    pub fn opens_bodies(&self) -> bool {
        let room = self.room_for_loot();
        self.loot_profile().is_some() && !room.pack_low && !room.past_the_wall
    }
}
