//! The fleet panel's groups (docs/squad-design.md section 14): the character rows a section a
//! group, each group's header, and the group and part choices on a row. An edit goes back as
//! `Actions::groups`, the whole list, which the store keeps (`crate::groups`).

use ac_client::autoplay::{is_same_character, Group, GroupMember, GroupPart, Groups, SquadIdle};

use super::{caption, cell, Actions, FleetView, Row};
use crate::{egui, Role};

const WARNING: egui::Color32 = egui::Color32::from_rgb(240, 170, 60);
/// A group's name on its header.
const HEADING: egui::Color32 = egui::Color32::from_rgb(150, 200, 255);
/// The width of the group column: its choice on a row, the leeches' order on a header.
const GROUP_WIDTH: f32 = 112.0;

/// One group's rows, or those of the characters in none (`group` is `None`).
#[derive(Debug, PartialEq)]
pub(crate) struct Section<'a> {
    /// The group, by its place in the list.
    pub(crate) group: Option<usize>,
    pub(crate) lines: Vec<Line<'a>>,
}

/// One character of a section: playing (`row`) or only listed in its group.
#[derive(Debug, PartialEq)]
pub(crate) struct Line<'a> {
    pub(crate) name: &'a str,
    pub(crate) row: Option<&'a Row>,
}

/// The rows by group, in the list's order, each member there playing or not, its leader first;
/// then the characters in no group. With no groups, one section and no header.
pub(crate) fn sections(v: &FleetView) -> Vec<Section<'_>> {
    let playing = |name: &str| v.rows.iter().find(|r| is_same_character(&r.name, name));
    let mut out: Vec<Section> = (v.groups.groups.iter().enumerate())
        .map(|(i, g)| {
            let mut lines: Vec<Line> = (g.members.iter())
                .map(|m| Line {
                    name: &m.name,
                    row: playing(&m.name),
                })
                .collect();
            let leads = |l: &Line| g.leader().is_some_and(|n| is_same_character(n, l.name));
            lines.sort_by_key(|l| !leads(l));
            Section {
                group: Some(i),
                lines,
            }
        })
        .collect();
    let rest: Vec<Line> = (v.rows.iter())
        .filter(|r| v.groups.row_of(&r.name).is_none())
        .map(|r| Line {
            name: &r.name,
            row: Some(r),
        })
        .collect();
    if !rest.is_empty() || out.is_empty() {
        out.push(Section {
            group: None,
            lines: rest,
        });
    }
    out
}

/// The playing characters in no group: whom a fleet follow request is for, a grouped one
/// following as its part says (its seat would undo the request next tick).
pub(crate) fn free_rows(v: &FleetView) -> impl Iterator<Item = &Row> {
    (v.rows.iter()).filter(|r| v.groups.row_of(&r.name).is_none())
}

/// How many lines the rows take, headers counted: what the window's height is worked from.
pub(crate) fn line_count(v: &FleetView) -> usize {
    let sections = sections(v);
    let headers = if v.groups.groups.is_empty() {
        0
    } else {
        sections.len()
    };
    headers + sections.iter().map(|s| s.lines.len()).sum::<usize>()
}

/// What a group's header says of its escorts, and whether it is a warning: leeches with no
/// escort follow nobody, and of several escorts one leads.
pub(crate) fn escort_note(g: &Group) -> Option<(String, bool)> {
    let count = |part| g.members.iter().filter(|m| m.part == part).count();
    match (g.leader(), count(GroupPart::Escort)) {
        (None, _) if count(GroupPart::Leech) > 0 => {
            Some(("no escort for its leeches".to_string(), true))
        }
        (None, _) => None,
        (Some(leader), 1) => Some((format!("{leader} leads"), false)),
        (Some(leader), n) => Some((
            format!("{n} escorts: {leader} leads, the others hunt"),
            false,
        )),
    }
}

/// The part a character is given on joining a group: what its fleet role is nearest to.
pub(crate) fn part_for(role: Option<Role>) -> GroupPart {
    match role {
        Some(Role::Escort) => GroupPart::Escort,
        Some(Role::Squad) => GroupPart::Leech,
        _ => GroupPart::Hunter,
    }
}

/// Where a row's group choice sends its character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Move {
    /// Out of every group.
    Out,
    /// Into the group at this place in the list.
    To(usize),
    /// Into a group made for it, named by [`Groups::tidy`].
    New,
}

/// `groups` with `name` moved: its part kept from the group it leaves, else `fresh`.
pub(crate) fn moved(groups: &Groups, name: &str, to: Move, fresh: GroupPart) -> Groups {
    let mut edited = groups.clone();
    let part = groups.row_of(name).map_or(fresh, |(_, m)| m.part);
    edited.remove(name);
    let index = match to {
        Move::Out => return edited,
        Move::To(i) => i,
        Move::New => {
            edited.groups.push(Group::default());
            edited.groups.len() - 1
        }
    };
    edited.place(index, name, part);
    // A group made here has its name before the next frame draws it.
    edited.tidy();
    edited
}

/// The list as edited so far this frame, else as drawn.
fn editing<'a>(v: &'a FleetView, a: &'a mut Actions) -> &'a mut Groups {
    a.groups.get_or_insert_with(|| v.groups.clone())
}

/// A row's two cells: the group its character is in, and its part there. `salt` tells the
/// row's widgets apart, `role` is its fleet role when the roster knows it.
pub(super) fn group_cells(
    ui: &mut egui::Ui,
    salt: &str,
    name: &str,
    role: Option<Role>,
    v: &FleetView,
    a: &mut Actions,
) {
    let seat = v.groups.row_of(name);
    let at = seat.and_then(|(g, _)| v.groups.groups.iter().position(|x| x.name == g.name));
    let mut to = None;
    egui::ComboBox::from_id_salt(("fleet.group", salt))
        .selected_text(seat.map_or("none", |(g, _)| g.name.as_str()))
        .width(GROUP_WIDTH)
        .show_ui(ui, |ui| {
            if ui.selectable_label(at.is_none(), "none").clicked() {
                to = Some(Move::Out);
            }
            for (i, g) in v.groups.groups.iter().enumerate() {
                if ui.selectable_label(at == Some(i), &g.name).clicked() {
                    to = Some(Move::To(i));
                }
            }
            if ui.selectable_label(false, "new group…").clicked() {
                to = Some(Move::New);
            }
        })
        .response
        .on_hover_text(
            "The group this character plays in: its team settings come from the group, and \
             it shares targets, a fellowship and bodies with that group alone",
        );
    if let Some(to) = to.filter(|t| *t != at.map_or(Move::Out, Move::To)) {
        *editing(v, a) = moved(&v.groups, name, to, part_for(role));
    }
    let Some((_, member)) = seat else {
        ui.label("");
        return;
    };
    let mut part = member.part;
    egui::ComboBox::from_id_salt(("fleet.part", salt))
        .selected_text(part.label())
        .width(64.0)
        .show_ui(ui, |ui| {
            for p in GroupPart::ALL {
                ui.selectable_value(&mut part, p, p.label());
            }
        })
        .response
        .on_hover_text(
            "escort: leads the group, runs the jobs and kills for its leeches. Only one \
             escort leads, the one whose name sorts first; any other hunts as a hunter.\n\
             leech: follows the escort as his squad.\n\
             hunter: hunts on the group's board and follows nobody",
        );
    if part != member.part {
        let members = editing(v, a).groups.iter_mut().flat_map(|g| &mut g.members);
        for m in members.filter(|m| is_same_character(&m.name, name)) {
            m.part = part;
        }
    }
}

/// A group's name in a box: typed over and taken on leaving it, unless blank or another's.
fn name_box(ui: &mut egui::Ui, i: usize, v: &FleetView, a: &mut Actions) {
    let g = &v.groups.groups[i];
    let id = egui::Id::new(("fleet.group.name", &g.name));
    let mut draft = (ui.data(|d| d.get_temp::<String>(id))).unwrap_or_else(|| g.name.clone());
    let resp = ui
        .add(
            egui::TextEdit::singleline(&mut draft)
                .desired_width(120.0)
                .text_color(HEADING),
        )
        .on_hover_text("The group's name: type over it to rename the group");
    if !resp.lost_focus() {
        ui.data_mut(|d| d.insert_temp(id, draft));
        return;
    }
    ui.data_mut(|d| d.remove::<String>(id));
    let typed = draft.trim();
    let taken = v.groups.groups.iter().any(|x| x.name == typed);
    if !typed.is_empty() && !taken {
        editing(v, a).groups[i].name = typed.to_string();
    }
}

/// How many of a group's members are playing.
fn playing_of(s: &Section) -> String {
    let on = s.lines.iter().filter(|l| l.row.is_some()).count();
    format!("{on} of {} playing", s.lines.len())
}

/// The cells of a section's header row in the table, under its `columns`: a group's name box,
/// its count, its escort note, its leeches' order and Remove; "no group" for the rest.
pub(super) fn header_cells(ui: &mut egui::Ui, s: &Section, v: &FleetView, a: &mut Actions) {
    let blanks = |ui: &mut egui::Ui, n: usize| (0..n).for_each(|_| drop(ui.label("")));
    let Some(i) = s.group else {
        ui.label(egui::RichText::new("no group").strong());
        blanks(ui, 8);
        let own = "Each plays by its own team settings, on one board with the others in none";
        let said = egui::RichText::new("own team settings").weak().small();
        cell(ui, 150.0, said, own);
        blanks(ui, 6);
        return;
    };
    let g = &v.groups.groups[i];
    name_box(ui, i, v, a);
    caption(ui, "group");
    blanks(ui, 5);
    cell(ui, 140.0, egui::RichText::new(playing_of(s)).small(), "");
    blanks(ui, 1);
    match escort_note(g) {
        Some((note, warns)) => {
            let (colour, hover) = if warns {
                (
                    WARNING,
                    "Leeches follow their group's escort: make one member its escort",
                )
            } else {
                let hover = "The escort whose name sorts first leads; any other hunts as a hunter";
                (ui.visuals().text_color(), hover)
            };
            let said = egui::RichText::new(&note).small().color(colour);
            cell(ui, 150.0, said, hover);
        }
        None => blanks(ui, 1),
    }
    caption(ui, "leeches");
    let mut leeches = g.leeches;
    egui::ComboBox::from_id_salt(("fleet.leeches", i))
        .selected_text(leeches.label())
        .width(GROUP_WIDTH)
        .show_ui(ui, |ui| {
            for idle in [SquadIdle::HideAndLeech, SquadIdle::WaitInTown] {
                ui.selectable_value(&mut leeches, idle, idle.label());
            }
        })
        .response
        .on_hover_text(
            "What the group's leeches do while its escort hunts alone between jobs: fly out \
             past the bounds of the dungeon he hunts and share his XP in one fellowship, or \
             stand at the town lifestone. On open ground they wait in town either way",
        );
    if leeches != g.leeches {
        editing(v, a).groups[i].leeches = leeches;
    }
    jobs_menu(ui, i, g, v, a);
    fellows_menu(ui, i, g, v, a);
    if ui
        .add(egui::Button::new("remove").small())
        .on_hover_text("Remove the group: its characters play by their own team settings again")
        .clicked()
    {
        editing(v, a).groups.remove(i);
    }
    blanks(ui, 2);
}

/// How many a fellowship holds, its leader counted (ACE `Entity/Fellowship.cs`, `MaxFellows`).
const MAX_FELLOWS: usize = 9;

/// What a group's fellowship button says: how many the player put in it.
pub(crate) fn fellows_label(g: &Group) -> String {
    match &g.fellows {
        None => "fellowship: best XP".to_string(),
        Some(names) => format!("fellowship: {}", names.len()),
    }
}

/// `g`'s fellowship with `name` put in or taken out, in its members' order, nine at most; a
/// group on the best XP share starts from every member.
pub(crate) fn fellows_with(g: &Group, name: &str, on: bool) -> Vec<String> {
    let has = |n: &str| g.fellows.as_ref().is_none_or(|f| f.iter().any(|x| x == n));
    (g.members.iter().map(|m| m.name.as_str()))
        .filter(|n| if *n == name { on } else { has(n) })
        .take(MAX_FELLOWS)
        .map(String::from)
        .collect()
}

/// A group's one fellowship: a menu of its members, ticked while in it.
fn fellows_menu(ui: &mut egui::Ui, i: usize, g: &Group, v: &FleetView, a: &mut Actions) {
    let menu = ui.menu_button(egui::RichText::new(fellows_label(g)).small(), |ui| {
        if ui.button("best XP share").clicked() {
            editing(v, a).groups[i].fellows = None;
        }
        ui.separator();
        for m in &g.members {
            let was = g.fellows.as_ref().is_none_or(|f| f.contains(&m.name));
            let mut on = was;
            ui.checkbox(&mut on, format!("{} ({})", m.name, m.part.label()));
            if on != was {
                editing(v, a).groups[i].fellows = Some(fellows_with(g, &m.name, on));
            }
        }
    });
    menu.response.on_hover_text(
        "Who is in the group's one fellowship, its escort or not; a fellowship holds nine. \
         Best XP share: the escort and every leech his XP is shared with (all level 50 or \
         above, or within 10 levels of him), else the leeches alone",
    );
}

/// What a group's jobs button says: how many of the jobs its escort runs.
pub(crate) fn jobs_label(g: &Group) -> String {
    match &g.jobs {
        None => "jobs: his own".to_string(),
        Some(jobs) if jobs.is_empty() => "jobs: none".to_string(),
        Some(jobs) => format!("jobs: {}", jobs.len()),
    }
}

/// `g`'s jobs with `id` put on or taken off, in the order they are best in; a group on its
/// escort's own list starts from every job.
pub(crate) fn jobs_with(g: &Group, id: &str, on: bool) -> Vec<String> {
    let all = ac_client::autoplay::job_titles();
    let has = |q: &str| g.jobs.as_ref().is_none_or(|j| j.iter().any(|x| x == q));
    (all.iter().map(|(q, _)| *q))
        .filter(|q| if *q == id { on } else { has(q) })
        .map(String::from)
        .collect()
}

/// A group's jobs: a menu of every job, ticked while its escort runs it.
fn jobs_menu(ui: &mut egui::Ui, i: usize, g: &Group, v: &FleetView, a: &mut Actions) {
    let menu = ui.menu_button(egui::RichText::new(jobs_label(g)).small(), |ui| {
        if ui.button("none: he only hunts").clicked() {
            editing(v, a).groups[i].jobs = Some(Vec::new());
        }
        if ui.button("his own list").clicked() {
            editing(v, a).groups[i].jobs = None;
        }
        ui.separator();
        for (id, title) in ac_client::autoplay::job_titles() {
            let was = g.jobs.as_ref().is_none_or(|j| j.iter().any(|x| x == id));
            let mut on = was;
            let name = if title.is_empty() { id } else { title };
            ui.checkbox(&mut on, name).on_hover_text(id);
            if on != was {
                editing(v, a).groups[i].jobs = Some(jobs_with(g, id, on));
            }
        }
    });
    menu.response.on_hover_text(
        "The quests the group's escort takes the squad through before he hunts, best first. \
         One unticked is put down at once; with none he only hunts",
    );
}

/// The cells of a member that is not playing: its name, and its group and part to change.
pub(super) fn absent_cells(ui: &mut egui::Ui, name: &str, v: &FleetView, a: &mut Actions) {
    ui.label(egui::RichText::new(name).weak());
    ui.label(egui::RichText::new("not playing").weak().small());
    (0..9).for_each(|_| drop(ui.label("")));
    group_cells(ui, name, name, None, v, a);
    (0..3).for_each(|_| drop(ui.label("")));
}

/// A section's header on one line, for the compact view: read here, changed in the table.
pub(super) fn header_line(ui: &mut egui::Ui, s: &Section, v: &FleetView) {
    ui.horizontal(|ui| {
        let Some(g) = s.group.map(|i| &v.groups.groups[i]) else {
            ui.label(egui::RichText::new("no group").strong().small());
            return;
        };
        ui.label(egui::RichText::new(&g.name).strong().small().color(HEADING));
        caption(
            ui,
            format!("{}, leeches {}", playing_of(s), g.leeches.label()),
        );
        if let Some((note, warns)) = escort_note(g) {
            let colour = if warns {
                WARNING
            } else {
                egui::Color32::from_gray(170)
            };
            ui.label(egui::RichText::new(note).small().color(colour));
        }
    });
}

/// Two sample groups over the demo's characters, for a screenshot with no server.
pub(crate) fn demo_groups() -> Groups {
    let member = |name: &str, part| GroupMember {
        name: name.into(),
        part,
    };
    Groups {
        groups: vec![
            Group {
                name: "olthoi".into(),
                members: vec![
                    member("Reborn", GroupPart::Escort),
                    member("Alys", GroupPart::Leech),
                    member("Reborn Squad B", GroupPart::Leech),
                ],
                leeches: SquadIdle::HideAndLeech,
                jobs: None,
                fellows: None,
            },
            Group {
                name: "tuskers".into(),
                members: vec![member("Brannoc", GroupPart::Leech)],
                leeches: SquadIdle::WaitInTown,
                jobs: Some(Vec::new()),
                fellows: None,
            },
        ],
    }
}

#[cfg(test)]
mod tests;
