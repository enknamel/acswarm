//! The groups list (docs/squad-design.md section 14): who plays together and as what, kept in
//! `groups.json` in the config directory (names only). Each session is seated from it every
//! tick (`Client::take_seat`); the file is read again when another process wrote it, and the
//! fleet window edits it through the board ([`listed`], [`ask_edit`]).

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use ac_client::autoplay::Groups;

use crate::{egui, Blackboard, Ctx, Plugin, Value};

/// The file in the config directory.
pub const FILE_NAME: &str = "groups.json";
/// The board key the list in hand is kept on, for this process's windows.
pub const LIST_KEY: &str = "groups.list";
/// The board key a window puts an edited list on; taken, kept and written the same frame.
pub const EDIT_KEY: &str = "groups.edit";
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

/// The list as the store last said it on `board`; none before it has.
pub fn listed(board: &Blackboard) -> Groups {
    (board.get(LIST_KEY).cloned())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// Ask the store to take `edited` as the list and write it.
pub fn ask_edit(board: &mut Blackboard, edited: &Groups) {
    if let Ok(v) = serde_json::to_value(edited) {
        board.set_local(EDIT_KEY, v);
    }
}

/// The plugin: the list, its file, and each session's seat. It draws nothing.
#[derive(Default)]
pub struct GroupStore {
    groups: Groups,
    /// Where the list is kept; `None` is [`file_path`].
    path: Option<PathBuf>,
    /// The file's time as last read, and when it was last looked at.
    written: Option<SystemTime>,
    checked: Option<Instant>,
    /// The list in hand is the one on the board.
    said: bool,
}

impl GroupStore {
    /// A store over the list kept at `path`, for the tests.
    #[cfg(test)]
    pub(crate) fn at(path: PathBuf) -> Self {
        GroupStore {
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
        if !due {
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
                self.said = false;
            }
            Err(e) => tracing::warn!("groups: cannot read {}: {e}", path.display()),
        }
    }

    /// Take `edited` as the list and write it; a failed write is logged and the list still held.
    fn keep(&mut self, mut edited: Groups) {
        edited.tidy();
        let path = self.path();
        if let Err(e) = save_at(&path, &edited) {
            tracing::warn!("groups: cannot write {}: {e}", path.display());
        }
        self.written = crate::lobby::store::changed_at(&path);
        self.groups = edited;
        self.said = false;
    }

    /// Keep an edit a window asked for, read the file when due, and say the list on the board.
    fn settle(&mut self, board: &mut Blackboard, now: Instant) {
        let asked = board.get(EDIT_KEY).filter(|v| !v.is_null()).cloned();
        if let Some(v) = asked {
            board.set_local(EDIT_KEY, Value::Null);
            match serde_json::from_value(v) {
                Ok(edited) => self.keep(edited),
                Err(e) => tracing::warn!("groups: an edit that is no list: {e}"),
            }
        }
        self.refresh(now);
        if !self.said {
            if let Ok(v) = serde_json::to_value(&self.groups) {
                board.set_local(LIST_KEY, v);
                self.said = true;
            }
        }
    }
}

impl Plugin for GroupStore {
    fn name(&self) -> &str {
        "groups"
    }

    /// Seat the session's character as the list has it, or unseat one it no longer lists.
    fn tick(&mut self, cx: &mut Ctx) {
        self.settle(cx.board, cx.now);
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

    /// An edit made in a window this frame is kept before the next is drawn, sessions or none.
    fn ui(&mut self, cx: &mut Ctx, _egui: &egui::Context) {
        self.settle(cx.board, cx.now);
    }
}

#[cfg(test)]
mod tests;
