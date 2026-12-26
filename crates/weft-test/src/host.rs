//! The test host: it runs no effects. Commands wait until a test resolves them, and
//! timers fire when a test advances the virtual clock.

use weft_runtime::{CmdHandle, Host};
use weft_script::{CmdValue, Value};

/// A host with a virtual clock that never touches the network, clock or storage.
#[derive(Debug, Default)]
pub struct TestHost {
    /// Virtual time in milliseconds since the test started.
    pub now: i64,
    /// Running `time.after` commands and when they are due.
    timers: Vec<(CmdHandle, i64)>,
}

impl TestHost {
    /// The earliest timer due at or before `until`, removed from the host.
    pub fn take_due(&mut self, until: i64) -> Option<(CmdHandle, i64)> {
        let i = self
            .timers
            .iter()
            .enumerate()
            .filter(|(_, (_, due))| *due <= until)
            .min_by_key(|(_, (h, due))| (*due, *h))
            .map(|(i, _)| i)?;
        Some(self.timers.remove(i))
    }

    /// Forgets a command the test resolved by hand.
    pub fn forget(&mut self, handle: CmdHandle) {
        self.timers.retain(|(h, _)| *h != handle);
    }
}

impl Host for TestHost {
    fn start(&mut self, handle: CmdHandle, cmd: &CmdValue) {
        if &*cmd.module == "time" && &*cmd.op == "after" {
            if let Some(Value::Duration(ms)) = cmd.args.first() {
                self.timers.push((handle, self.now.saturating_add(*ms)));
            }
        }
    }

    fn cancel(&mut self, handle: CmdHandle) {
        self.forget(handle);
    }
}
