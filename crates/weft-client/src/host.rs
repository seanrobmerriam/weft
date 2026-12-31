//! The desktop host: runs commands for a session on the real clock.

use std::time::{Duration, Instant};

use weft_runtime::{CmdHandle, Host};
use weft_script::{CmdValue, Value};

/// Runs `time.after` on the real clock. Other commands are recorded as unsupported
/// until their capabilities arrive.
#[derive(Debug, Default)]
pub struct ClientHost {
    timers: Vec<(CmdHandle, Instant)>,
    unsupported: Vec<String>,
}

impl ClientHost {
    /// The earliest timer's deadline.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.timers.iter().map(|(_, at)| *at).min()
    }

    /// Removes and returns the timers due at `now`, earliest first.
    pub fn due(&mut self, now: Instant) -> Vec<CmdHandle> {
        let mut due: Vec<(CmdHandle, Instant)> = self
            .timers
            .iter()
            .copied()
            .filter(|(_, at)| *at <= now)
            .collect();
        due.sort_by_key(|(h, at)| (*at, *h));
        self.timers.retain(|(_, at)| *at > now);
        due.into_iter().map(|(h, _)| h).collect()
    }

    /// The commands started that this host can't run yet, as `module.op`, once each.
    pub fn unsupported(&self) -> &[String] {
        &self.unsupported
    }
}

impl Host for ClientHost {
    fn start(&mut self, handle: CmdHandle, cmd: &CmdValue) {
        if &*cmd.module == "time" && &*cmd.op == "after" {
            if let Some(Value::Duration(ms)) = cmd.args.first() {
                let wait = Duration::from_millis((*ms).max(0) as u64);
                self.timers.push((handle, Instant::now() + wait));
            }
            return;
        }
        let name = format!("{}.{}", cmd.module, cmd.op);
        if !self.unsupported.contains(&name) {
            self.unsupported.push(name);
        }
    }

    fn cancel(&mut self, handle: CmdHandle) {
        self.timers.retain(|(h, _)| *h != handle);
    }
}
