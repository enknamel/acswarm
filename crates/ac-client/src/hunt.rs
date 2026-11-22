//! Where to hunt: an area a player draws on the map.
//!
//! Players do not hunt "near here". They hunt a place -- a dungeon, the
//! graveyard, the volcano on Singularity Caul -- and do not want the time
//! spent on lesser things that wander at its edges. So a hunting area is
//! a shape with a name:
//!
//! - an **outline** drawn on the map, its corners in world xy, for a place
//!   out in the open (buildings inside it count as inside);
//! - a **dungeon**, the whole of it or only the rooms chosen on its map.
//!
//! Areas are saved by the map panel and used by whatever hunts in them;
//! this is the shape and the one question asked of it: is this inside?

use std::time::Instant;

use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::autoplay::Doing;
use crate::did::Did;
use crate::{Client, Goal};

/// Something hitting the character is fought if it stands this near,
/// wherever that is: an area says where to look for fights, not which
/// ones to lose.
pub const DEFEND_REACH: f32 = 30.0;
/// Walking back into an outline stops this close to the way in.
const BACK_IN: f32 = 3.0;

/// A named place to hunt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HuntArea {
    pub name: String,
    pub shape: Shape,
}

/// What a hunting area covers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    /// An outline on the map: its corners in world xy, in order.
    Outline { points: Vec<[f32; 2]> },
    /// A dungeon (its landblock, `xxyy0000`): every room when `rooms` is
    /// empty, otherwise only those cells.
    Dungeon { landblock: u32, rooms: Vec<u32> },
}

/// The fewest corners that enclose anything.
pub const LEAST_CORNERS: usize = 3;

impl HuntArea {
    /// Whether something at world position `at`, in cell `cell`, is
    /// inside the area. `underground` says whether that cell is a
    /// dungeon's, which the cell id alone cannot: a dungeon shares its
    /// landblock numbering with the ground above, and only the one who is
    /// there knows which it is in.
    pub fn contains(&self, at: Vec3, cell: u32, underground: bool) -> bool {
        match &self.shape {
            Shape::Outline { points } => {
                let corners: Vec<Vec2> = points.iter().map(|p| Vec2::from(*p)).collect();
                // An outline is drawn on the surface map: a dungeon
                // underneath it is somewhere else.
                !underground && inside(at.truncate(), &corners)
            }
            Shape::Dungeon { landblock, rooms } => {
                cell & 0xFFFF_0000 == landblock & 0xFFFF_0000
                    && cell & 0xFFFF >= 0x100
                    && (rooms.is_empty() || rooms.contains(&cell))
            }
        }
    }

    /// Whether the shape is complete enough to save: an outline needs at
    /// least [`LEAST_CORNERS`] corners.
    pub fn usable(&self) -> bool {
        match &self.shape {
            Shape::Outline { points } => points.len() >= LEAST_CORNERS,
            Shape::Dungeon { .. } => true,
        }
    }

    /// A few words for a list: "outline, 5 corners", "dungeon 0x01F6, 3
    /// rooms", "dungeon 0x01F6, all of it".
    pub fn describe(&self) -> String {
        match &self.shape {
            Shape::Outline { points } => format!("outline, {} corners", points.len()),
            Shape::Dungeon { landblock, rooms } if rooms.is_empty() => {
                format!("dungeon {:#06x}, all of it", landblock >> 16)
            }
            Shape::Dungeon { landblock, rooms } => {
                format!("dungeon {:#06x}, {} rooms", landblock >> 16, rooms.len())
            }
        }
    }
}

/// Whether `p` lies inside the polygon `corners` (in order, either way
/// round; the last joins the first). Crossing count: a line from `p`
/// crosses the edge of the polygon an odd number of times from inside.
pub fn inside(p: Vec2, corners: &[Vec2]) -> bool {
    if corners.len() < LEAST_CORNERS {
        return false;
    }
    let mut inside = false;
    let mut j = corners.len() - 1;
    for i in 0..corners.len() {
        let (a, b) = (corners[i], corners[j]);
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// The corners of an outline area, `None` for a dungeon.
pub fn corners(area: &HuntArea) -> Option<Vec<Vec2>> {
    match &area.shape {
        Shape::Outline { points } => Some(points.iter().map(|p| Vec2::from(*p)).collect()),
        Shape::Dungeon { .. } => None,
    }
}

/// Where to walk to get inside an outline: its middle when that is inside
/// it, and otherwise somewhere that is (an L or a crescent can have its
/// middle outside).
pub fn way_in(corners: &[Vec2]) -> Vec2 {
    let n = corners.len().max(1) as f32;
    let middle = corners.iter().copied().sum::<Vec2>() / n;
    if inside(middle, corners) {
        return middle;
    }
    // Between each corner and the middle, the first point found inside.
    corners
        .iter()
        .flat_map(|c| [0.25f32, 0.5, 0.75].map(|t| c.lerp(middle, t)))
        .find(|p| inside(*p, corners))
        .unwrap_or(middle)
}

/// The `n`th place to walk to while looking about an outline for
/// something to fight: towards each corner in turn, well inside it.
pub fn patrol_point(corners: &[Vec2], n: u32) -> Vec2 {
    let middle = way_in(corners);
    if corners.is_empty() {
        return middle;
    }
    let toward = corners[n as usize % corners.len()];
    [0.7f32, 0.5, 0.3]
        .into_iter()
        .map(|t| middle.lerp(toward, t))
        .find(|p| inside(*p, corners))
        .unwrap_or(middle)
}

/// The portal into the dungeon of `landblock` nearest `from`: one that
/// works, stands out in the open, and comes out in that dungeon.
pub fn entrance(landblock: u32, from: Vec2) -> Option<&'static ac_world::portals::Portal> {
    ac_world::portals::all()
        .iter()
        .filter(|p| p.works() && p.mouth_outdoors())
        .filter(|p| p.to_cell & 0xFFFF_0000 == landblock & 0xFFFF_0000)
        .min_by(|a, b| {
            a.from_xy()
                .distance(from)
                .total_cmp(&b.from_xy().distance(from))
        })
}

impl Client {
    /// Whether the character stands in a dungeon (a building on the
    /// surface is not one).
    pub(crate) fn underground(&mut self) -> bool {
        let assets = self.assets.clone();
        self.player
            .as_mut()
            .is_some_and(|pl| pl.is_indoors() && pl.in_dungeon(&assets))
    }

    /// The hunting area the hunt keeps to now: none while a pursued quest or the academy's tasks are
    /// worked, whose creatures, grounds and givers lie where they lie (a_quests_dungeon_is_hunted_under_a_hunting_area_elsewhere, academy_golems_are_fought_under_an_area_elsewhere).
    pub(crate) fn hunting_area(&self) -> Option<&HuntArea> {
        // An escort on a job fights by the job's rules (rule 1, `pick_target`), not his ground.
        if self.is_pursuing() || self.autoplay.academy.active || self.escort_job().is_some() {
            return None;
        }
        self.autoplay.config.fight.area.as_ref()
    }

    /// Whether `o` may be fought under the hunting area: it stands inside
    /// the area, or it is what has just swung at the character and is
    /// near. With no area, anything may.
    pub(crate) fn area_allows(&self, o: &ac_world::WorldObject, underground: bool) -> bool {
        let Some(area) = self.hunting_area() else {
            return true;
        };
        let Some(p) = o.position else {
            return false;
        };
        let at = ac_world::landblock_origin(p.cell) + p.local;
        if area.contains(at, p.cell, underground) {
            return true;
        }
        let near = self
            .my_position()
            .is_some_and(|me| me.distance(at) <= DEFEND_REACH);
        near && self.hit_lately_by(&o.name)
    }

    /// Whether the object `guid` may still be fought under the area (see
    /// [`Client::area_allows`]); something no longer known may not.
    pub(crate) fn area_allows_guid(&self, guid: u32, underground: bool) -> bool {
        self.world
            .objects
            .get(&guid)
            .is_some_and(|o| self.area_allows(o, underground))
    }

    /// Keep to the hunting area: outside it, and not in a fight or on the
    /// way somewhere already, go back. Into an outline on foot; to a
    /// dungeon through the portal into it; within the dungeon, to the
    /// nearest room picked. True while it does.
    pub(crate) fn autoplay_keep_to_area(&mut self, now: Instant) -> bool {
        let Some(area) = self.hunting_area().cloned() else {
            return false;
        };
        if !self.autoplay.config.fight.enabled {
            return false;
        }
        // Nor for a follower: it goes with its leader, and the area limits only what it fights. Save
        // into the area's dungeon after a leader already in it: following waits outside, this goes in.
        let leader_inside = match &area.shape {
            Shape::Dungeon { landblock, .. } => self.followed_leader().is_some_and(|m| {
                m.cell & 0xFFFF >= 0x100 && m.cell & 0xFFFF_0000 == landblock & 0xFFFF_0000
            }),
            Shape::Outline { .. } => false,
        };
        if self.is_led() && !leader_inside {
            return false;
        }
        // Nor on a run to town or to a mule, which leave the area on purpose. At the
        // counter, or between journeys once a corpse or a fight on the way
        // has ended one, a walk back to the area would take the character
        // off its run, and the run's own step, ranked below this one, would
        // never see it again. Nor on another row's visit.
        // A pursued quest's journeys leave it too, the player's word: back once it is done or
        // passed over (a_pursued_quest_leaves_the_area).
        if self.autoplay.growth.town_run_under_way()
            || self.working_pursuit().is_some()
            || self.kept_waiting().is_some()
            || self.is_muling()
            || (self.visiting().is_some() && !self.is_own_visit())
        {
            return false;
        }
        // Never in the middle of a fight: something hitting the character
        // is fought where it stands, and so is what it has taken on.
        if self.under_attack()
            || self.attack_target.is_some()
            || self.autoplay.casting_at().is_some()
        {
            return false;
        }
        // Nor while its own bodies wait: one fresh body (57) is under this row (70), so a body just
        // outside the area walked him in and out by turns (a_body_outside_the_area_is_looted_first).
        if crate::autoplay::steps::worth_looting(self, now) > 0.0 {
            return false;
        }
        let Some((me, cell)) = self.player.as_ref().map(|p| (p.world_position(), p.cell)) else {
            return false;
        };
        let underground = self.underground();
        if area.contains(me, cell, underground) {
            return false;
        }
        // Already on the way: travel and visits see it through, a row's journey taken over. Taken
        // from outside the area it is a road: a patrol point set off for from town fought and
        // looted the Singularity Caul (a_walk_back_to_the_area_is_a_road_not_the_ground).
        if self.traveling() || self.visiting().is_some() {
            if self.journey_row().is_some() {
                self.keep_journey();
                self.mark_road_walk();
            }
            // Its own visit is ticked here, as the row acts: from the player's tick no row runs, and
            // one held for the buffs never set off (a_way_into_the_area_held_for_buffs_sets_off_after).
            if self.is_own_visit() {
                self.tick_visit(now);
            }
            return true;
        }
        match &area.shape {
            Shape::Outline { points } => {
                let corners: Vec<Vec2> = points.iter().map(|p| Vec2::from(*p)).collect();
                if corners.len() < LEAST_CORNERS {
                    return false;
                }
                // On the ground there (the terrain, or a floor over it), as the walk is planned.
                let xy = way_in(&corners);
                let assets = self.assets.clone();
                let z = self
                    .player
                    .as_mut()
                    .and_then(|p| p.ground_height(&assets, xy.x, xy.y, me.z))
                    .unwrap_or(me.z);
                let goal = Goal::At {
                    place: self.place_at(xy.extend(z)),
                    within: BACK_IN,
                };
                match self.go(self.step_owner(), goal, now) {
                    Did::Blocked(why) => {
                        self.autoplay.note(
                            format!("no way back to {} from here ({})", area.name, why.what),
                            now,
                        );
                        return false;
                    }
                    // At the way in: nothing nearer to walk to.
                    Did::Done => return false,
                    _ => {}
                }
                self.autoplay
                    .say(Doing::Traveling, format!("back to {}", area.name));
                true
            }
            Shape::Dungeon { landblock, .. } => {
                if underground && cell & 0xFFFF_0000 == landblock & 0xFFFF_0000 {
                    // In the dungeon, outside the rooms picked: the explorer
                    // takes it from here, through these rooms to the picked
                    // ones and never to the others. Walking back to the
                    // nearest picked room as well pulled the character out
                    // of each doorway the explorer took it through, and the
                    // two held it on the threshold for two minutes.
                    return false;
                }
                let Some(portal) = entrance(*landblock, me.truncate()) else {
                    self.autoplay
                        .note(format!("no portal into {} is known", area.name), now);
                    return false;
                };
                if !self.visit_portal(portal) {
                    self.autoplay
                        .note(format!("no way to the portal into {}", area.name), now);
                    return false;
                }
                self.autoplay.say(
                    Doing::Traveling,
                    format!("on the way into {} ({})", area.name, portal.name),
                );
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_into_an_outline_is_inside_it() {
        let square = [
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(0.0, 10.0),
        ];
        assert_eq!(way_in(&square), Vec2::new(5.0, 5.0));
        // A thin crescent-like L whose middle falls outside it.
        let l = [
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(100.0, 10.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(10.0, 100.0),
            Vec2::new(0.0, 100.0),
        ];
        assert!(inside(way_in(&l), &l), "{}", way_in(&l));
        // Patrolling keeps inside, whichever corner it heads for.
        for n in 0..12 {
            assert!(inside(patrol_point(&l, n), &l), "{n}");
            assert!(inside(patrol_point(&square, n), &square), "{n}");
        }
    }

    #[test]
    fn the_holtburg_dungeon_is_entered_by_its_portal() {
        let from = Vec2::new(32600.0, 34690.0);
        let p = entrance(0x01F6_0000, from).expect("a portal leads into the Holtburg Dungeon");
        assert_eq!(p.name, "Holtburg Dungeon");
        assert_eq!(p.to_cell & 0xFFFF_0000, 0x01F6_0000);
        // A landblock nothing leads into.
        assert!(entrance(0xFE00_0000, from).is_none());
    }

    fn outline(points: &[[f32; 2]]) -> HuntArea {
        HuntArea {
            name: "graveyard".into(),
            shape: Shape::Outline {
                points: points.to_vec(),
            },
        }
    }

    #[test]
    fn an_outline_holds_what_is_inside_it_even_round_a_corner() {
        // An L: a square with its top right quarter cut out.
        let l = outline(&[
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 50.0],
            [50.0, 50.0],
            [50.0, 100.0],
            [0.0, 100.0],
        ]);
        let outdoors = 0xA9B4_0024;
        assert!(l.contains(Vec3::new(25.0, 75.0, 60.0), outdoors, false));
        assert!(l.contains(Vec3::new(75.0, 25.0, 60.0), outdoors, false));
        // The cut-out corner is outside, and so is past the edges.
        assert!(!l.contains(Vec3::new(75.0, 75.0, 60.0), outdoors, false));
        assert!(!l.contains(Vec3::new(-1.0, 50.0, 60.0), outdoors, false));
        // A building's room inside the outline is inside; a dungeon under
        // the same spot is not.
        assert!(l.contains(Vec3::new(25.0, 25.0, 66.0), 0xA9B4_0117, false));
        assert!(!l.contains(Vec3::new(25.0, 25.0, -20.0), 0xA9B4_0117, true));
        // Two corners enclose nothing.
        assert!(!outline(&[[0.0, 0.0], [10.0, 10.0]]).usable());
        assert!(l.usable());
    }

    #[test]
    fn a_dungeon_is_all_its_rooms_or_the_ones_chosen() {
        let whole = HuntArea {
            name: "Holtburg Dungeon".into(),
            shape: Shape::Dungeon {
                landblock: 0x01F6_0000,
                rooms: Vec::new(),
            },
        };
        let here = Vec3::ZERO;
        assert!(whole.contains(here, 0x01F6_012F, true));
        assert!(whole.contains(here, 0x01F6_0289, true));
        // Another dungeon, and the landblock's own outdoor numbering.
        assert!(!whole.contains(here, 0x01F7_012F, true));
        assert!(!whole.contains(here, 0x01F6_0001, false));
        let wing = HuntArea {
            shape: Shape::Dungeon {
                landblock: 0x01F6_0000,
                rooms: vec![0x01F6_012F, 0x01F6_0134],
            },
            ..whole.clone()
        };
        assert!(wing.contains(here, 0x01F6_012F, true));
        assert!(!wing.contains(here, 0x01F6_0289, true));
        assert_eq!(wing.describe(), "dungeon 0x01f6, 2 rooms");
        assert_eq!(whole.describe(), "dungeon 0x01f6, all of it");
    }

    #[test]
    fn an_area_is_saved_and_read_back_as_it_was() {
        let a = outline(&[[1.0, 2.0], [3.0, 4.0], [5.0, 1.0]]);
        let json = serde_json::to_string(&a).unwrap();
        assert!(json.contains("\"kind\":\"outline\""), "{json}");
        let back: HuntArea = serde_json::from_str(&json).unwrap();
        assert_eq!(back, a);
    }

    #[test]
    fn academy_golems_are_fought_under_an_area_elsewhere() {
        // A squad member's area was a Matron dungeon: no Sparring Golem stood in it, and the
        // academy's hunt waited for one to appear until the step's fifteen minutes ran out.
        let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 1);
        c.autoplay.config.fight.area = Some(HuntArea {
            name: "matron".into(),
            shape: Shape::Dungeon {
                landblock: 0x6146_0000,
                rooms: Vec::new(),
            },
        });
        let mut golem = crate::testkit::creature(0x8000_0001, "Sparring Golem");
        golem.position = crate::testkit::placed(
            0x8602_026D,
            ac_world::landblock_origin(0x8602_0000) + Vec3::new(78.0, -20.0, 0.0),
        );
        assert!(!c.area_allows(&golem, true), "fought outside the area");
        c.autoplay.academy.active = true;
        assert!(
            c.area_allows(&golem, true),
            "the academy's task under the area"
        );
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_drawn_area_stands_aside_while_pursuing() {
        // Outdoors by the Holtburg lifestone, a field drawn 40 m off.
        let now = std::time::Instant::now();
        let mut c = crate::testkit::standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
        let me = c.my_position().unwrap();
        let (x, y) = (me.x + 40.0, me.y);
        let fight = &mut c.autoplay.config.fight;
        fight.enabled = true;
        fight.area = Some(HuntArea {
            name: "the field".into(),
            shape: Shape::Outline {
                points: vec![[x, y], [x + 30.0, y], [x + 30.0, y + 30.0], [x, y + 30.0]],
            },
        });
        let it = crate::testkit::standing_by(&mut c, 0x8000_0001, "Engorged Eater", 3.0);
        assert!(!c.area_allows(&it, false), "fought outside the area");
        let jaw = ac_world::quests::rows_of("engorgedeaterjaw")
            .next()
            .unwrap();
        c.pursuit = vec![crate::autoplay::PursuitLine {
            id: jaw.id.into(),
            title: jaw.title.into(),
            step: crate::autoplay::PursuitStep::HandIn {
                row: jaw,
                at: jaw.places[0],
            },
            working: true,
            via: None,
        }];
        assert!(!c.autoplay_keep_to_area(now), "walked back to the area");
        assert!(c.going.is_none());
        assert!(c.area_allows(&it, false));
        // Nothing pursued: back to the field.
        c.pursuit.clear();
        assert!(c.autoplay_keep_to_area(now));
    }

    #[test]
    #[ignore = "needs AC_DATA_DIR"]
    fn a_way_into_the_area_held_for_buffs_sets_off_after() {
        // Blargerton at the Holtburg lifestone, his area Matron Hive East: the visit to its portal
        // waited for his buffs, they went up, and he stood a minute and more going nowhere.
        let t0 = Instant::now();
        let (mut c, _) = crate::testkit::a_caster_with_a_buff_due(t0);
        c.autoplay.config.enabled = true;
        c.autoplay.config.fight.enabled = true;
        c.autoplay.config.fight.area = Some(HuntArea {
            name: "matron".into(),
            shape: Shape::Dungeon {
                landblock: 0x6146_0000,
                rooms: vec![],
            },
        });
        // As the step table runs it: the visit is the row's own.
        c.autoplay.running = Some("keep to the area");
        assert!(c.autoplay_keep_to_area(t0), "set off for the area");
        assert!(
            c.visiting().is_some() && !c.traveling(),
            "held for the buff"
        );
        // The buff is up (none wanted now): the next turns set off.
        c.autoplay.config.buffs.spells.clear();
        for i in 1..20u64 {
            let now = t0 + std::time::Duration::from_millis(i * 50);
            c.autoplay_keep_to_area(now);
            c.pathfinder.settle(std::time::Duration::from_secs(5));
        }
        assert!(c.traveling(), "still standing, visiting {:?}", c.visiting());
    }
}
