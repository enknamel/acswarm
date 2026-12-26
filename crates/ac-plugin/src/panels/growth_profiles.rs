//! The Growth profiles window: the priorities experience is spent by, edited by name, and the
//! picker that says which profile a character grows by (the autoplay window and the fleet roster).

use std::sync::Arc;

use ac_client::advance::{ATTRIBUTE_NAMES, VITAL_NAMES};
use ac_client::autoplay::growth::{XpProfile, XpProfiles};
use ac_world::stats::SKILL_NAMES;

use super::{caption, title, title_bar, window};
use crate::{egui, Ctx, Plugin, Settings};

/// The highest priority a slider gives; only the ratio between two priorities matters.
const TOP: f32 = 10.0;

/// Which profile `character` grows by, picked from the shared list. True when it changed.
pub(crate) fn picker(ui: &mut egui::Ui, salt: &str, character: &str, all: &XpProfiles) -> bool {
    let now = all.assigned(character);
    let known = all.names();
    let label = match &now {
        None => "none".to_string(),
        Some(n) if known.contains(n) => n.clone(),
        Some(n) => format!("{n} (gone)"),
    };
    let mut pick = now.clone();
    egui::ComboBox::from_id_salt(salt.to_string())
        .selected_text(label)
        .width(130.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut pick, None, "none")
                .on_hover_text("No experience is spent for this character");
            for n in known {
                ui.selectable_value(&mut pick, Some(n.clone()), n);
            }
        })
        .response
        .on_hover_text(
            "The growth profile this character's experience is spent by. With none, \
             nothing is spent. Profiles are edited in the Growth profiles window.",
        );
    let changed = pick != now;
    if changed {
        all.assign(character, pick.as_deref());
    }
    changed
}

/// A name nobody on `names` has, from `want`.
fn unused_name(names: &[String], want: &str) -> String {
    let want = if want.trim().is_empty() {
        "Growth"
    } else {
        want.trim()
    };
    if !names.iter().any(|n| n == want) {
        return want.to_string();
    }
    (2..)
        .map(|i| format!("{want} {i}"))
        .find(|n| !names.contains(n))
        .unwrap_or_default()
}

/// A row: the stat's name and its priority slider. True when moved.
fn priority_row(ui: &mut egui::Ui, name: &str, weight: &mut f32, mark: bool) -> bool {
    let text = egui::RichText::new(name);
    ui.label(if mark { text.strong() } else { text });
    let moved = ui
        .add(egui::Slider::new(weight, 0.0..=TOP).step_by(0.5))
        .on_hover_text("0: never bought. Higher: bought sooner, at a higher cost a rank.")
        .changed();
    ui.end_row();
    moved
}

/// The active character, as the window needs it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Grower {
    pub name: String,
    /// Skill ids it has trained or specialised: the only skills experience can go on.
    pub trained: Vec<u32>,
    /// A profile made from its build, to start a new one from.
    pub build: XpProfile,
}

/// Its build's priorities on the sliders' scale, rounded to their step.
fn on_scale(mut p: XpProfile) -> XpProfile {
    let fit = |w: &mut f32| *w = (*w * TOP * 2.0).round() / 2.0;
    p.skills.values_mut().for_each(fit);
    p.attributes.iter_mut().for_each(fit);
    p.vitals.iter_mut().for_each(fit);
    p
}

#[derive(Default)]
pub(crate) struct GrowthProfiles {
    pub(crate) show: bool,
    /// Offline: its own profiles and a character, no session behind them.
    demo: Option<(Arc<XpProfiles>, Grower)>,
    /// The profile open in the editor.
    chosen: String,
    /// The name typed for a rename.
    rename: String,
    /// What the skill list is narrowed by.
    filter: String,
}

impl GrowthProfiles {
    /// The window on a war mage's profile, with nobody in the world.
    pub(crate) fn demo() -> Self {
        let build = XpProfile {
            name: "War mage".into(),
            skills: [
                (34, 1.0),
                (33, 0.9),
                (6, 0.7),
                (7, 0.7),
                (15, 0.6),
                (16, 0.6),
            ]
            .into(),
            attributes: [0.15, 0.45, 0.15, 0.15, 0.6, 0.6],
            vitals: [0.5, 0.2, 0.5],
        };
        let all = Arc::new(XpProfiles::default());
        all.put(on_scale(build.clone()));
        let me = Grower {
            name: "Fletch".into(),
            trained: build.skills.keys().copied().collect(),
            build,
        };
        all.assign(&me.name, Some("War mage"));
        GrowthProfiles {
            show: true,
            demo: Some((all, me)),
            ..Default::default()
        }
    }

    /// The window over `all`, for `me` when a character is in the world.
    fn draw(&mut self, egui: &egui::Context, all: &XpProfiles, me: Option<&Grower>) {
        let names = all.names();
        if !names.contains(&self.chosen) {
            self.chosen = names.first().cloned().unwrap_or_default();
            self.rename = self.chosen.clone();
        }
        let size = egui::vec2(560.0, 560.0);
        let rect = egui.viewport_rect();
        let at = egui::pos2(rect.width() * 0.5 - size.x * 0.5, 70.0);
        window("growth_profiles", at, size, 240, 8).show(egui, |ui| {
            ui.set_min_size(size - egui::vec2(16.0, 16.0));
            title_bar(ui, "growth_profiles", "Growth profiles");
            caption(
                ui,
                "A growth profile says what a character's experience is spent on. Each rank is \
                 bought where the cost for its priority is least; a stat at 0 is never bought. \
                 A character with no profile picked spends nothing.",
            );
            ui.horizontal(|ui| {
                for n in &names {
                    if ui.selectable_label(*n == self.chosen, n).clicked() {
                        self.chosen = n.clone();
                        self.rename = n.clone();
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui
                    .button("New")
                    .on_hover_text("A profile that buys nothing yet")
                    .clicked()
                {
                    let name = unused_name(&names, "Growth");
                    all.put(XpProfile {
                        name: name.clone(),
                        ..Default::default()
                    });
                    self.chosen = name.clone();
                    self.rename = name;
                }
                if let Some(me) = me {
                    let hover = "A profile filled in for this character's weapon and schools";
                    let label = format!("New from {}", me.name);
                    if ui.button(label).on_hover_text(hover).clicked() {
                        let name = unused_name(&names, &me.name);
                        let mut p = on_scale(me.build.clone());
                        p.name = name.clone();
                        all.put(p);
                        self.chosen = name.clone();
                        self.rename = name;
                    }
                }
                let Some(open) = all.get(&self.chosen) else {
                    return;
                };
                if ui.button("Copy").clicked() {
                    let name = unused_name(&names, &format!("{} copy", open.name));
                    all.put(XpProfile {
                        name: name.clone(),
                        ..open.clone()
                    });
                    self.chosen = name.clone();
                    self.rename = name;
                }
                if ui
                    .button("Delete")
                    .on_hover_text("Those growing by it grow by none")
                    .clicked()
                {
                    all.delete(&open.name);
                }
            });
            let Some(mut p) = all.get(&self.chosen) else {
                caption(ui, "no profile yet: make one above");
                return;
            };
            ui.horizontal(|ui| {
                ui.label("name");
                ui.add(egui::TextEdit::singleline(&mut self.rename).desired_width(180.0));
                let new = self.rename.trim().to_string();
                if new != p.name && ui.button("Rename").clicked() && all.rename(&p.name, &new) {
                    self.chosen = new.clone();
                    p.name = new;
                }
                if let Some(me) = me {
                    let mine = all.assigned(&me.name).as_deref() == Some(p.name.as_str());
                    let label = format!("{} grows by this", me.name);
                    let mut on = mine;
                    if ui.checkbox(&mut on, label).changed() {
                        all.assign(&me.name, on.then_some(p.name.as_str()));
                    }
                }
            });
            ui.separator();
            let mut moved = false;
            egui::ScrollArea::vertical().show(ui, |ui| {
                title(ui, "Attributes");
                egui::Grid::new("growth.attributes").show(ui, |ui| {
                    for (name, w) in ATTRIBUTE_NAMES.iter().zip(p.attributes.iter_mut()) {
                        moved |= priority_row(ui, name, w, false);
                    }
                });
                title(ui, "Vitals");
                egui::Grid::new("growth.vitals").show(ui, |ui| {
                    for (name, w) in VITAL_NAMES.iter().zip(p.vitals.iter_mut()) {
                        moved |= priority_row(ui, name, w, false);
                    }
                });
                title(ui, "Skills");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter)
                            .hint_text("search skills")
                            .desired_width(180.0),
                    );
                    if me.is_some() {
                        caption(ui, "in bold: trained by this character");
                    }
                });
                let needle = self.filter.trim().to_lowercase();
                let mut skills: Vec<(u32, &str)> = (SKILL_NAMES.iter().enumerate().skip(1))
                    .map(|(id, name)| (id as u32, *name))
                    .filter(|(_, name)| needle.is_empty() || name.to_lowercase().contains(&needle))
                    .collect();
                let trained = |id: &u32| me.is_some_and(|m| m.trained.contains(id));
                skills.sort_by_key(|(id, name)| (!trained(id), *name));
                egui::Grid::new("growth.skills").show(ui, |ui| {
                    for (id, name) in skills {
                        let mut w = p.skills.get(&id).copied().unwrap_or(0.0);
                        if priority_row(ui, name, &mut w, trained(&id)) {
                            p.skills.insert(id, w);
                            moved = true;
                        }
                    }
                });
            });
            if moved {
                all.put(p);
            }
        });
    }
}

impl Plugin for GrowthProfiles {
    fn name(&self) -> &str {
        "growth_profiles"
    }

    fn load(&mut self, settings: &Settings) {
        if let Some(v) = settings.get("growth_profiles.show") {
            self.show = v;
        }
    }

    fn save(&self, settings: &mut Settings) {
        settings.set("growth_profiles.show", self.show);
        XpProfiles::shared().flush(true);
    }

    fn ui(&mut self, cx: &mut Ctx, egui: &egui::Context) {
        let all: Arc<XpProfiles> = match (&self.demo, cx.try_client()) {
            (Some((all, _)), _) => all.clone(),
            (None, Some(c)) => c.xp_profiles.clone(),
            (None, None) => XpProfiles::shared(),
        };
        if let Some(ask) = super::take_open(cx.board, "growth_profiles") {
            self.show = ask.apply(self.show);
        }
        if !self.show {
            return;
        }
        let shown = self.demo.as_ref().map(|(_, me)| me.clone());
        let me = shown.or_else(|| {
            cx.try_client().map(|c| Grower {
                name: c.growth_name(),
                trained: (c.world.stats.skills.iter())
                    .filter(|s| s.advancement >= ac_world::stats::sac::TRAINED)
                    .map(|s| s.id)
                    .collect(),
                build: c.build_xp_profile(""),
            })
        });
        self.draw(egui, &all, me.as_ref().filter(|m| !m.name.is_empty()));
        if super::closed("growth_profiles") {
            self.show = false;
        }
    }

    fn key(&mut self, _cx: &mut Ctx, key: egui::Key, pressed: bool) -> bool {
        if pressed && crate::keys::bound("growth_profiles", key) {
            self.show = !self.show;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &egui::Context, panel: &mut GrowthProfiles, all: &XpProfiles, me: &Grower) {
        let mut out = ctx.run_ui(Default::default(), |ui| {
            panel.draw(ui.ctx(), all, Some(me));
        });
        out.textures_delta.clear();
    }

    #[test]
    fn the_window_opens_on_the_first_profile_and_changes_nothing_by_being_drawn() {
        let all = XpProfiles::default();
        let p = XpProfile {
            name: "Mage".into(),
            skills: [(34, 10.0)].into(),
            ..Default::default()
        };
        all.put(p.clone());
        let me = Grower {
            name: "Blargerton".into(),
            trained: vec![34],
            ..Default::default()
        };
        let mut panel = GrowthProfiles::default();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut panel, &all, &me);
        }
        assert_eq!(panel.chosen, "Mage");
        assert_eq!(all.get("Mage"), Some(p));
        assert_eq!(all.assigned("Blargerton"), None, "drawing picked a profile");
    }

    #[test]
    fn a_build_is_put_on_the_sliders_scale() {
        let build = XpProfile {
            skills: [(34, 1.0), (24, 0.0), (6, 0.7)].into(),
            attributes: [0.15, 0.45, 0.15, 0.15, 0.6, 0.6],
            vitals: [0.5, 0.2, 0.5],
            ..Default::default()
        };
        let p = on_scale(build);
        assert_eq!(p.skills[&34], 10.0);
        assert_eq!(p.skills[&24], 0.0);
        assert_eq!(p.skills[&6], 7.0);
        assert_eq!(p.attributes[1], 4.5);
        assert_eq!(p.vitals, [5.0, 2.0, 5.0]);
    }

    #[test]
    fn a_new_profile_gets_a_name_nobody_has() {
        let names = vec!["Growth".to_string(), "Growth 2".to_string()];
        assert_eq!(unused_name(&names, "Growth"), "Growth 3");
        assert_eq!(unused_name(&names, "Mage"), "Mage");
        assert_eq!(unused_name(&[], "  "), "Growth");
    }
}
