//! Keeps the machine from idle sleep while game sessions are live: asleep, it answers no server and
//! every session is dropped. macOS `caffeinate`, Linux `systemd-inhibit`, Windows
//! `SetThreadExecutionState`; elsewhere, or where the tool is missing, nothing is held.

/// The hold on the machine's idle sleep: taken while asked for, let go when not, or on drop.
#[derive(Default)]
pub struct KeepAwake {
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    Off,
    Held(os::Hold),
    /// Asked for and not to be had: not tried again every frame.
    Failed,
}

impl KeepAwake {
    /// Hold the machine awake (`on`) or let it sleep again; asked every frame, acting on a change.
    pub fn set(&mut self, on: bool) {
        match (on, &self.state) {
            (true, State::Off) => {
                self.state = match os::hold() {
                    Ok(h) => {
                        tracing::info!("awake: holding the machine from idle sleep");
                        State::Held(h)
                    }
                    Err(why) => {
                        tracing::warn!("awake: the machine may sleep under live sessions: {why}");
                        State::Failed
                    }
                };
            }
            (false, State::Off) | (true, _) => {}
            (false, _) => {
                if let State::Held(h) = std::mem::take(&mut self.state) {
                    os::release(h);
                    tracing::info!("awake: the machine may sleep again");
                }
            }
        }
    }

    /// Whether the hold is taken.
    pub fn is_held(&self) -> bool {
        matches!(self.state, State::Held(_))
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        self.set(false);
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod os {
    use std::process::{Child, Command, Stdio};

    pub(super) type Hold = Child;

    /// A helper that holds the sleep off and ends by itself when this process does.
    pub(super) fn hold() -> Result<Hold, String> {
        let pid = std::process::id().to_string();
        #[cfg(target_os = "macos")]
        let mut cmd = {
            // -i: no idle sleep; -w: only while this process lives.
            let mut c = Command::new("caffeinate");
            c.args(["-i", "-w", &pid]);
            c
        };
        #[cfg(target_os = "linux")]
        let mut cmd = {
            // The inhibitor lock lasts as long as its command: GNU tail ends with this process.
            let mut c = Command::new("systemd-inhibit");
            c.args(["--what=idle:sleep", "--who=acswarm", "--mode=block"]);
            c.arg("--why=game sessions are connected");
            c.args(["tail", &format!("--pid={pid}"), "-f", "/dev/null"]);
            c
        };
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{:?}: {e}", cmd.get_program()))
    }

    pub(super) fn release(mut held: Hold) {
        let _ = held.kill();
        let _ = held.wait();
    }
}

#[cfg(windows)]
mod os {
    pub(super) type Hold = ();

    /// The system stays awake till this is cleared (winbase.h).
    const ES_CONTINUOUS: u32 = 0x8000_0000;
    /// The system, not the display, is in use (winbase.h).
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;

    #[link(name = "kernel32")]
    extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }

    /// The state is the calling thread's: set and cleared on the one that ticks the sessions.
    pub(super) fn hold() -> Result<Hold, String> {
        // SAFETY: a Win32 call taking a flags word and no pointer; zero is its failure.
        match unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) } {
            0 => Err("SetThreadExecutionState refused".into()),
            _ => Ok(()),
        }
    }

    pub(super) fn release(_: Hold) {
        // SAFETY: as in `hold`.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod os {
    pub(super) type Hold = ();

    pub(super) fn hold() -> Result<Hold, String> {
        Err("no way known to hold this system awake".into())
    }

    pub(super) fn release(_: Hold) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letting_go_is_safe_held_or_not_and_asking_twice_takes_one_hold() {
        let mut k = KeepAwake::default();
        k.set(false);
        assert!(!k.is_held());
        k.set(true);
        let held = k.is_held();
        k.set(true);
        assert_eq!(k.is_held(), held);
        k.set(false);
        assert!(!k.is_held());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_is_held_awake_by_an_assertion_that_goes_with_the_hold() {
        let ours = || {
            let out = std::process::Command::new("pmset")
                .args(["-g", "assertions"])
                .output()
                .expect("pmset");
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            text.lines()
                .filter(|l| l.contains("PreventUserIdleSystemSleep") && l.contains("caffeinate"))
                .count()
        };
        let before = ours();
        let mut k = KeepAwake::default();
        k.set(true);
        assert!(k.is_held(), "caffeinate did not start");
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(ours(), before + 1, "no assertion against idle sleep");
        k.set(false);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(ours(), before, "the assertion outlived the hold");
    }
}
