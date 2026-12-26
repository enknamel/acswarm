//! Growth profiles: the priorities a character's experience is spent by, and which character
//! uses which. One file shared by every session, so an edit reaches every character at once.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::raise::Raise;

/// How much each stat matters when experience is spent: the best buy is the least cost for its
/// priority, and a stat at 0 (or not listed) is never bought.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct XpProfile {
    pub name: String,
    /// Priority by skill id (`ac_world::stats::SKILL_NAMES`).
    pub skills: BTreeMap<u32, f32>,
    /// Priority by attribute, in `advance::ATTRIBUTE_NAMES` order.
    pub attributes: [f32; 6],
    /// Priority by vital, in `advance::VITAL_NAMES` order.
    pub vitals: [f32; 3],
}

impl XpProfile {
    /// The priority of `raise`: 0 for one never bought.
    pub fn weight(&self, raise: Raise) -> f32 {
        let w = match raise {
            Raise::Skill(id) => self.skills.get(&id).copied(),
            Raise::Attribute(i) => self.attributes.get(i).copied(),
            Raise::Vital(i) => self.vitals.get(i).copied(),
        };
        w.filter(|w| w.is_finite()).unwrap_or(0.0).max(0.0)
    }
}

/// The file's contents: every profile, and the profile each character (by name) grows by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    profiles: Vec<XpProfile>,
    assigned: BTreeMap<String, String>,
}

/// How long an edit waits before the file is written: no file write per slider step (guess).
const WRITE_AFTER: Duration = Duration::from_millis(750);

/// Every growth profile and who uses which, shared by every session in the process.
#[derive(Debug, Default)]
pub struct XpProfiles {
    /// Where it is kept; none (a test's own) is never written.
    path: RwLock<Option<PathBuf>>,
    saved: RwLock<Saved>,
    /// Since when a change waits to be written.
    unwritten: Mutex<Option<Instant>>,
}

impl XpProfiles {
    /// The one every session shares; a test makes its own with `XpProfiles::default()`.
    pub fn shared() -> Arc<XpProfiles> {
        static SHARED: std::sync::OnceLock<Arc<XpProfiles>> = std::sync::OnceLock::new();
        SHARED.get_or_init(Default::default).clone()
    }

    /// Keep it at `path`, reading what is there. The number of profiles read.
    pub fn open(&self, path: impl Into<PathBuf>) -> usize {
        let path = path.into();
        let saved = match ac_store::read_json::<Saved>(&path) {
            Ok(saved) => saved.unwrap_or_default(),
            Err(e) => {
                tracing::warn!(path = %path.display(), "growth profiles not read: {e}");
                Saved::default()
            }
        };
        let n = saved.profiles.len();
        *self.saved.write().unwrap_or_else(|e| e.into_inner()) = saved;
        *self.path.write().unwrap_or_else(|e| e.into_inner()) = Some(path);
        n
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Saved> {
        self.saved.read().unwrap_or_else(|e| e.into_inner())
    }

    fn change(&self, edit: impl FnOnce(&mut Saved)) {
        edit(&mut self.saved.write().unwrap_or_else(|e| e.into_inner()));
        let mut since = self.unwritten.lock().unwrap_or_else(|e| e.into_inner());
        since.get_or_insert_with(Instant::now);
    }

    /// Every profile's name, in order.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .read()
            .profiles
            .iter()
            .map(|p| p.name.clone())
            .collect();
        names.sort();
        names
    }

    pub fn get(&self, name: &str) -> Option<XpProfile> {
        self.read()
            .profiles
            .iter()
            .find(|p| p.name == name)
            .cloned()
    }

    /// Add `profile`, or replace the one of its name.
    pub fn put(&self, profile: XpProfile) {
        if self.get(&profile.name).as_ref() == Some(&profile) {
            return;
        }
        self.change(
            |s| match s.profiles.iter_mut().find(|p| p.name == profile.name) {
                Some(p) => *p = profile,
                None => s.profiles.push(profile),
            },
        );
    }

    /// Drop the profile called `name`; those growing by it grow by none.
    pub fn delete(&self, name: &str) {
        self.change(|s| {
            s.profiles.retain(|p| p.name != name);
            s.assigned.retain(|_, p| p != name);
        });
    }

    /// Call the profile `from` `to`, those growing by it with it. False when `to` is taken.
    pub fn rename(&self, from: &str, to: &str) -> bool {
        if to.trim().is_empty() || self.get(to).is_some() || self.get(from).is_none() {
            return false;
        }
        self.change(|s| {
            for p in s.profiles.iter_mut().filter(|p| p.name == from) {
                p.name = to.to_string();
            }
            for p in s.assigned.values_mut().filter(|p| *p == from) {
                *p = to.to_string();
            }
        });
        true
    }

    /// The name of the profile `character` grows by, if one was picked.
    pub fn assigned(&self, character: &str) -> Option<String> {
        self.read().assigned.get(character).cloned()
    }

    /// `character` grows by the profile called `name` from now; by none with `None`.
    pub fn assign(&self, character: &str, name: Option<&str>) {
        if character.is_empty() || self.assigned(character).as_deref() == name {
            return;
        }
        self.change(|s| match name {
            Some(name) => {
                s.assigned.insert(character.to_string(), name.to_string());
            }
            None => {
                s.assigned.remove(character);
            }
        });
    }

    /// The profile `character` grows by: none picked, or one no longer there, is none.
    pub fn profile_for(&self, character: &str) -> Option<XpProfile> {
        let s = self.read();
        let name = s.assigned.get(character)?;
        s.profiles.iter().find(|p| &p.name == name).cloned()
    }

    /// Write what changed, once it has waited [`WRITE_AFTER`]; at once with `now`.
    pub fn flush(&self, now: bool) {
        let mut since = self.unwritten.lock().unwrap_or_else(|e| e.into_inner());
        if !since.is_some_and(|t| now || t.elapsed() >= WRITE_AFTER) {
            return;
        }
        *since = None;
        let Some(path) = self.path.read().unwrap_or_else(|e| e.into_inner()).clone() else {
            return;
        };
        let saved = self.read().clone();
        if let Err(e) = ac_store::write_json_atomic(&path, &saved, ac_store::Visibility::Normal) {
            tracing::warn!(path = %path.display(), "growth profiles not written: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mage() -> XpProfile {
        XpProfile {
            name: "War mage".into(),
            skills: [(34, 1.0), (24, 0.0)].into(),
            attributes: [0.0, 0.4, 0.0, 0.0, 0.6, 0.6],
            vitals: [0.5, 0.2, 0.5],
        }
    }

    #[test]
    fn a_stat_a_profile_does_not_list_is_never_bought() {
        let p = mage();
        assert_eq!(p.weight(Raise::Skill(34)), 1.0);
        assert_eq!(p.weight(Raise::Skill(24)), 0.0);
        assert_eq!(p.weight(Raise::Skill(22)), 0.0, "an unlisted skill");
        assert_eq!(p.weight(Raise::Attribute(4)), 0.6);
        assert_eq!(p.weight(Raise::Vital(1)), 0.2);
        assert_eq!(p.weight(Raise::Attribute(9)), 0.0);
    }

    #[test]
    fn a_character_grows_by_the_profile_picked_for_it_and_by_none_unpicked() {
        let all = XpProfiles::default();
        all.put(mage());
        assert_eq!(all.profile_for("Blargerton"), None, "nothing picked");
        all.assign("Blargerton", Some("War mage"));
        assert_eq!(all.profile_for("Blargerton"), Some(mage()));
        assert_eq!(all.profile_for("Blargerton Squad A"), None);
        // Renamed, it is still his; deleted, he grows by none.
        assert!(all.rename("War mage", "Mage"));
        assert_eq!(all.assigned("Blargerton").as_deref(), Some("Mage"));
        assert!(all.profile_for("Blargerton").is_some());
        all.delete("Mage");
        assert_eq!(all.profile_for("Blargerton"), None);
        assert_eq!(all.assigned("Blargerton"), None);
    }

    #[test]
    fn what_is_written_is_read_back() {
        let dir = std::env::temp_dir().join(format!("acswarm-growth-{}", std::process::id()));
        let path = dir.join("growth.json");
        let all = XpProfiles::default();
        assert_eq!(all.open(&path), 0);
        all.put(mage());
        all.assign("Blargerton", Some("War mage"));
        all.flush(true);
        let again = XpProfiles::default();
        assert_eq!(again.open(&path), 1);
        assert_eq!(again.profile_for("Blargerton"), Some(mage()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
