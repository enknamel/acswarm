//! The working pursuit's road: whether the body is on its way to its hunt's grounds, and whether
//! a journey from here reaches one, looked at once a landblock.

use super::PursuitStep;
use crate::autoplay::Doing;
use crate::Client;

impl Client {
    /// Hold the tick for `title`'s way to `to` while it is planned off the frame
    /// (`trip_planner`): stood still meanwhile, not passed over.
    pub(super) fn work_out_way(&mut self, title: &str, to: &str) -> Option<bool> {
        let why = format!("for {title}: working out a way to {to}");
        self.autoplay.say(Doing::Traveling, why);
        Some(true)
    }

    /// Whether `quest` is the working pursuit's hunt and the body is on its way to one of its
    /// grounds, there, or where a journey reaches one as things are: none of its own buys is an
    /// errand then (its gem was just used, or logged in by the gem's exit).
    pub(crate) fn is_on_quest_road(&self, quest: &str) -> bool {
        let hunting = self
            .working_pursuit()
            .is_some_and(|l| l.id == quest && matches!(l.step, PursuitStep::Hunt { .. }));
        let here = self.player.as_ref().map_or(0, |p| p.cell >> 16);
        let bound = self.autoplay.growth.bound_landblock();
        let ground = |lb: u32| self.pursued_place(lb).is_some();
        let reached = matches!(&self.autoplay.growth.quest_road,
            Some((lb, q, true)) if *lb == here && q == quest);
        hunting && (ground(here) || reached || (self.traveling() && bound.is_some_and(ground)))
    }

    /// Plan, once per landblock stood in, whether a journey from here reaches the working
    /// pursuit's hunting grounds as things are (`State.quest_road`).
    pub(crate) fn look_down_quest_road(&mut self) {
        let Some(line) = self.working_pursuit().cloned() else {
            return;
        };
        if !matches!(line.step, PursuitStep::Hunt { .. }) {
            return;
        }
        let here = self.player.as_ref().map_or(0, |p| p.cell >> 16);
        let looked = &self.autoplay.growth.quest_road;
        if looked
            .as_ref()
            .is_some_and(|(lb, q, _)| *lb == here && *q == line.id)
        {
            return;
        }
        let quests = self.travel.quests_done.clone();
        let grounds = self.autoplay.growth.pursuit_grounds.clone();
        let (mut reached, mut working) = (false, false);
        for (_, at) in &grounds {
            match self.journey_plan(*at, &quests) {
                Ok(trip) => reached = trip.is_some(),
                Err(_) => working = true,
            }
            if reached {
                break;
            }
        }
        // A ground still planned may be the one reached: looked at again next tick.
        if working && !reached {
            return;
        }
        self.autoplay.growth.quest_road = Some((here, line.id, reached));
    }
}
