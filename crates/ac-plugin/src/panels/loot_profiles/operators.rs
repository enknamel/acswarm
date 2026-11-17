//! The operators a condition row adds to the list of conditions: a "not" ticked on any one
//! (`Ask::Not`), and "any of these" (`Ask::Any`), a condition holding a list of its own.

use ac_client::profile::Ask;

use super::{ask_row, AskKind, Editor};

/// The "not" box at the head of a condition row: ticked, the condition is wrapped and holds when
/// what it asks does not; unticked, it is unwrapped again, its fields kept either way.
pub(super) fn not_toggle(ui: &mut egui::Ui, ask: &mut Ask) {
    let mut negated = matches!(ask, Ask::Not(_));
    let toggled = ui
        .checkbox(&mut negated, "not")
        .on_hover_text("Holds when this condition does not: epic spells, not a weapon")
        .changed();
    if !toggled {
        return;
    }
    let was = std::mem::replace(ask, Ask::Quest);
    *ask = match was {
        Ask::Not(inner) => *inner,
        other => Ask::Not(Box::new(other)),
    };
}

/// The condition a row edits: inside its "not", when it has one.
pub(super) fn negated_inner(ask: &mut Ask) -> &mut Ask {
    match ask {
        Ask::Not(inner) => inner,
        other => other,
    }
}

/// The conditions inside "any of these", one row each, with a line to add one: the condition
/// holds when any one of them does.
pub(super) fn any_rows(ui: &mut egui::Ui, salt: &str, asks: &mut Vec<Ask>, editor: &mut Editor) {
    ui.vertical(|ui| {
        let mut drop = None;
        for (i, ask) in asks.iter_mut().enumerate() {
            ui.horizontal_top(|ui| {
                if ui
                    .add(egui::Button::new("x").small())
                    .on_hover_text("Drop this choice")
                    .clicked()
                {
                    drop = Some(i);
                }
                ui.weak(if i == 0 { "either" } else { "or" });
                ui.vertical(|ui| ask_row(ui, &format!("{salt}.any{i}"), ask, editor));
            });
        }
        if let Some(i) = drop {
            asks.remove(i);
        }
        let mut adding: Option<AskKind> = None;
        egui::ComboBox::from_id_salt(format!("{salt}.anyadd"))
            .selected_text("add a choice")
            .width(120.0)
            .show_ui(ui, |ui| {
                for k in AskKind::ALL {
                    if ui
                        .selectable_label(false, k.label())
                        .on_hover_text(k.help())
                        .clicked()
                    {
                        adding = Some(k);
                    }
                }
            });
        if let Some(k) = adding {
            asks.push(k.blank());
        }
    });
}
