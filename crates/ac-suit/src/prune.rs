//! The search's model: the fits worth keeping, renumbered, with the bitsets the search reads.
//! Gear that can never help is dropped, and gear dominated by enough others (the capacity rule,
//! docs/suit-builder-design.md §6.2) too.

use std::collections::BTreeMap;

use crate::fits::Fit;
use crate::{Brief, Gear, Rating, Requirement, Slots, SpellFacts, Suit, SuitPiece};

/// A set of fits, one bit each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bits(pub Vec<u64>);

impl Bits {
    pub fn empty(len: usize) -> Bits {
        Bits(vec![0; len.div_ceil(64).max(1)])
    }

    pub fn set(&mut self, at: usize) {
        self.0[at / 64] |= 1 << (at % 64);
    }

    pub fn has(&self, at: usize) -> bool {
        self.0[at / 64] & (1 << (at % 64)) != 0
    }

    pub fn add(&mut self, other: &Bits) {
        for (a, b) in self.0.iter_mut().zip(&other.0) {
            *a |= *b;
        }
    }

    /// How many of `self` are not in `dead`.
    pub fn live_count(&self, dead: &Bits) -> u32 {
        self.0
            .iter()
            .zip(&dead.0)
            .map(|(a, d)| (a & !d).count_ones())
            .sum()
    }

    /// The members not in `dead`, lowest first.
    pub fn live<'a>(&'a self, dead: &'a Bits) -> impl Iterator<Item = usize> + 'a {
        self.0
            .iter()
            .zip(&dead.0)
            .enumerate()
            .flat_map(|(word, (a, d))| {
                let mut rest = a & !d;
                std::iter::from_fn(move || {
                    if rest == 0 {
                        return None;
                    }
                    let bit = rest.trailing_zeros() as usize;
                    rest &= rest - 1;
                    Some(word * 64 + bit)
                })
            })
    }
}

/// Everything the search reads.
pub(crate) struct Model {
    /// The brief's requirements: spells, then ratings, then sets.
    pub goals: Vec<Requirement>,
    pub spell_goals: usize,
    pub rating_goals: usize,
    pub fits: Vec<Fit>,
    /// The allowed slot bits, one entry each, with the fits on it.
    pub on_slot: Vec<(u64, Bits)>,
    /// Per fit: what choosing it makes impossible (its slots' fits and its gear's other fits).
    pub kill: Vec<Bits>,
    /// Per goal: the fits that help meet it.
    pub helpers: Vec<Bits>,
    /// The sets that matter: named by a set goal, or granting a spell goal.
    pub sets: Vec<u32>,
    /// Per fit: its index in `sets`.
    pub fit_set: Vec<Option<usize>>,
    /// Per set index and count (capped at the top tier): the spell goals its bonus meets.
    pub set_bits: Vec<Vec<u128>>,
    /// Per spell goal: (set index, the least count that grants it).
    pub grants: Vec<Vec<(usize, u32)>>,
}

/// Whether fit `y` is at least as good as `x` in every term on a subset of its slots.
fn dominates(y: &Fit, x: &Fit, relevant: &dyn Fn(u32) -> bool) -> bool {
    let sets_agree = if relevant(x.set) || relevant(y.set) {
        y.set == x.set && y.set_weight == x.set_weight
    } else {
        true
    };
    y.occ & !x.occ == 0
        && y.spells & x.spells == x.spells
        && y.ratings.iter().zip(&x.ratings).all(|(a, b)| a >= b)
        && sets_agree
        && y.armor >= x.armor
        && y.cuts.len() <= x.cuts.len()
        && (!y.gives || x.gives)
}

/// Whether a gear's fits could ever help: a requirement, armour, or a set that matters.
fn is_useful(fits: &[&Fit], relevant: &dyn Fn(u32) -> bool) -> bool {
    fits.iter().any(|f| {
        f.spells != 0 || f.ratings.iter().any(|r| *r > 0) || f.armor > 0 || relevant(f.set)
    })
}

impl Model {
    pub fn new(facts: &SpellFacts, brief: &Brief, all: Vec<Fit>) -> Model {
        let goals = brief.requirements();
        let sets = relevant_sets(facts, brief);
        let relevant = |set: u32| set != 0 && sets.contains(&set);
        let mut by_gear: BTreeMap<usize, Vec<&Fit>> = BTreeMap::new();
        for fit in &all {
            by_gear.entry(fit.gear).or_default().push(fit);
        }
        by_gear.retain(|_, fits| is_useful(fits, &relevant));
        let kept = keep_undominated(&by_gear, &relevant);
        let fits: Vec<Fit> = kept
            .iter()
            .flat_map(|g| by_gear[g].iter().map(|f| (*f).clone()))
            .collect();
        Model::from_fits(goals, brief, facts, sets, fits)
    }

    fn from_fits(
        goals: Vec<Requirement>,
        brief: &Brief,
        facts: &SpellFacts,
        sets: Vec<u32>,
        fits: Vec<Fit>,
    ) -> Model {
        let m = fits.len();
        let mut on_slot = Vec::new();
        for slot in brief.allowed.bits() {
            let mut bits = Bits::empty(m);
            for (at, fit) in fits.iter().enumerate() {
                if fit.occ & slot.0 != 0 {
                    bits.set(at);
                }
            }
            on_slot.push((slot.0, bits));
        }
        let kill = fits
            .iter()
            .map(|fit| {
                let mut bits = Bits::empty(m);
                for (slot, on) in &on_slot {
                    if fit.occ & slot != 0 {
                        bits.add(on);
                    }
                }
                for (at, other) in fits.iter().enumerate() {
                    if other.gear == fit.gear {
                        bits.set(at);
                    }
                }
                bits
            })
            .collect();
        let fit_set: Vec<Option<usize>> = fits
            .iter()
            .map(|f| sets.iter().position(|&s| s == f.set && s != 0))
            .collect();
        let set_bits: Vec<Vec<u128>> = sets
            .iter()
            .map(|&set| {
                let top = facts
                    .sets
                    .get(&set)
                    .and_then(|tiers| tiers.iter().map(|(level, _)| *level).max())
                    .unwrap_or(0);
                (0..=top)
                    .map(|count| {
                        let mut bits = 0u128;
                        for (at, goal) in brief.spells.iter().enumerate().take(crate::MAX_SPELLS) {
                            if facts
                                .set_spells(set, count)
                                .iter()
                                .any(|&s| facts.meets_goal(s, *goal))
                            {
                                bits |= 1 << at;
                            }
                        }
                        bits
                    })
                    .collect()
            })
            .collect();
        let spell_goals = brief.spells.len().min(crate::MAX_SPELLS);
        let grants: Vec<Vec<(usize, u32)>> = (0..spell_goals)
            .map(|j| {
                set_bits
                    .iter()
                    .enumerate()
                    .filter_map(|(si, by_count)| {
                        by_count
                            .iter()
                            .position(|bits| bits & (1 << j) != 0)
                            .map(|count| (si, count as u32))
                    })
                    .collect()
            })
            .collect();
        let mut helpers = Vec::new();
        for (g, goal) in goals.iter().enumerate() {
            let mut bits = Bits::empty(m);
            for (at, fit) in fits.iter().enumerate() {
                let helps = match goal {
                    Requirement::Spell(_) => {
                        g < spell_goals
                            && (fit.spells & (1 << g) != 0
                                || fit_set[at]
                                    .is_some_and(|si| grants[g].iter().any(|(s, _)| *s == si)))
                    }
                    Requirement::Rating(_) => fit.ratings[g - brief.spells.len()] > 0,
                    Requirement::Set(s) => fit.set == s.set,
                };
                if helps {
                    bits.set(at);
                }
            }
            helpers.push(bits);
        }
        Model {
            spell_goals: brief.spells.len(),
            rating_goals: brief.ratings.len(),
            goals,
            fits,
            on_slot,
            kill,
            helpers,
            sets,
            fit_set,
            set_bits,
            grants,
        }
    }

    /// The spell goals set index `si` meets at `count`.
    pub fn set_meets(&self, si: usize, count: u32) -> u128 {
        let by_count = &self.set_bits[si];
        let at = (count as usize).min(by_count.len().saturating_sub(1));
        by_count.get(at).copied().unwrap_or(0)
    }

    /// A found suit, by its fits, in the answer's terms.
    pub fn suit_of(
        &self,
        chosen: &[usize],
        gear: &[Gear],
        facts: &SpellFacts,
        needs_buffs: &[bool],
        inactive: &[bool],
    ) -> Suit {
        let mut fits: Vec<&Fit> = chosen.iter().map(|&f| &self.fits[f]).collect();
        fits.sort_by_key(|f| (f.occ.trailing_zeros(), f.gear));
        let mut ratings: BTreeMap<Rating, i32> = BTreeMap::new();
        let mut counts: BTreeMap<u32, u32> = BTreeMap::new();
        for fit in &fits {
            let g = &gear[fit.gear];
            for &(rating, value) in &g.ratings {
                *ratings.entry(rating).or_default() += value;
            }
            if g.set != 0 {
                *counts.entry(g.set).or_default() += g.set_weight.max(1);
            }
        }
        let pieces = fits
            .iter()
            .map(|fit| SuitPiece {
                gear: fit.gear,
                slots: Slots(fit.occ),
                cuts: fit.cuts.clone(),
                brings: self.brought_by(fit),
                needs_buffs: needs_buffs[fit.gear],
                inactive: inactive[fit.gear],
            })
            .collect();
        Suit {
            pieces,
            ratings: ratings.into_iter().filter(|(_, v)| *v != 0).collect(),
            sets: counts
                .into_iter()
                .map(|(set, count)| (set, count, facts.set_spells(set, count).to_vec()))
                .collect(),
            armor: fits.iter().map(|f| f.armor).sum(),
            steps: fits.iter().map(|f| f.cuts.len() as u32).sum(),
            gives: fits.iter().filter(|f| f.gives).count() as u32,
        }
    }

    /// The goals a fit's own spells, ratings or set help.
    fn brought_by(&self, fit: &Fit) -> Vec<Requirement> {
        self.goals
            .iter()
            .enumerate()
            .filter(|(g, goal)| match goal {
                Requirement::Spell(_) => *g < crate::MAX_SPELLS && fit.spells & (1 << g) != 0,
                Requirement::Rating(_) => fit.ratings[g - self.spell_goals] > 0,
                Requirement::Set(s) => fit.set == s.set,
            })
            .map(|(_, goal)| *goal)
            .collect()
    }
}

/// Sets a set goal names, and sets whose bonus at some count meets a spell goal.
fn relevant_sets(facts: &SpellFacts, brief: &Brief) -> Vec<u32> {
    let mut out: Vec<u32> = brief
        .sets
        .iter()
        .map(|g| g.set)
        .filter(|&s| s != 0)
        .collect();
    for (&set, tiers) in &facts.sets {
        let grants = tiers.iter().any(|(_, spells)| {
            spells
                .iter()
                .any(|&s| brief.spells.iter().any(|&goal| facts.meets_goal(s, goal)))
        });
        if grants && !out.contains(&set) {
            out.push(set);
        }
    }
    out
}

/// The gear left after the capacity rule: gear x goes when at least `|U(x)|` kept gears, each
/// worn only inside `U(x)`, match every fit of x with a fit no worse on a subset of its slots.
fn keep_undominated(
    by_gear: &BTreeMap<usize, Vec<&Fit>>,
    relevant: &dyn Fn(u32) -> bool,
) -> Vec<usize> {
    let union: BTreeMap<usize, u64> = by_gear
        .iter()
        .map(|(g, fits)| (*g, fits.iter().fold(0, |u, f| u | f.occ)))
        .collect();
    let mut groups: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (g, u) in &union {
        groups.entry(*u).or_default().push(*g);
    }
    let mut dropped: Vec<usize> = Vec::new();
    for (&x, x_fits) in by_gear {
        let need = union[&x].count_ones() as usize;
        let mut found = 0;
        'groups: for (&u, members) in &groups {
            if u & !union[&x] != 0 {
                continue;
            }
            for &y in members {
                if y == x || dropped.binary_search(&y).is_ok() {
                    continue;
                }
                let y_fits = &by_gear[&y];
                let covers = x_fits
                    .iter()
                    .all(|xf| y_fits.iter().any(|yf| dominates(yf, xf, relevant)));
                if covers {
                    found += 1;
                    if found >= need {
                        break 'groups;
                    }
                }
            }
        }
        if found >= need {
            let at = dropped.binary_search(&x).unwrap_or_else(|at| at);
            dropped.insert(at, x);
        }
    }
    by_gear
        .keys()
        .copied()
        .filter(|g| dropped.binary_search(g).is_err())
        .collect()
}
