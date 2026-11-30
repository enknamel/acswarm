use std::time::Instant;

use super::melee::GIVE_UP_FOR;
use crate::autoplay::{Fight, Role, Style};
use crate::dodge::How;
use crate::{Client, Stance};

/// Whether `name` contains any of `list`, case-insensitively. An empty
/// list matches nothing.
pub fn name_matches(name: &str, list: &[String]) -> bool {
    let name = name.to_lowercase();
    list.iter()
        .any(|w| !w.trim().is_empty() && name.contains(&w.trim().to_lowercase()))
}

/// Whether a creature called `name` is one to fight.
pub fn wanted_target(name: &str, f: &Fight) -> bool {
    if name_matches(name, &f.avoid) {
        return false;
    }
    f.only.iter().all(|w| w.trim().is_empty()) || name_matches(name, &f.only)
}

/// How much of a fight to let go of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    /// The spell's target only. A swing keeps `Client::attack_target`,
    /// which the server goes on driving until it is told otherwise.
    Cast,
    /// Both targets, while the engagement stands: another rule has this tick.
    Targets,
    /// Both targets and the engagement: this fight is over. What was
    /// already sent stands; the character goes on to the next one.
    Fight,
    /// Everything `Fight` lets go, and the spell still in the air with
    /// it: the character is being told to stop fighting rather than to
    /// change targets (`stop_fight_cast`).
    Stop,
    /// The engagement and the spell's target, keeping the swing's. Only
    /// the Academy's turn towards a corpse lets go this far.
    Engagement,
}

impl Client {
    /// Whether there is a fight to be had where the character stands:
    /// something it would take on within its fight radius, or one it has
    /// already joined.
    ///
    /// This is what says a spot has gone quiet, and it reads the world
    /// rather than the status line (see
    /// `Client::autoplay_watch_the_ground`).
    pub(crate) fn a_fight_in_sight(&mut self, now: Instant) -> bool {
        // Measured before anything is answered and on every tick, not
        // only the ones that reach the scan: the fight's scorer reads
        // the answer out of `Autoplay::nearest_fight` and cannot take
        // it itself (see [`Self::nearest_fight`]).
        let nearest = self.nearest_fight(now);
        self.autoplay.nearest_fight = nearest;
        // What an escort at its source, or standing idle, hands the tick to the fight row for:
        // never a creature in sight its pick refuses
        // (an_escort_at_its_source_hands_no_tick_to_a_fight_it_will_not_pick).
        let at_source = self.escort_job().is_some() && self.is_at_source();
        self.autoplay.fight_to_pick =
            nearest.is_some() && (at_source || self.is_escort_standing()) && {
                let (cfg, underground) = (self.autoplay.config.fight.clone(), self.underground());
                self.fight_choices(&cfg, underground, now)
                    .is_some_and(|c| !c.candidates.is_empty())
            };
        // Not in the world yet: nothing to say about the ground, and
        // nothing that should start a clock running on it.
        if self.my_position().is_none() {
            return true;
        }
        // A fight already joined counts wherever it has led. A creature
        // chased past the radius is still a fight, and walking off to
        // look for one in the middle of it is not looking for a fight.
        self.is_fight_joined() || nearest.is_some()
    }

    /// Whether a fight is joined, swung or cast: its target known alive, wherever it has led.
    pub(crate) fn is_fight_joined(&self) -> bool {
        self.attack_target
            .or_else(|| self.autoplay.casting_at())
            .and_then(|g| self.world.objects.get(&g))
            .is_some_and(|o| o.known_alive())
    }

    /// How far off the nearest creature this character would take on is
    /// (see [`Self::would_fight`]), within its fight radius; `None`
    /// when there is none.
    ///
    /// Every session pays for this on every tick, so the cheap question
    /// -- is it near enough -- is asked first, and the answer is kept:
    /// the fight's and the summoning's scorers each read it twice a
    /// tick (weighed, then re-checked before the step runs), and taking
    /// it four times over is four passes across the object map for
    /// every session in the process.
    ///
    /// The whole of [`Self::would_fight`] is asked, not a predicate or
    /// two of it. What the scan is for is the distance to a fight the
    /// character is actually going to have, and the ones left out are
    /// not a nicety: a creature this character summoned is the commonest
    /// object at its feet (`summon` is on by default), another player
    /// carries the creature item type in this world model, and a
    /// creature it has given up reaching goes on standing beside it.
    /// Every one of those would pin the distance near zero and turn the
    /// curve the scorer draws into a constant.
    fn nearest_fight(&mut self, now: Instant) -> Option<f32> {
        let me = self.my_position()?;
        let underground = self.underground();
        let cfg = &self.autoplay.config.fight;
        self.world
            .objects
            .values()
            .filter_map(|o| {
                let away = o.world_pos()?.distance(me);
                (away <= cfg.radius).then_some((o, away))
            })
            .filter(|(o, _)| self.would_fight(o, cfg, underground, now))
            .map(|(_, away)| away)
            .min_by(f32::total_cmp)
    }

    /// Whether a creature this character summoned is already on `guid`:
    /// its fight, and the character's to finish. Read off what the pet
    /// last walked at, which outlasts the position reports of the walk.
    pub(super) fn a_pet_is_on(&self, guid: u32) -> bool {
        let Some(me) = self.world.player_guid else {
            return false;
        };
        self.world
            .objects
            .values()
            .any(|o| o.pet_owner == me && o.walked_at == Some(guid))
    }

    /// How this character is fighting right now: what its hands give.
    pub fn fighting_style(&self) -> Style {
        match self.combat_stance() {
            Stance::Melee => Style::Melee,
            Stance::Missile => Style::Missile,
            Stance::Magic => Style::Magic,
        }
    }

    /// Let the fight go, as far as `how` says. Giving up on the creature
    /// for a while is `give_up_target`, which is this plus the list.
    ///
    /// Only `Release::Stop` reaches the spell already sent. Losing it
    /// costs the spell, so a rule that goes on fighting -- a re-target,
    /// a creature given up on -- is better off letting it land
    /// (`stop_fight_cast`).
    pub fn let_go(&mut self, how: Release) {
        if !matches!(how, Release::Cast | Release::Engagement) {
            self.attack_target = None;
        }
        self.autoplay.casting_at = None;
        self.autoplay.keep_off = Default::default();
        if matches!(how, Release::Fight | Release::Stop | Release::Engagement) {
            self.autoplay.engaged = None;
            self.autoplay.closing = None;
        }
        if matches!(how, Release::Stop) {
            // A front end's stop, with no tick of its own to read the
            // clock from.
            self.stop_fight_cast(Instant::now());
        }
    }

    /// Test-only: hold a fight the way a caster in one holds it, so what
    /// a front end's stop lets go can be read from outside the crate.
    #[cfg(any(test, feature = "testkit"))]
    pub fn take_up_fight(&mut self, guid: u32) {
        self.attack_target = Some(guid);
        self.autoplay.casting_at = Some(guid);
        self.autoplay.engaged = Some((guid, Instant::now(), 1.0));
        self.autoplay.closing = Some((guid, 1.0));
    }

    /// Test-only: what of a fight is still held -- the swing's target,
    /// the spell's, the engagement, the closing walk.
    #[cfg(any(test, feature = "testkit"))]
    pub fn fight_held(&self) -> (bool, bool, bool, bool) {
        (
            self.attack_target.is_some(),
            self.autoplay.casting_at.is_some(),
            self.autoplay.engaged.is_some(),
            self.autoplay.closing.is_some(),
        )
    }

    /// Let the target go and leave it alone for [`GIVE_UP_FOR`], saying
    /// why once.
    pub(crate) fn give_up_target(&mut self, guid: u32, why: &str, now: Instant) {
        let name = self.world.name_or_hex(guid);
        self.autoplay
            .note(format!("giving up on {name}: {why}"), now);
        self.autoplay.given_up.expire(now, GIVE_UP_FOR);
        self.autoplay.given_up.mark(guid, now);
        self.let_go(Release::Fight);
    }

    /// The attack this character is about to make at `guid`, for the
    /// sight test: out of `ready` the spell the cast would throw at that
    /// creature, the wielded launcher's shot, or a swing.
    ///
    /// `stance` is what is in the character's hands, and
    /// `Client::missile` is not: that is the combat mode the server has
    /// been told about, which a caster's magic stance clears and which
    /// an archer has not entered before its first shot of a fight.
    ///
    /// The spell is named per creature by the very fn the cast chooses
    /// with (`autoplay_fight_with_spells`), so the flight tested and the
    /// flight thrown are one answer. `None` when a caster can name no
    /// spell: there is no attack to test, and no `How` says so -- a
    /// `How::Melee` would name a swing it cannot make and a reach it
    /// does not have (`Client::attack_range`).
    fn attack_kind(&self, stance: Stance, ready: &[u32], guid: u32) -> Option<How> {
        match stance {
            Stance::Magic => self.kill_in_hand(guid, ready).map(|k| How::Spell(k.attack)),
            Stance::Missile => Some(How::Missile),
            Stance::Melee => Some(How::Melee),
        }
    }

    /// Whether the fight in hand goes on, asked by the swing and the spell alike: not gone (see
    /// [`Self::fight_target_gone`]) nor left behind on the road; never where the leader stands.
    pub(super) fn can_keep_target(&mut self, guid: u32, underground: bool, now: Instant) -> bool {
        !self.fight_target_gone(guid, underground)
            && !self.left_behind_on_the_road(guid, now)
            && !self.is_sought_instead(guid, underground, now)
    }

    /// Whether [`Self::can_keep_target`] would let `guid` go as soon as it is taken: left behind on
    /// the road, or a pursued quest's creature wanted instead (test: a_creature_left_behind_on_the_road_is_not_picked).
    fn is_dropped_at_once(&self, guid: u32, underground: bool, now: Instant) -> bool {
        self.road_fight_end(guid).is_some_and(|(over, _)| over)
            || self.is_sought_instead(guid, underground, now)
    }

    /// Whether a pursued quest's creature in `cfg.radius` would be fought while `guid`, not one,
    /// is: it is let go for it (the Dull Aetherium Ore Stockpile left among its troopers).
    pub(crate) fn is_sought_instead(&self, guid: u32, underground: bool, now: Instant) -> bool {
        let st = &self.autoplay.growth;
        if st.pursuit_sought.is_empty() && st.pursuit_road.is_empty() {
            return false;
        }
        let sought = |g: u32| {
            let o = self.world.objects.get(&g);
            o.is_some_and(|o| self.is_sought(o.weenie_class_id))
        };
        let (Some(me), false) = (self.my_position(), sought(guid)) else {
            return false;
        };
        let cfg = &self.autoplay.config.fight;
        self.world.objects.values().any(|o| {
            self.is_sought(o.weenie_class_id)
                && o.world_pos()
                    .is_some_and(|at| at.distance(me) <= cfg.radius)
                && self.would_fight(o, cfg, underground, now)
        })
    }

    /// The nearest [`Self::would_fight`] allows in `cfg.radius`, a pursued quest's first, then one
    /// the attack reaches; a follower's is by its leader or hitting it, else none (`follow` gets it).
    pub(crate) fn pick_target(&mut self, cfg: &Fight, now: Instant) -> Option<u32> {
        let Choices {
            me,
            candidates,
            on_mates,
            source,
        } = {
            let underground = self.underground();
            self.fight_choices(cfg, underground, now)?
        };
        // What cannot be judged yet is asked about, not attacked.
        self.ask_about_strangers(me, cfg);
        // With nothing to choose between, the sight test cannot change
        // the answer, and `ready_spells` walks the packs: it is not paid
        // to rank one creature, or none.
        if candidates.len() < 2 {
            return candidates.first().map(|(g, _)| *g);
        }
        self.rank_choices(cfg, me, candidates, &on_mates, &source)
    }

    /// What `pick_target` chooses between, before ranking; None with nowhere to stand or none.
    fn fight_choices(&self, cfg: &Fight, underground: bool, now: Instant) -> Option<Choices> {
        let me = self.my_position()?;
        // An escort on a job fights nothing on the road, healing instead (squad-design.md rule 1);
        // at its source only the sought creatures and what is after the party.
        let escorting = self.escort_job().is_some();
        // Standing idle for the squad, he fights back: what attacks him, nothing else.
        let standing = self.is_escort_standing() && !self.is_at_source();
        if escorting && !self.is_at_source() && !standing {
            return None;
        }
        let source: Vec<u32> = self.job_errand().map(|e| e.hunt).unwrap_or_default();
        // A follower fights beside its leader, not wherever a monster happens to be. Not in the
        // academy, whose tasks (a reflex) come before following: the task's creature is the fight.
        let leader_at = self
            .followed_leader()
            .filter(|_| !self.autoplay.academy.active)
            .map(|m| m.world);
        let fight_radius = self.autoplay.config.team.fight_radius.max(1.0);
        let candidates: Vec<(u32, glam::Vec3)> = self
            .world
            .objects
            .values()
            .filter(|o| self.would_fight(o, cfg, underground, now))
            // Nor one the fight in hand would let go at once: picked and dropped each tick, two
            // troopers left behind on the road had him turn between them for 90 s.
            .filter(|o| !self.is_dropped_at_once(o.guid, underground, now))
            .filter_map(|o| {
                let at = o.world_pos()?;
                // Or hitting the character: a fight it is in, not one it chooses, as
                // `area_allows`, `passing_by` and `a_critter` each carve out too.
                let near_leader = leader_at.is_none_or(|l| at.distance(l) <= fight_radius)
                    || self.hit_lately_by(&o.name);
                (at.distance(me) <= cfg.radius && near_leader).then_some((o.guid, at))
            })
            .collect();
        let on_mates = self.after_squad(&candidates);
        // A pickup or hand-in errand, not a hunt: what is about it is not his to fight.
        let errand = self.job_errand().is_some_and(|e| e.hunt.is_empty());
        let candidates: Vec<(u32, glam::Vec3)> = if standing {
            let attacking =
                |g: &u32| (self.world.objects.get(g)).is_some_and(|o| self.hit_lately_by(&o.name));
            candidates
                .into_iter()
                .filter(|(g, _)| attacking(g))
                .collect()
        } else if escorting {
            // At an errand he clears, only what is on him or a member, never what stands idle
            // about it (the user: he barely fights there); a hit by name is any of that name.
            let mine = self.world.player_guid;
            let on_me = |o: &ac_world::WorldObject| match errand {
                true => crate::autoplay::team::hover::is_on(o, mine),
                false => self.hit_lately_by(&o.name),
            };
            let kept = |g: &u32| {
                self.world.objects.get(g).is_some_and(|o| {
                    source.contains(&o.weenie_class_id) || on_mates.contains(g) || on_me(o)
                })
            };
            // Clearing a pickup or hand-in, only what stands near it (`errand_held_to`).
            let near = |at: &glam::Vec3| !self.is_far_from_errand(*at);
            (candidates.into_iter())
                .filter(|(g, at)| kept(g) && near(at))
                .collect()
        } else {
            candidates
        };
        Some(Choices {
            me,
            candidates,
            on_mates,
            source,
        })
    }

    /// Of two or more `candidates`, the one to fight: by `pick_target`'s order.
    fn rank_choices(
        &mut self,
        cfg: &Fight,
        me: glam::Vec3,
        candidates: Vec<(u32, glam::Vec3)>,
        on_mates: &[u32],
        source: &[u32],
    ) -> Option<u32> {
        // The nearest one we can actually hit: one behind a wall is
        // taken only when nothing is in sight, and then the fight rules
        // walk round to it. In sight of what is the attack being made:
        // an arc is lobbed over what stops a bolt, an arrow falls on the
        // way and past its reach gets nowhere (see `crate::aim`).
        let stance = self.combat_stance();
        let ready: Vec<u32> = match stance {
            Stance::Magic => self
                .ready_spells(cfg)
                .into_iter()
                .map(|(id, _)| id)
                .collect(),
            _ => Vec::new(),
        };
        candidates
            .into_iter()
            .map(|(guid, at)| {
                // A caster with no spell to name has no flight to test,
                // and then the nearest is as good an answer as any.
                let how = self.attack_kind(stance, &ready, guid);
                let seen = how.is_none_or(|how| self.shot_clears(guid, how));
                // A pursued quest's creature first, in sight or not (the fight walks round to it),
                // and before a nearer namesake: the jaw's Engorged Eater (28849) shares its name
                // with the common one (28642).
                let sought = self.world.objects.get(&guid).is_some_and(|o| {
                    self.is_sought(o.weenie_class_id) || source.contains(&o.weenie_class_id)
                });
                let for_mate = on_mates.contains(&guid);
                (
                    ((!for_mate) as u8, (!sought) as u8, (!seen) as u8),
                    at.distance(me),
                    guid,
                )
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map(|(_, _, g)| g)
    }

    /// Of `candidates`, what an escort sees after one of its squad, its next pick at the source
    /// (rule 1): walked at it, or by `plan::hunted_by` what hit it. None for any other role.
    fn after_squad(&self, candidates: &[(u32, glam::Vec3)]) -> Vec<u32> {
        if self.autoplay.config.team.role != Role::Escort {
            return Vec::new();
        }
        let named: Vec<(u32, &str, glam::Vec3)> = candidates
            .iter()
            .filter_map(|(g, at)| Some((*g, self.world.objects.get(g)?.name.as_str(), *at)))
            .collect();
        let mut out = Vec::new();
        for m in self.autoplay.team.mates.iter().filter(|m| m.guid != 0) {
            let hand = crate::plan::Hand {
                world: m.world,
                hit_by: m.hit_by.clone(),
                ..Default::default()
            };
            out.extend(crate::plan::hunted_by(&named, &hand));
            let walked = |g: &u32| self.world.objects[g].walked_at == Some(m.guid);
            out.extend(named.iter().map(|(g, _, _)| *g).filter(walked));
        }
        out
    }
}

/// What the fight row chooses between this tick (`Client::fight_choices`).
struct Choices {
    /// Where the character stands.
    me: glam::Vec3,
    /// Each creature it may pick, and where it stands.
    candidates: Vec<(u32, glam::Vec3)>,
    /// Of those, the ones after one of an escort's squad.
    on_mates: Vec<u32>,
    /// The weenie classes an escort's job hunts at its source.
    source: Vec<u32>,
}

#[cfg(test)]
mod tests;
