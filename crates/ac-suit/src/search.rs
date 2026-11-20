//! The exact search (docs/suit-builder-design.md §6.3-6.4): include or exclude the best helper of
//! the unmet requirement with the fewest live helpers; once all are met, fill free slots for
//! armour. Exclusion is a loop, so recursion is only as deep as the slots a suit uses.

use std::cmp::Reverse;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::prune::{Bits, Model};
use crate::slots::Slots;
use crate::Requirement;

/// What a search found.
pub(crate) struct Found {
    /// Each suit as its fits, best first.
    pub suits: Vec<Vec<usize>>,
    pub nodes: u64,
    /// Stopped by the budget or the cancel flag before it finished.
    pub cut_short: bool,
}

/// One partial suit.
#[derive(Clone)]
struct Node {
    used: u64,
    dead: Bits,
    chosen: Vec<usize>,
    /// Spell goals met by the chosen fits' own spells.
    spells: u128,
    ratings: Vec<i32>,
    /// Per relevant set: the count reached.
    counts: Vec<u32>,
    armor: u32,
    steps: u32,
    gives: u32,
}

/// The most a node's suit can still reach: each free slot adds the most any live fit on it adds.
struct Upper {
    ratings: Vec<i32>,
    counts: Vec<u32>,
    armor: u32,
}

/// A suit kept for the answer, with its score.
struct Kept {
    fits: Vec<usize>,
    gears: Vec<usize>,
    armor: u32,
    steps: u32,
    gives: u32,
}

/// The score as one comparable value: more armour, then fewer cuts, then fewer gives.
fn score(armor: u32, steps: u32, gives: u32) -> (u32, Reverse<u32>, Reverse<u32>) {
    (armor, Reverse(steps), Reverse(gives))
}

struct Search<'a> {
    model: &'a Model,
    active: &'a [usize],
    keep: usize,
    first_only: bool,
    budget: &'a mut u64,
    stop: &'a AtomicBool,
    nodes: u64,
    cut_short: bool,
    kept: Vec<Kept>,
}

/// Suits meeting the `active` goals: the `keep` best, or with `first_only` the first found.
pub(crate) fn run(
    model: &Model,
    active: &[usize],
    keep: usize,
    first_only: bool,
    budget: &mut u64,
    stop: &AtomicBool,
) -> Found {
    let root = Node {
        used: 0,
        dead: Bits::empty(model.fits.len()),
        chosen: Vec::new(),
        spells: 0,
        ratings: vec![0; model.rating_goals],
        counts: vec![0; model.sets.len()],
        armor: 0,
        steps: 0,
        gives: 0,
    };
    let mut search = Search {
        model,
        active,
        keep,
        first_only,
        budget,
        stop,
        nodes: 0,
        cut_short: false,
        kept: Vec::new(),
    };
    search.meet(root);
    Found {
        suits: search.kept.into_iter().map(|k| k.fits).collect(),
        nodes: search.nodes,
        cut_short: search.cut_short,
    }
}

impl Search<'_> {
    /// Counts a node; false once the budget or the cancel flag says stop.
    fn tick(&mut self) -> bool {
        if self.is_done() {
            return false;
        }
        if *self.budget == 0 || self.stop.load(Ordering::Relaxed) {
            self.cut_short = true;
            return false;
        }
        *self.budget -= 1;
        self.nodes += 1;
        true
    }

    fn is_done(&self) -> bool {
        self.cut_short || (self.first_only && !self.kept.is_empty())
    }

    /// The spell goals the node's set counts grant.
    fn set_spells(&self, node: &Node) -> u128 {
        node.counts
            .iter()
            .enumerate()
            .fold(0, |bits, (si, &count)| {
                bits | self.model.set_meets(si, count)
            })
    }

    fn is_met(&self, goal: usize, node: &Node, set_spells: u128) -> bool {
        let m = self.model;
        match m.goals[goal] {
            Requirement::Spell(_) => {
                goal < crate::MAX_SPELLS && (node.spells | set_spells) & (1 << goal) != 0
            }
            Requirement::Rating(r) => node.ratings[goal - m.spell_goals] >= r.min,
            Requirement::Set(s) => m
                .sets
                .iter()
                .position(|&set| set == s.set)
                .map_or(s.count == 0, |si| node.counts[si] >= s.count),
        }
    }

    fn upper(&self, node: &Node) -> Upper {
        let m = self.model;
        let mut up = Upper {
            ratings: node.ratings.clone(),
            counts: node.counts.clone(),
            armor: node.armor,
        };
        for (slot, on) in &m.on_slot {
            if node.used & slot != 0 {
                continue;
            }
            let mut ratings = vec![0; m.rating_goals];
            let mut counts = vec![0; m.sets.len()];
            let mut al = 0;
            for f in on.live(&node.dead) {
                let fit = &m.fits[f];
                for (best, value) in ratings.iter_mut().zip(&fit.ratings) {
                    *best = (*best).max(*value);
                }
                if let Some(si) = m.fit_set[f] {
                    counts[si] = counts[si].max(fit.set_weight);
                }
                al = al.max(fit.al);
            }
            for (sum, add) in up.ratings.iter_mut().zip(ratings) {
                *sum += add;
            }
            for (sum, add) in up.counts.iter_mut().zip(counts) {
                *sum += add;
            }
            if slot & Slots::OUTER.0 != 0 {
                up.armor += al;
            }
        }
        up
    }

    /// Whether every active goal could still be met from `node`.
    fn is_reachable(&self, node: &Node, up: &Upper, set_spells: u128) -> bool {
        let m = self.model;
        self.active.iter().all(|&goal| {
            if self.is_met(goal, node, set_spells) {
                return true;
            }
            match m.goals[goal] {
                Requirement::Spell(_) => {
                    goal < crate::MAX_SPELLS
                        && (m.helpers[goal]
                            .live(&node.dead)
                            .any(|f| m.fits[f].spells & (1 << goal) != 0)
                            || m.grants[goal].iter().any(|&(si, at)| up.counts[si] >= at))
                }
                Requirement::Rating(r) => up.ratings[goal - m.spell_goals] >= r.min,
                Requirement::Set(s) => m
                    .sets
                    .iter()
                    .position(|&set| set == s.set)
                    .is_some_and(|si| up.counts[si] >= s.count),
            }
        })
    }

    /// Whether a suit from `node` with optimistic armour `armor` could enter the kept list.
    fn can_beat(&self, armor: u32, node: &Node) -> bool {
        if self.first_only || self.kept.len() < self.keep {
            return true;
        }
        let worst = &self.kept[self.kept.len() - 1];
        score(armor, node.steps, node.gives) > score(worst.armor, worst.steps, worst.gives)
    }

    fn apply(&self, node: &Node, f: usize) -> Node {
        let fit = &self.model.fits[f];
        let mut next = node.clone();
        next.used |= fit.occ;
        next.dead.add(&self.model.kill[f]);
        next.chosen.push(f);
        next.spells |= fit.spells;
        for (sum, add) in next.ratings.iter_mut().zip(&fit.ratings) {
            *sum += add;
        }
        if let Some(si) = self.model.fit_set[f] {
            next.counts[si] += fit.set_weight;
        }
        next.armor += fit.armor;
        next.steps += fit.cuts.len() as u32;
        next.gives += u32::from(fit.gives);
        next
    }

    /// The requirement stage: include, then exclude, the best helper of the tightest goal.
    fn meet(&mut self, mut node: Node) {
        loop {
            if !self.tick() {
                return;
            }
            let set_spells = self.set_spells(&node);
            let up = self.upper(&node);
            if !self.is_reachable(&node, &up, set_spells) || !self.can_beat(up.armor, &node) {
                return;
            }
            let unmet: Vec<usize> = self
                .active
                .iter()
                .copied()
                .filter(|&g| !self.is_met(g, &node, set_spells))
                .collect();
            if unmet.is_empty() {
                if self.first_only {
                    self.offer(&node);
                } else {
                    self.fill(node);
                }
                return;
            }
            let Some(goal) = unmet
                .iter()
                .copied()
                .min_by_key(|&g| self.model.helpers[g].live_count(&node.dead))
            else {
                return;
            };
            let Some(h) = self.best_helper(goal, &unmet, &node) else {
                return;
            };
            let child = self.apply(&node, h);
            self.meet(child);
            node.dead.set(h);
        }
    }

    /// The live helper of `goal` helping the most unmet goals, then with the most armour.
    fn best_helper(&self, goal: usize, unmet: &[usize], node: &Node) -> Option<usize> {
        let m = self.model;
        m.helpers[goal].live(&node.dead).max_by_key(|&f| {
            let helps = unmet.iter().filter(|&&g| m.helpers[g].has(f)).count();
            (helps, m.fits[f].armor, Reverse(f))
        })
    }

    /// The armour stage: the lowest free slot with live armour, each such fit on it, then empty.
    fn fill(&mut self, node: Node) {
        if !self.tick() {
            return;
        }
        let m = self.model;
        if !self.can_beat(self.upper(&node).armor, &node) {
            return;
        }
        let next_slot = m.on_slot.iter().find(|(slot, on)| {
            node.used & slot == 0 && on.live(&node.dead).any(|f| m.fits[f].armor > 0)
        });
        let Some((slot, on)) = next_slot else {
            self.offer(&node);
            return;
        };
        let mut options: Vec<usize> = on
            .live(&node.dead)
            .filter(|&f| m.fits[f].armor > 0)
            .collect();
        options.sort_by_key(|&f| (Reverse(m.fits[f].armor), m.fits[f].cuts.len(), f));
        for f in options {
            let child = self.apply(&node, f);
            self.fill(child);
            if self.is_done() {
                return;
            }
        }
        let mut empty = node;
        empty.used |= slot;
        empty.dead.add(on);
        self.fill(empty);
    }

    /// Keeps a finished suit if it meets every active goal and ranks among the best.
    fn offer(&mut self, node: &Node) {
        let set_spells = self.set_spells(node);
        if !self
            .active
            .iter()
            .all(|&g| self.is_met(g, node, set_spells))
        {
            return;
        }
        let m = self.model;
        let mut gears: Vec<usize> = node.chosen.iter().map(|&f| m.fits[f].gear).collect();
        gears.sort_unstable();
        let new = Kept {
            fits: node.chosen.clone(),
            gears,
            armor: node.armor,
            steps: node.steps,
            gives: node.gives,
        };
        let rank = |k: &Kept| score(k.armor, k.steps, k.gives);
        if let Some(same) = self.kept.iter().position(|k| k.gears == new.gears) {
            if rank(&new) <= rank(&self.kept[same]) {
                return;
            }
            self.kept.remove(same);
        }
        let at = self
            .kept
            .iter()
            .position(|k| rank(k) < rank(&new))
            .unwrap_or(self.kept.len());
        self.kept.insert(at, new);
        self.kept.truncate(self.keep);
    }
}
