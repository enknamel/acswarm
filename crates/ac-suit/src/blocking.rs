//! With no suit, the requirements that block it (docs/suit-builder-design.md §6.5): those no suit
//! meets even alone, else a minimal set found by deletion, each member needed for the block.

use std::sync::atomic::AtomicBool;

use crate::prune::Model;
use crate::search;

/// The blocking requirements, by goal index.
pub(crate) struct Blocked {
    pub members: Vec<usize>,
    /// Every feasibility question was answered within the budget.
    pub proven: bool,
    pub nodes: u64,
}

/// Some suit meets every goal in `active`: `Some(answer)`, or `None` when the budget ran out.
fn is_feasible(
    model: &Model,
    active: &[usize],
    budget: &mut u64,
    stop: &AtomicBool,
    nodes: &mut u64,
) -> Option<bool> {
    let found = search::run(model, active, 1, true, budget, stop);
    *nodes += found.nodes;
    if !found.suits.is_empty() {
        Some(true)
    } else if found.cut_short {
        None
    } else {
        Some(false)
    }
}

/// The requirements of `model` that cannot all be met together.
pub(crate) fn blocking_set(model: &Model, budget: &mut u64, stop: &AtomicBool) -> Blocked {
    let mut blocked = Blocked {
        members: Vec::new(),
        proven: true,
        nodes: 0,
    };
    let all: Vec<usize> = (0..model.goals.len()).collect();
    for &goal in &all {
        match is_feasible(model, &[goal], budget, stop, &mut blocked.nodes) {
            Some(false) => blocked.members.push(goal),
            Some(true) => {}
            None => blocked.proven = false,
        }
    }
    if !blocked.members.is_empty() {
        return blocked;
    }
    let mut members = all;
    let mut at = 0;
    while at < members.len() {
        let mut trial = members.clone();
        trial.remove(at);
        match is_feasible(model, &trial, budget, stop, &mut blocked.nodes) {
            Some(false) => members = trial,
            Some(true) => at += 1,
            None => {
                blocked.proven = false;
                at += 1;
            }
        }
    }
    blocked.members = members;
    blocked
}
