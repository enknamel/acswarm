//! The fleet panel's roster: one row an account remembered for the server, with where it stands.

use super::grouping::group_cells;
use super::{caption, cell, role_combo, Actions, FleetView, Status};
use crate::egui;

/// The roster rows.
pub(super) fn roster_table(ui: &mut egui::Ui, v: &FleetView, a: &mut Actions) {
    egui::Grid::new("fleet.roster")
        .striped(true)
        .spacing([10.0, 4.0])
        .min_col_width(20.0)
        .show(ui, |ui| {
            for h in [
                "Account",
                "Password",
                "Character",
                "Role",
                "Group",
                "Part",
                "Growth",
                "If missing",
                "Status",
                "",
            ] {
                caption(ui, h);
            }
            ui.end_row();
            for r in &v.sessions {
                let spec = &r.spec;
                match r.running {
                    Some(i) => {
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new(&spec.account).strong())
                                    .frame(false),
                            )
                            .on_hover_text("Running here: click to switch to it")
                            .clicked()
                        {
                            a.activate = Some(i);
                        }
                    }
                    None => {
                        ui.label(&spec.account);
                    }
                }
                if spec.password.is_empty() {
                    ui.label(egui::RichText::new("none").weak()).on_hover_text(
                        "No password saved for this account: type it in below and Add, \
                         or connect with it once and tick Remember",
                    );
                } else {
                    ui.label(egui::RichText::new("••••••").weak())
                        .on_hover_text("Kept in the login store in plain text");
                }
                cell(
                    ui,
                    110.0,
                    spec.character_name().unwrap_or("(first)"),
                    spec.character_name()
                        .unwrap_or("The first character on the account"),
                );
                let mut role = spec.role;
                if role_combo(ui, &format!("fleet.role.{}", r.index), &mut role) {
                    a.set_role.push((r.index, role));
                }
                // Grouped here too, so a character is placed before it is ever started.
                match spec.character_name() {
                    Some(name) => {
                        let salt = format!("roster.{}", r.index);
                        group_cells(ui, &salt, name, Some(spec.role), v, a);
                    }
                    None => {
                        ui.label(egui::RichText::new("—").weak())
                            .on_hover_text("Name its character to put it in a group");
                        ui.label("");
                    }
                }
                // By character name, so it is picked before the character is ever started.
                match spec.character_name() {
                    Some(name) => {
                        let all = ac_client::autoplay::growth::XpProfiles::shared();
                        let salt = format!("fleet.growth.{}", r.index);
                        super::super::growth_profiles::picker(ui, &salt, name, &all);
                    }
                    None => {
                        ui.label(egui::RichText::new("—").weak())
                            .on_hover_text("Name its character to pick its growth profile");
                    }
                }
                let create = spec
                    .create
                    .as_ref()
                    .map(|c| {
                        let s = c.summary();
                        if s.is_empty() {
                            "create".to_string()
                        } else {
                            format!("create: {s}")
                        }
                    })
                    .unwrap_or_else(|| "—".to_string());
                cell(ui, 150.0, egui::RichText::new(&create).small(), &create);
                let status = r.status.label();
                let colour = match r.status {
                    Status::Failed(_) => egui::Color32::from_rgb(230, 90, 90),
                    Status::InWorld(_) => egui::Color32::from_rgb(120, 220, 120),
                    _ => egui::Color32::from_gray(200),
                };
                cell(
                    ui,
                    170.0,
                    egui::RichText::new(&status).color(colour).small(),
                    &status,
                );
                ui.horizontal(|ui| {
                    if r.status.running() {
                        if ui
                            .add(egui::Button::new("Stop").small())
                            .on_hover_text("Disconnect and drop the session")
                            .clicked()
                        {
                            a.stop.push(r.index);
                        }
                    } else if ui
                        .add(egui::Button::new("Start").small())
                        .on_hover_text("Log in as another session of this process")
                        .clicked()
                    {
                        a.start.push(r.index);
                    }
                    if ui
                        .add(egui::Button::new("Remove").small())
                        .on_hover_text(
                            "Forget the account here and on the connect screen (stops it first)",
                        )
                        .clicked()
                    {
                        a.remove.push(r.index);
                    }
                });
                ui.end_row();
            }
        });
}
