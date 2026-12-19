//! The Groups window (docs/squad-design.md section 14): who plays together and as what, for
//! every character at once, kept in `groups.json` in the config directory (names only). Each
//! session is seated from it every tick (`Client::take_seat`), and the file is read again when
//! another process's window wrote it.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use ac_client::autoplay::{is_same_character, Group, GroupPart, Groups, SquadIdle};

use super::{caption, title_bar, window};
use crate::{egui, Ctx, Plugin, Settings};

/// The window's id and its action in [`crate::keys`].
pub(crate) const ID: &str = "groups";
/// The file in the config directory.
pub const FILE_NAME: &str = "groups.json";
/// How often the file is looked at for another process's write.
const CHECK_EVERY: Duration = Duration::from_secs(1);

/// Where the groups are kept.
pub fn file_path() -> PathBuf {
    ac_store::config_dir().join(FILE_NAME)
}

/// The groups in `path`, tidied; none when there is no file.
pub fn load_at(path: &Path) -> io::Result<Groups> {
    let mut groups: Groups = ac_store::read_json(path)?.unwrap_or_default();
    groups.tidy();
    Ok(groups)
}

/// Write `groups` to `path`: character names only, so readable as any config file is.
pub fn save_at(path: &Path, groups: &Groups) -> io::Result<()> {
    ac_store::write_json_atomic(path, groups, ac_store::Visibility::Normal)
}

/// What is typed in the window and not yet in the list.
#[derive(Default)]
struct Drafts {
    /// The next group's name.
    group: String,
    /// Each group's name as its box holds it, taken on leaving the box.
    names: Vec<String>,
    /// Each group's next member, typed.
    members: Vec<String>,
}

impl Drafts {
    /// One row a group, the name boxes holding `groups`' names.
    fn follow(&mut self, groups: &Groups) {
        self.names = groups.groups.iter().map(|g| g.name.clone()).collect();
        self.members.resize(groups.groups.len(), String::new());
    }
}

/// The plugin: the list, the window over it, and each session's seat.
#[derive(Default)]
pub(crate) struct GroupsPanel {
    pub show: bool,
    groups: Groups,
    /// Where the list is kept; `None` is [`file_path`].
    path: Option<PathBuf>,
    /// The file's time as last read, and when it was last looked at.
    written: Option<SystemTime>,
    checked: Option<Instant>,
    drafts: Drafts,
    /// The sample list of `--demo-ui`: no file is read or written.
    sample: bool,
}

impl GroupsPanel {
    /// Two sample groups, for a screenshot with no server.
    pub(crate) fn demo() -> Self {
        let member = |name: &str, part| ac_client::autoplay::GroupMember {
            name: name.into(),
            part,
        };
        let groups = Groups {
            groups: vec![
                Group {
                    name: "olthoi".into(),
                    members: vec![
                        member("Alys", GroupPart::Escort),
                        member("Alys Squad A", GroupPart::Leech),
                        member("Alys Squad B", GroupPart::Leech),
                    ],
                    leeches: SquadIdle::HideAndLeech,
                },
                Group {
                    name: "tuskers".into(),
                    members: vec![
                        member("Brannoc", GroupPart::Hunter),
                        member("Cole", GroupPart::Hunter),
                    ],
                    leeches: SquadIdle::WaitInTown,
                },
            ],
        };
        GroupsPanel {
            groups,
            sample: true,
            ..Default::default()
        }
    }

    /// A panel over the list kept at `path`, for the tests.
    #[cfg(test)]
    pub(crate) fn at(path: PathBuf) -> Self {
        GroupsPanel {
            path: Some(path),
            ..Default::default()
        }
    }

    fn path(&self) -> PathBuf {
        self.path.clone().unwrap_or_else(file_path)
    }

    /// Read the file when it was written since it was last read, looking every [`CHECK_EVERY`].
    /// One that will not parse is logged and the list in hand stands.
    fn refresh(&mut self, now: Instant) {
        let due = (self.checked).is_none_or(|t| now.duration_since(t) >= CHECK_EVERY);
        if !due || self.sample {
            return;
        }
        self.checked = Some(now);
        let path = self.path();
        let written = crate::lobby::store::changed_at(&path);
        if written == self.written {
            return;
        }
        self.written = written;
        match load_at(&path) {
            Ok(groups) => {
                tracing::info!(groups = groups.groups.len(), "groups: read");
                self.groups = groups;
                self.drafts.follow(&self.groups);
            }
            Err(e) => tracing::warn!("groups: cannot read {}: {e}", path.display()),
        }
    }

    /// Take `edited` as the list and write it; a failed write is logged and the list still held.
    fn keep(&mut self, mut edited: Groups) {
        edited.tidy();
        if !self.sample {
            let path = self.path();
            if let Err(e) = save_at(&path, &edited) {
                tracing::warn!("groups: cannot write {}: {e}", path.display());
            }
            self.written = crate::lobby::store::changed_at(&path);
        }
        self.groups = edited;
        self.drafts.follow(&self.groups);
    }
}

/// A combo of `all`, showing `label` of the one chosen.
fn pick<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    salt: (&str, usize, usize),
    value: &mut T,
    all: &[T],
    label: impl Fn(T) -> &'static str,
) -> egui::Response {
    egui::ComboBox::from_id_salt(salt)
        .selected_text(label(*value))
        .show_ui(ui, |ui| {
            for &one in all {
                ui.selectable_value(value, one, label(one));
            }
        })
        .response
}

/// One group's rows: its name, its leeches' order, its members and the next one.
fn draw_group(ui: &mut egui::Ui, i: usize, edited: &mut Groups, known: &[String], d: &mut Drafts) {
    let taken = |groups: &Groups, name: &str| groups.groups.iter().any(|g| g.name == name);
    let mut remove = false;
    ui.horizontal(|ui| {
        let name = egui::TextEdit::singleline(&mut d.names[i])
            .id_salt(("groups.name", i))
            .desired_width(150.0);
        if ui.add(name).lost_focus() {
            let typed = d.names[i].trim().to_string();
            if typed.is_empty() || taken(edited, &typed) {
                d.names[i] = edited.groups[i].name.clone();
            } else {
                edited.groups[i].name = typed;
            }
        }
        ui.label("leeches");
        let order = [SquadIdle::HideAndLeech, SquadIdle::WaitInTown];
        let leeches = &mut edited.groups[i].leeches;
        pick(
            ui,
            ("groups.leeches", i, 0),
            leeches,
            &order,
            SquadIdle::label,
        )
        .on_hover_text(
            "What the group's leeches do while its escort hunts alone between jobs: fly out \
             past the bounds of the dungeon he hunts and share his XP in one fellowship, or \
             stand at the town lifestone. On open ground they wait in town either way",
        );
        remove = ui.small_button("remove group").clicked();
    });
    let mut gone = None;
    for (j, m) in edited.groups[i].members.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.add_sized([170.0, 18.0], egui::Label::new(m.name.as_str()).truncate());
            pick(
                ui,
                ("groups.part", i, j),
                &mut m.part,
                &GroupPart::ALL,
                GroupPart::label,
            )
            .on_hover_text(
                "escort: leads the group, runs the jobs and kills for its leeches. Only \
                     one escort leads, the one whose name sorts first; any other escort hunts \
                     with the group as a hunter.\n\
                     leech: follows the escort as his squad.\n\
                     hunter: hunts on the group's board and follows nobody",
            );
            if ui
                .small_button("x")
                .on_hover_text("out of the group")
                .clicked()
            {
                gone = Some(j);
            }
        });
    }
    if let Some(j) = gone {
        edited.groups[i].members.remove(j);
    }
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        let free: Vec<&String> = (known.iter())
            .filter(|n| edited.row_of(n).is_none())
            .collect();
        let mut chosen = None;
        egui::ComboBox::from_id_salt(("groups.add", i))
            .selected_text("add a character")
            .show_ui(ui, |ui| {
                for name in &free {
                    if ui.selectable_label(false, name.as_str()).clicked() {
                        chosen = Some(name.to_string());
                    }
                }
                if free.is_empty() {
                    caption(ui, "every character playing here is in a group");
                }
            });
        let typed = egui::TextEdit::singleline(&mut d.members[i])
            .id_salt(("groups.typed", i))
            .hint_text("or a name")
            .desired_width(120.0);
        ui.add(typed);
        if ui.small_button("add").clicked() && !d.members[i].trim().is_empty() {
            chosen = Some(std::mem::take(&mut d.members[i]));
        }
        if let Some(name) = chosen {
            // Into this group, out of whichever had it.
            edited.place(i, &name, GroupPart::Hunter);
        }
    });
    if remove {
        edited.groups.remove(i);
        d.names.remove(i);
        d.members.remove(i);
    }
}

/// Draw the window over `groups`; the list as edited, when it was. `known` are the characters
/// playing in this process.
fn draw(egui: &egui::Context, groups: &Groups, known: &[String], d: &mut Drafts) -> Option<Groups> {
    let mut edited = groups.clone();
    let size = egui::vec2(430.0, 420.0);
    window(ID, egui::pos2(360.0, 80.0), size, 245, 8).show(egui, |ui| {
        ui.set_min_size(size - egui::vec2(16.0, 16.0));
        title_bar(ui, ID, "Groups");
        caption(
            ui,
            "Who plays together, and as what. A character in a group takes its team \
             settings from here; groups never share a target, a fellowship or a body",
        );
        egui::ScrollArea::vertical()
            .max_height(size.y - 110.0)
            .show(ui, |ui| {
                let mut i = 0;
                while i < edited.groups.len() {
                    let before = edited.groups.len();
                    draw_group(ui, i, &mut edited, known, d);
                    ui.separator();
                    // A group removed: the next one is at this index now.
                    if edited.groups.len() == before {
                        i += 1;
                    }
                }
            });
        ui.horizontal(|ui| {
            let name = egui::TextEdit::singleline(&mut d.group)
                .id_salt("groups.new")
                .hint_text("a new group's name")
                .desired_width(150.0);
            ui.add(name);
            let typed = d.group.trim().to_string();
            let free = !typed.is_empty() && edited.groups.iter().all(|g| g.name != typed);
            if ui
                .add_enabled(free, egui::Button::new("add group"))
                .clicked()
            {
                edited.groups.push(Group {
                    name: typed,
                    ..Default::default()
                });
                d.group.clear();
            }
        });
    });
    (edited != *groups).then_some(edited)
}

impl Plugin for GroupsPanel {
    fn name(&self) -> &str {
        ID
    }

    fn load(&mut self, settings: &Settings) {
        if let Some(v) = settings.get("groups.show") {
            self.show = v;
        }
    }

    fn save(&self, settings: &mut Settings) {
        settings.set("groups.show", self.show);
    }

    /// Seat the session's character as the list has it, or unseat one it no longer lists.
    fn tick(&mut self, cx: &mut Ctx) {
        self.refresh(cx.now);
        let session = cx.index;
        let Some(c) = cx.try_client() else { return };
        let name = c.world.stats.name.clone();
        if name.is_empty() {
            return;
        }
        let seat = self.groups.seat_of(&name);
        if c.group_seat() != seat.as_ref() {
            let (group, part) =
                (seat.as_ref()).map_or(("", ""), |s| (s.group.as_str(), s.part.label()));
            tracing::info!(session, character = %name, group, part, "groups: seated");
        }
        c.take_seat(seat);
    }

    fn ui(&mut self, cx: &mut Ctx, egui: &egui::Context) {
        if let Some(ask) = super::take_open(cx.board, ID) {
            self.show = ask.apply(self.show);
        }
        if !self.show {
            return;
        }
        self.refresh(cx.now);
        let mut known: Vec<String> = (cx.clients.iter())
            .map(|c| c.world.stats.name.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect();
        known.sort();
        known.dedup_by(|a, b| is_same_character(a, b));
        if self.drafts.names.len() != self.groups.groups.len() {
            self.drafts.follow(&self.groups);
        }
        if let Some(edited) = draw(egui, &self.groups, &known, &mut self.drafts) {
            self.keep(edited);
        }
        if super::closed(ID) {
            self.show = false;
        }
    }

    fn key(&mut self, _cx: &mut Ctx, key: egui::Key, pressed: bool) -> bool {
        if pressed && crate::keys::bound(ID, key) {
            self.show = !self.show;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests;
