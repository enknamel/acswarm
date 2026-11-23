//! How far each creature sees a player: its VisualAwarenessRange (PropertyFloat 31), within which
//! ACE has it notice one, measured in 3D (Monster_Awareness.cs:288). `data/awareness.csv` is the
//! copy (`reference/scripts/data/awareness.sh`).

use std::sync::OnceLock;

const DATA: &str = include_str!("../data/awareness.csv");

/// Metres seen by a creature that sets none: ACE's `VisualAwarenessRange_Default`
/// (Monster_Awareness.cs:377).
pub const SEES_BY_DEFAULT: f32 = 18.0;

fn ranges() -> &'static [(u32, f32)] {
    static ALL: OnceLock<Vec<(u32, f32)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out: Vec<(u32, f32)> = DATA
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter_map(|l| {
                let (wcid, metres) = l.split_once(',')?;
                Some((wcid.parse().ok()?, metres.parse().ok()?))
            })
            .collect();
        out.sort_unstable_by_key(|r| r.0);
        out
    })
}

/// Metres within which a creature of `wcid` notices a player.
pub fn sees_within(wcid: u32) -> f32 {
    let all = ranges();
    all.binary_search_by_key(&wcid, |r| r.0)
        .map_or(SEES_BY_DEFAULT, |i| all[i].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_champion_of_the_blood_sees_further_than_a_warlock() {
        assert_eq!(sees_within(20632), 24.0, "Champion of the Blood");
        assert_eq!(sees_within(20633), 18.0, "Warlock of the Blood");
        assert_eq!(sees_within(2), SEES_BY_DEFAULT, "none set");
    }
}
