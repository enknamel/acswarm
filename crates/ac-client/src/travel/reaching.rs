//! Whether and how a place can be got to, asked without setting off: the town run's counters.

use std::time::Instant;

use ac_world::trip::{self, Step, Trip};
use ac_world::Place;

use super::planning_cell;
use crate::trip_planner::{TripAsk, Working};
use crate::{Client, Goal};

impl Client {
    /// Tell the planner, once a process, which indoor portal cells are buildings: read off the
    /// cells, which it has no copy of. Not until the world grid is loaded, which tells dungeons.
    /// The landmasses too, the same once: no walk is planned across the sea.
    pub(crate) fn tell_building_cells(&mut self) {
        if !trip::landmasses_known() {
            if let Some((grid, region)) = self.travel_terrain() {
                let land = ac_scene::landmass::Landmasses::of_world(&grid, &region);
                trip::set_landmasses(move |at| land.at(at));
            }
        }
        if trip::building_cells_known() || self.travel_terrain().is_none() {
            return;
        }
        // And where an NPC way or an event portal stands, leads, or is used first: Browerk's
        // Portal Device stands indoors on Qin Xikit's Island, 660 m from the gate's exit.
        let npcs = ac_world::portals::npc_ways().iter().flat_map(|w| {
            let first = w.first.iter().map(|f| f.1.cell);
            [w.cell, w.to_cell].into_iter().chain(first)
        });
        let events = ac_world::portals::event_portals()
            .iter()
            .flat_map(|e| [e.way.from_cell, e.way.to_cell]);
        let indoor: std::collections::BTreeSet<u32> = ac_world::portals::all()
            .iter()
            .flat_map(|p| [p.from_cell, p.to_cell])
            .chain(npcs)
            .chain(events)
            .filter(|c| c & 0xFFFF >= 0x100)
            .collect();
        let buildings = indoor
            .into_iter()
            .filter(|c| !self.is_dungeon_cell(*c))
            .collect();
        trip::set_building_cells(buildings);
    }

    /// The trip to `goal` from where the character stands, leaving out what this goal's journey
    /// was refused; why not, said in chat, when nothing reaches it; [`Working`] while planned.
    pub(super) fn plan_journey(&mut self, goal: Goal) -> Result<Result<Trip, String>, Working> {
        let Some(place) = goal.place() else {
            return Ok(Err("not a place".into()));
        };
        let xy = place.at.truncate();
        // Past the region only the terrain reaches it: at sea, every portal and recall was tried.
        if !place.is_indoors() && !self.is_in_region(place) && self.is_at_sea(xy) {
            tracing::warn!("travel: {xy:?} in {:#010x} is out at sea", place.cell);
            return Ok(Err("out at sea".into()));
        }
        let Some((from, underground)) = self.planning_from() else {
            tracing::warn!("travel: the character is not in the world");
            return Ok(Err("not in the world yet".into()));
        };
        let (me, cell) = (from.at, from.cell);
        let t0 = Instant::now();
        // A new destination starts afresh: what turned us away on the
        // last journey says nothing about this one.
        if self.travel_goal_xy().is_none_or(|g| g.distance(xy) > 1.0) {
            self.travel.refused.clear();
            self.travel.refused_recalls.clear();
            self.travel.refused_gems.clear();
            self.travel.refused_npcs.clear();
            self.travel.refused_walks.clear();
            self.travel.hopped = false;
            self.travel.fly_to = self.travel.fly_to.filter(|f| f.distance(xy) <= 1.0);
            // A new journey is a road until whoever planned it says
            // otherwise (see `travel_about`).
            self.travel.about_the_ground = false;
        }
        let level = self.world.stats.level.max(1) as u32;
        let planned = self.plan_trip(place, true)?;
        tracing::info!(
            "travel: planning to {xy:?} in {:#010x} from {cell:#010x}, underground {underground}",
            place.cell
        );
        let Some(mut trip) = planned else {
            // Say why. Often there is a way, but not one this character
            // may take yet: every chain to the far continents runs
            // through a portal with a level on it.
            let to = self.planning_place(place);
            let far = [trip::Prefs::far()];
            let anyone = self
                .trip_planner
                .ask(&TripAsk::bare(from, to, 0, &[], &far))?;
            let why = match anyone {
                Some(t) => {
                    let asks = t
                        .steps
                        .iter()
                        .filter_map(|s| match s {
                            Step::Portal { mouth, name, .. } => {
                                ac_world::portals::near(mouth.at.truncate(), 3.0)
                                    .first()
                                    .and_then(|p| p.refusal(level))
                                    .map(|r| format!("{name} {r}"))
                            }
                            // A gem needs nothing of the character but
                            // carrying it, so it can never be refused.
                            _ => None,
                        })
                        .next();
                    match asks {
                        Some(asks) => format!(
                            "No way there yet: the only route runs through a portal that {asks}."
                        ),
                        None => "No way there from here.".to_string(),
                    }
                }
                None => "No way there from here.".to_string(),
            };
            tracing::warn!("travel: {why} ({xy:?}, level {level})");
            // The planner's inputs, so telemetry can replay the refusal.
            self.events.push(crate::Event::Noted(format!(
                "travel: {why} (to {xy:?} in {:#010x} from {cell:#010x} at {me:?}, level {level})",
                place.cell
            )));
            self.events.push(crate::Event::Chat {
                text: why.clone(),
                kind: 1,
            });
            return Ok(Err(why));
        };
        // Planned to the ground outside a building, the walk still ends at the goal itself.
        if let Some(Step::Walk(end)) = trip.steps.last_mut() {
            *end = place;
        }
        tracing::info!(
            "travel: {} ({} steps, planned in {:?})",
            trip.summary(),
            trip.steps.len(),
            t0.elapsed()
        );
        Ok(Ok(trip))
    }

    /// Where the body stands as the trip planner is told it (see [`planning_cell`]), and whether
    /// underground: a dungeon shares its landblock number with the ground above, and without saying
    /// so a vendor a hundred metres up reads as a hundred-metre stroll into the nearest wall.
    pub(super) fn planning_from(&mut self) -> Option<(Place, bool)> {
        let assets = self.assets.clone();
        let pl = self.player.as_mut()?;
        let at = pl.world_position();
        let underground = pl.is_indoors() && pl.in_dungeon(&assets);
        let cell = planning_cell(pl.cell, at, underground);
        Some((Place { at, cell }, underground))
    }

    /// The trip to `place` from where the body stands, the long walk the last resort; `None` when
    /// nothing reaches it, [`Working`] while it is planned off the frame. With `refusals`, what
    /// this journey was turned away from is left out.
    pub(crate) fn plan_trip(
        &mut self,
        place: Place,
        refusals: bool,
    ) -> Result<Option<Trip>, Working> {
        self.tell_building_cells();
        let Some((from, underground)) = self.planning_from() else {
            return Ok(None);
        };
        // One journey for the whole party, with what every one of it can use (`party_means`).
        let party = self.party_means();
        let level = party.low;
        let (refused, no_walks) = if refusals {
            (
                self.travel.refused.clone(),
                self.travel.refused_walks.clone(),
            )
        } else {
            Default::default()
        };
        let prefs = self.travel_prefs().in_dungeon(underground);
        // Portal gems in the pack are ways to get somewhere too, and
        // unlike a recall they need no skill or components: carrying one
        // at its level is the whole requirement.
        let gems: Vec<trip::Gem> = self
            .carried_gems()
            .into_iter()
            .filter(|g| !refusals || !self.travel.refused_gems.contains(&g.guid))
            .collect();
        let recalls: Vec<trip::Recall> = if prefs.use_recalls {
            let out = if refusals {
                self.travel.refused_recalls.clone()
            } else {
                Vec::new()
            };
            self.castable_recalls()
                .into_iter()
                .filter(|r| !out.contains(&r.spell))
                .collect()
        } else {
            Vec::new()
        };
        // Followed, only the hops its followers can take after it (docs/movement-plan.md).
        let (recalls, gems) = self.followable_hops(recalls, gems);
        let quests = party.quests;
        let to = self.planning_place(place);
        let ways = self.standing_ways();
        let ask = |prefs| TripAsk {
            avoid: &refused,
            no_walks: &no_walks,
            recalls: &recalls,
            gems: &gems,
            ways: &ways,
            ..TripAsk::bare(from, to, level, &quests, prefs)
        };
        let near = [prefs];
        let planned = self.trip_planner.ask(&ask(&near))?;
        if planned.is_some() {
            return Ok(planned);
        }
        // Nothing within a believable walk or a portal: walk the whole way, as the last resort.
        // A ground reached by a one-way portal has no way back otherwise, and the character was
        // left there (a_ground_reached_through_a_one_way_portal_has_a_way_home_on_foot).
        let far = trip::Prefs {
            walk_reach: trip::Prefs::far().walk_reach,
            portal_reach: trip::Prefs::far().portal_reach,
            ..prefs
        };
        let far = [far];
        let planned = self.trip_planner.ask(&ask(&far))?;
        if let (true, Some(t)) = (refusals, &planned) {
            tracing::info!("travel: no shorter way; the long walk, {:.0} s", t.seconds);
        }
        Ok(planned)
    }

    /// The portals standing in view that a creature's death or an NPC opened
    /// (`portals::summoned`), or a camp put out (`portals::spawned`): ways a trip takes while they
    /// stand, as the Relic Watchman's into Aerfalle's Keep, or a Small Hive Portal into its hive.
    /// And the NPCs that open a way, their item carried (`portals::npc_ways`).
    pub(crate) fn standing_ways(&self) -> trip::Ways {
        let summoned = ac_world::portals::summoned();
        let portals = self.world.objects.values().filter_map(|o| {
            let (cell, mouth) = (o.position?.cell, o.world_pos()?);
            let class = o.weenie_class_id;
            if let Some(e) = ac_world::portals::event_portals()
                .iter()
                .find(|e| e.wcid == class)
            {
                return Some(ac_world::portals::Portal {
                    from_cell: cell,
                    from: mouth,
                    ..e.way.clone()
                });
            }
            match summoned.iter().find(|s| s.wcid == class) {
                Some(s) => Some(s.standing_at(cell, mouth)),
                None => Some(ac_world::portals::spawned_of(class)?.standing_at(cell, mouth)),
            }
        });
        // One whose event this character started stands where its generator puts it, out of
        // view yet: the journey goes there (`forget_unseen_portals` lets a closed one go).
        let now = std::time::Instant::now();
        let opened: Vec<ac_world::portals::Portal> = ac_world::portals::event_portals()
            .iter()
            .filter(|e| self.is_event_on(&e.event, now) && !self.is_class_in_view(e.wcid))
            .map(|e| e.way.clone())
            .collect();
        let portals = portals.chain(opened);
        // The whole party's: a `fellow:` need is the fellowship's (the Defender's sending into
        // Liazk Itzi's crypt).
        let mut party = self.party_means();
        (party.quests).extend(self.fellow_quests().iter().map(|q| format!("fellow:{q}")));
        let npcs = ac_world::portals::npc_ways()
            .iter()
            .filter(|w| party.takes(w) && !self.is_npc_way_refused(w.npc))
            .filter(|w| w.item.is_none_or(|i| self.carried_count(i) > 0));
        trip::Ways {
            portals: portals.collect(),
            npcs: npcs.cloned().collect(),
        }
    }

    /// Whether an object of class `wcid` stands in view (a portal a camp or an event put out).
    pub(crate) fn is_class_in_view(&self, wcid: u32) -> bool {
        let objects = self.world.objects.values();
        objects
            .filter(|o| o.weenie_class_id == wcid)
            .any(|o| o.position.is_some())
    }

    /// What the trip planner may use, as one number: the party's levels, flags, bars and flight
    /// (`party_means`), the gems carried and the recalls castable. A journey's refusal stands only
    /// while it is the same.
    pub(crate) fn journey_means(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.party_means().hash(&mut h);
        let mut gems: Vec<u32> = self.carried_gems().iter().map(|g| g.guid).collect();
        gems.sort_unstable();
        gems.hash(&mut h);
        if self.travel_prefs().use_recalls {
            let mut recalls: Vec<u32> = self.castable_recalls().iter().map(|r| r.spell).collect();
            recalls.sort_unstable();
            recalls.hash(&mut h);
        }
        let ways = self.standing_ways();
        let mut standing: Vec<u32> = ways.portals.iter().map(|p| p.to_cell).collect();
        standing.extend(ways.npcs.iter().map(|w| w.npc));
        standing.sort_unstable();
        standing.hash(&mut h);
        h.finish()
    }

    /// Whether indoor `cell` is a dungeon's room, not a building's: in a dungeon's landblock, or
    /// one not walked into from its landblock's ground (Ketnan's, under Tusker Island; not the
    /// Gear Knights' excavation). Without the grid, as dungeon.
    pub(crate) fn is_dungeon_cell(&mut self, cell: u32) -> bool {
        if cell & 0xFFFF < 0x100 || self.travel.dungeon_cells.contains_key(&cell) {
            return self.is_dungeon_seen(cell);
        }
        let dungeon = self.travel_terrain().is_none() || self.is_dungeon_seen(cell);
        self.travel.dungeon_cells.insert(cell, dungeon);
        dungeon
    }

    /// [`Self::is_dungeon_cell`] from the grid as loaded, the answer not kept.
    pub(crate) fn is_dungeon_seen(&self, cell: u32) -> bool {
        if cell & 0xFFFF < 0x100 {
            return false;
        }
        if let Some(known) = self.travel.dungeon_cells.get(&cell) {
            return *known;
        }
        self.travel
            .grid
            .as_ref()
            .is_none_or(|grid| grid.is_dungeon_block(cell))
            || ac_scene::interior::can_walk_in(&self.assets, cell) == Some(false)
    }
}
