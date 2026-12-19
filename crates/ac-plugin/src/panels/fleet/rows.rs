//! The fleet panel's character rows: the header, the full table, the compact lines, their cells.

use super::grouping::{absent_cells, free_rows, group_cells, header_cells, header_line, sections};
use super::{caption, fmt_distance, fmt_xp, Actions, FleetView, Request, Row};
use crate::egui;

const HEALTH: egui::Color32 = egui::Color32::from_rgb(200, 40, 40);
const STAMINA: egui::Color32 = egui::Color32::from_rgb(220, 180, 40);
const MANA: egui::Color32 = egui::Color32::from_rgb(50, 90, 220);
const GOLD: egui::Color32 = egui::Color32::from_rgb(255, 210, 90);

/// A cell of fixed width whose text is cut with an ellipsis when it
/// does not fit (the whole of it on hover), left-aligned.
pub(super) fn cell(ui: &mut egui::Ui, width: f32, text: impl Into<egui::RichText>, hover: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 16.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add(egui::Label::new(text.into()).truncate())
                .on_hover_text(hover);
        },
    );
}

/// A small filled bar with its percentage on it.
pub(super) fn bar(ui: &mut egui::Ui, width: f32, frac: f32, color: egui::Color32) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 14.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 2.0, egui::Color32::from_gray(40));
    let mut fill = rect;
    fill.set_width(rect.width() * frac.clamp(0.0, 1.0));
    p.rect_filled(fill, 2.0, color);
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("{}%", (frac.clamp(0.0, 1.0) * 100.0).round() as i32),
        egui::FontId::proportional(11.0),
        egui::Color32::WHITE,
    );
    resp.on_hover_text(format!("{:.0}%", frac.clamp(0.0, 1.0) * 100.0));
}

/// The name cell: a star for the leader, "me" for the session shown,
/// clickable for a session of this process.
pub(super) fn name_cell(ui: &mut egui::Ui, r: &Row, a: &mut Actions) {
    ui.horizontal(|ui| {
        if r.leader {
            ui.label(egui::RichText::new("★").color(GOLD))
                .on_hover_text("The leader: the others follow it");
        }
        let colour = if !r.alive() {
            egui::Color32::from_gray(140)
        } else if r.active {
            GOLD
        } else {
            egui::Color32::WHITE
        };
        let text = egui::RichText::new(&r.name).color(colour).strong();
        if r.local {
            let resp = ui
                .add(egui::Button::new(text).frame(false))
                .on_hover_text("A session of this process: click to switch to it");
            if resp.clicked() {
                a.activate = Some(r.key.session);
            }
        } else {
            ui.label(text)
                .on_hover_text(format!("Played by process \"{}\"", r.key.process));
        }
        if r.active {
            caption(ui, "me");
        }
        if let Some(role) = r.role {
            caption(ui, role.label());
        }
    });
}

/// The flags cell: following, flying, in a fellowship.
pub(super) fn flags(r: &Row) -> String {
    let mut f = Vec::new();
    if r.following {
        f.push("following");
    }
    if r.flying {
        f.push("flying");
    }
    if r.in_fellowship {
        f.push("fellow");
    }
    if !r.alive() {
        f.push("dead");
    }
    f.join(", ")
}

/// The per-row controls: autoplay and follow toggles, and stop.
pub(super) fn controls(ui: &mut egui::Ui, r: &Row, v: &FleetView, a: &mut Actions) {
    let mut auto = r.autoplay;
    if ui
        .checkbox(&mut auto, "")
        .on_hover_text("Play on its own")
        .changed()
    {
        a.ask.push((
            r.key.clone(),
            if auto {
                Request::AutoplayOn
            } else {
                Request::AutoplayOff
            },
        ));
    }
    let mut follow = r.following;
    // In a group, following is its part's: a request would only be undone by its seat.
    let seat = v.groups.row_of(&r.name);
    let by_group = seat.map(|(g, _)| format!("set by group {}", g.name));
    if ui
        .add_enabled(seat.is_none(), egui::Checkbox::new(&mut follow, ""))
        .on_disabled_hover_text(by_group.unwrap_or_default())
        .on_hover_text("Follow the leader")
        .changed()
    {
        a.ask.push((
            r.key.clone(),
            if follow {
                Request::FollowOn
            } else {
                Request::FollowOff
            },
        ));
    }
    if ui
        .add(egui::Button::new("stop").small())
        .on_hover_text("Autoplay off, journey and fight cancelled")
        .clicked()
    {
        a.ask.push((r.key.clone(), Request::Stop));
    }
}

/// The header under the title: the sums, the all-hands buttons and the
/// compact toggle.
pub(super) fn header(ui: &mut egui::Ui, v: &FleetView, compact: bool, a: &mut Actions) {
    let t = v.totals();
    ui.horizontal(|ui| {
        caption(
            ui,
            format!(
                "{} session{}, {} alive, health {}%, {} XP/h",
                t.sessions,
                if t.sessions == 1 { "" } else { "s" },
                t.alive,
                (t.avg_health * 100.0).round() as i32,
                fmt_xp(t.xp_per_hour)
            ),
        );
        if !v.on_bus {
            caption(ui, "· this process only (no --bus)");
        }
    });
    ui.horizontal(|ui| {
        let all = |a: &mut Actions, r: Request| {
            for row in &v.rows {
                a.ask.push((row.key.clone(), r));
            }
        };
        ui.label(egui::RichText::new("All:").small());
        if ui
            .add(egui::Button::new("autoplay on").small())
            .on_hover_text("Everyone plays on their own")
            .clicked()
        {
            all(a, Request::AutoplayOn);
        }
        if ui.add(egui::Button::new("autoplay off").small()).clicked() {
            all(a, Request::AutoplayOff);
        }
        if ui
            .add(egui::Button::new("regroup").small())
            .on_hover_text(
                "Everyone in no group drops their fight and comes to the leader; who follows \
                 in a group is set by its parts",
            )
            .clicked()
        {
            for row in free_rows(v) {
                a.ask.push((row.key.clone(), Request::Regroup));
            }
        }
        if ui
            .add(egui::Button::new("stop").small())
            .on_hover_text("Everyone: autoplay off, journeys and fights cancelled")
            .clicked()
        {
            all(a, Request::Stop);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(egui::Button::new("items").small())
                .on_hover_text("Search every character's inventory, online or not")
                .clicked()
            {
                a.items = true;
            }
            let mut c = compact;
            if ui
                .checkbox(&mut c, egui::RichText::new("compact").small())
                .on_hover_text("One line per character")
                .changed()
            {
                a.compact = Some(c);
            }
        });
    });
}

/// The full table: a header row a group when there are groups, then its members, playing or not.
pub(super) fn table(ui: &mut egui::Ui, v: &FleetView, a: &mut Actions) {
    let grouped = !v.groups.groups.is_empty();
    egui::Grid::new("fleet.rows")
        .striped(true)
        .spacing([10.0, 4.0])
        .min_col_width(20.0)
        .show(ui, |ui| {
            for h in [
                "Name", "From", "Lvl", "Health", "Stam", "Mana", "XP/h", "Where", "Leader",
                "Doing", "Flags", "Group", "Part", "Auto", "Follow", "",
            ] {
                caption(ui, h);
            }
            ui.end_row();
            for s in sections(v) {
                if grouped {
                    header_cells(ui, &s, v, a);
                    ui.end_row();
                }
                for line in &s.lines {
                    match line.row {
                        Some(r) => row_cells(ui, r, v, a),
                        None => absent_cells(ui, line.name, v, a),
                    }
                    ui.end_row();
                }
            }
        });
}

/// One playing character's cells in the table.
fn row_cells(ui: &mut egui::Ui, r: &Row, v: &FleetView, a: &mut Actions) {
    name_cell(ui, r, a);
    ui.label(
        egui::RichText::new(if r.local {
            "here".to_string()
        } else {
            r.key.process.clone()
        })
        .small(),
    );
    ui.label(format!("{}", r.level));
    bar(ui, 56.0, r.health, HEALTH);
    bar(ui, 44.0, r.stamina, STAMINA);
    bar(ui, 44.0, r.mana, MANA);
    match r.xp_per_hour {
        Some(x) => {
            ui.label(fmt_xp(x))
                .on_hover_text(format!("{} XP unspent", r.available_xp));
        }
        None => {
            ui.label(egui::RichText::new("…").weak())
                .on_hover_text("Not watched long enough yet");
        }
    }
    cell(ui, 140.0, r.place.as_str(), &r.place);
    ui.label(match r.to_leader {
        Some(d) => fmt_distance(d),
        None if r.leader => "—".to_string(),
        None => "?".to_string(),
    });
    cell(ui, 150.0, r.doing.as_str(), &r.doing);
    let f = flags(r);
    cell(ui, 104.0, egui::RichText::new(&f).small(), &f);
    group_cells(ui, &r.name, &r.name, r.role, v, a);
    controls(ui, r, v, a);
}

/// One line per character, for a leader's screen.
pub(super) fn lines(ui: &mut egui::Ui, v: &FleetView, a: &mut Actions) {
    let grouped = !v.groups.groups.is_empty();
    for s in sections(v) {
        if grouped {
            header_line(ui, &s, v);
        }
        for line in &s.lines {
            match line.row {
                Some(r) => line_of(ui, r, v, a),
                None => drop(ui.weak(format!("{}: not playing", line.name))),
            }
        }
    }
}

/// One playing character's line.
fn line_of(ui: &mut egui::Ui, r: &Row, v: &FleetView, a: &mut Actions) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        name_cell(ui, r, a);
        ui.label(egui::RichText::new(format!("L{}", r.level)).small());
        bar(ui, 40.0, r.health, HEALTH);
        bar(ui, 30.0, r.stamina, STAMINA);
        bar(ui, 30.0, r.mana, MANA);
        ui.label(
            egui::RichText::new(match r.xp_per_hour {
                Some(x) => format!("{}/h", fmt_xp(x)),
                None => "…/h".to_string(),
            })
            .small(),
        );
        let mut where_ = r.place.clone();
        if let Some(d) = r.to_leader {
            where_ = format!("{where_}, {} off", fmt_distance(d));
        }
        cell(ui, 150.0, egui::RichText::new(&where_).small(), &where_);
        cell(ui, 150.0, egui::RichText::new(&r.doing).small(), &r.doing);
        let f = flags(r);
        if !f.is_empty() {
            cell(
                ui,
                90.0,
                egui::RichText::new(&f)
                    .small()
                    .color(egui::Color32::from_gray(170)),
                &f,
            );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            controls(ui, r, v, a);
        });
    });
}
