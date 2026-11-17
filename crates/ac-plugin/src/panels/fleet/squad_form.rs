//! The fleet panel's squad line (see `crate::squad`): what each member is made as, and Make squad.

use super::{caption, combo, Actions, FleetView, HERITAGES, SEXES, TEMPLATES, TOWNS};
use crate::egui;

/// The squad line: what each member is made as, and the button that makes them for the session
/// being played, which escorts them.
pub(super) fn squad_form(
    ui: &mut egui::Ui,
    v: &FleetView,
    t: &mut crate::squad::Template,
    a: &mut Actions,
) {
    let pick = |ui: &mut egui::Ui, id: &str, value: &mut String, labels: &[&str]| {
        let mut i = labels
            .iter()
            .position(|l| l.eq_ignore_ascii_case(value))
            .unwrap_or(0);
        if combo(ui, id, &mut i, labels) {
            *value = labels[i].to_string();
        }
    };
    ui.horizontal(|ui| {
        caption(ui, "Squad");
        ui.add(egui::DragValue::new(&mut t.count).range(1..=crate::squad::MAX_MEMBERS))
            .on_hover_text("Members; with the escort, the 9 a fellowship holds");
        pick(ui, "fleet.squad.template", &mut t.template, &TEMPLATES);
        pick(ui, "fleet.squad.heritage", &mut t.heritage, &HERITAGES);
        let sexes: Vec<&str> = SEXES.iter().map(|s| s.0).collect();
        pick(ui, "fleet.squad.sex", &mut t.sex, &sexes);
        pick(ui, "fleet.squad.town", &mut t.town, &TOWNS);
        let hover = match &v.active_account {
            Some(acct) => format!(
                "Remember an account for each member, created on first Start, playing as squad; \
                 {acct} escorts them"
            ),
            None => "No session is being played".to_string(),
        };
        if ui
            .add_enabled(v.active_account.is_some(), egui::Button::new("Make squad"))
            .on_hover_text(hover)
            .clicked()
        {
            a.make_squad = true;
        }
    });
}
