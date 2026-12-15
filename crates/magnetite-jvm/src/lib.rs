// Embedded JVM host for the plugin bridge. See docs/src/architecture/jvm-abi.md.

mod channels;
mod downcalls;
pub mod events;
mod jvm;
mod leaf;
mod lending;
mod stack;
mod table;
pub mod wire;

pub use channels::{ChannelSink, set_channel_sink};
pub use jvm::JvmConfig;
pub use lending::Lending;
pub use table::{ABI_VERSION, EVENT_KINDS, EventKind, Host, PLAYER_STATE_LEN, WORLD_INFO_LEN};

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};
use table::NativeTable;

/// Event flag bit set when any listener exists.
pub const HAS_ANY: u8 = 1;

/// First buffer size for upcalls that return text.
const FIRST_CAP: usize = 4096;

/// The running bridge. Upcalls must be made on the Server thread unless noted.
#[derive(Clone, Copy)]
pub struct Bridge {
    table: &'static NativeTable,
    flags: &'static [AtomicU8; table::EVENT_KINDS],
}

static STARTED: OnceLock<()> = OnceLock::new();

// Calls an upcall under the buffer rule, retrying once with the full length.
fn sized_call(
    mut call: impl FnMut(*mut u8, i32) -> i32,
    length: impl Fn(i32) -> Option<usize>,
    exhausted: Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; FIRST_CAP];
    for _ in 0..2 {
        let n = length(call(buf.as_mut_ptr(), buf.len() as i32))?;
        if n <= buf.len() {
            buf.truncate(n);
            return Some(buf);
        }
        buf = vec![0u8; n];
    }
    exhausted
}

// The upcall returns the byte length, or a negative value when it has no answer.
fn buffered(call: impl FnMut(*mut u8, i32) -> i32) -> Option<Vec<u8>> {
    sized_call(call, |n| usize::try_from(n).ok(), None)
}

fn lines(bytes: Vec<u8>) -> Vec<String> {
    String::from_utf8_lossy(&bytes)
        .split('\n')
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

// Login upcalls return zero to allow, or the reason length plus one.
fn verdict(call: impl FnMut(*mut u8, i32) -> i32) -> Option<String> {
    let reason = sized_call(
        call,
        |r| usize::try_from(r.saturating_sub(1)).ok(),
        Some(Vec::new()),
    )?;
    Some(String::from_utf8_lossy(&reason).into_owned())
}

impl Bridge {
    /// Starts the JVM, binds the table and loads plugins. Call it on the thread that will be the Server thread.
    pub fn start(config: &JvmConfig, host: std::sync::Arc<dyn Host>) -> anyhow::Result<Self> {
        if STARTED.set(()).is_err() {
            anyhow::bail!("the JVM can only be started once per process");
        }
        stack::ready();
        table::set_host(host);
        let (table, flags) = table::new_table();
        jvm::start(config, table)?;
        let missing = table.missing_upcalls();
        if !missing.is_empty() {
            anyhow::bail!("bridge did not register upcalls {missing:?}");
        }
        Ok(Self { table, flags })
    }

    /// True when some plugin listens to the event kind.
    pub fn has(&self, kind: EventKind) -> bool {
        self.listening(kind as u16)
    }

    /// Runs sync plugin tasks for the main window.
    pub fn run_tasks(&self, tick: i64) {
        if let Some(f) = leaf::gate(self.table.up_run_tasks) {
            f(tick);
        }
    }

    /// Fires the join event.
    pub fn player_join(&self, id: i32) {
        if let Some(f) = leaf::gate(self.table.up_player_join) {
            f(id);
        }
    }

    /// Fires the quit event.
    pub fn player_quit(&self, id: i32) {
        if let Some(f) = leaf::gate(self.table.up_player_quit) {
            f(id);
        }
    }

    /// Fires move events and returns which ones were cancelled.
    pub fn player_moves(&self, ids: &[i32], moves: &[[f64; 10]]) -> Vec<bool> {
        let mut cancelled = vec![0u8; ids.len()];
        if let Some(f) = leaf::gate(self.table.up_player_moves) {
            f(
                ids.len() as i32,
                ids.as_ptr(),
                moves.as_ptr().cast(),
                cancelled.as_mut_ptr(),
            );
        }
        cancelled.into_iter().map(|c| c != 0).collect()
    }

    /// Fires the chat pipeline. Zero leaves the line to Rust, one means Java handled it.
    pub fn player_chat(&self, id: i32, message: &str) -> i32 {
        leaf::gate(self.table.up_player_chat)
            .map_or(0, |f| f(id, message.as_ptr(), message.len() as i32))
    }

    /// Runs a plugin command. True when a plugin handled it.
    pub fn player_command(&self, id: i32, command: &str) -> bool {
        leaf::gate(self.table.up_player_command)
            .is_some_and(|f| f(id, command.as_ptr(), command.len() as i32) == 1)
    }

    /// Plugin command labels and aliases a player may see.
    pub fn commands(&self, id: i32) -> Option<Vec<String>> {
        let f = leaf::gate(self.table.up_commands)?;
        buffered(|out, cap| f(id, out, cap)).map(lines)
    }

    /// Completions for the last argument of a command line without the slash.
    pub fn tab_complete(&self, id: i32, line: &str) -> Option<Vec<String>> {
        let f = leaf::gate(self.table.up_tab_complete)?;
        buffered(|out, cap| f(id, line.as_ptr(), line.len() as i32, out, cap)).map(lines)
    }

    /// Runs a console line in Java. True when Java handled or cancelled it.
    pub fn console_command(&self, line: &str) -> bool {
        leaf::gate(self.table.up_console_command)
            .is_some_and(|f| f(line.as_ptr(), line.len() as i32) == 1)
    }

    /// Fires the async pre login event off the Server thread. Returns the kick reason as JSON.
    pub fn pre_login(&self, uuid: [i64; 2], name: &str, address: &[u8]) -> Option<String> {
        let f = leaf::gate(self.table.up_player_pre_login)?;
        verdict(|out, cap| {
            f(
                uuid.as_ptr(),
                name.as_ptr(),
                name.len() as i32,
                address.as_ptr(),
                address.len() as i32,
                out,
                cap,
            )
        })
    }

    /// Fires the login event before the player spawns. Returns the kick reason when denied.
    pub fn login(&self, id: i32) -> Option<String> {
        let f = leaf::gate(self.table.up_player_login)?;
        verdict(|out, cap| f(id, out, cap))
    }

    /// Routes an incoming custom payload through the plugin messenger.
    pub fn plugin_message(&self, id: i32, channel: &str, data: &[u8]) {
        if let Some(f) = leaf::gate(self.table.up_plugin_message) {
            f(
                id,
                channel.as_ptr(),
                channel.len() as i32,
                data.as_ptr(),
                data.len() as i32,
            );
        }
    }

    /// True when some plugin listens to a game event, by its flag index from the events module.
    pub fn listening(&self, id: u16) -> bool {
        self.flags[id as usize].load(Ordering::Relaxed) & HAS_ANY != 0
    }

    /// The flag byte of a game event, bit 4 when a listener may change the result.
    pub fn flags(&self, id: u16) -> u8 {
        self.flags[id as usize].load(Ordering::Relaxed)
    }

    /// Fires a game event kind with its payload. Returns result bytes, None if Java cannot answer.
    pub fn event(&self, id: u16, payload: &[u8]) -> Option<Vec<u8>> {
        let f = leaf::gate(self.table.up_event)?;
        buffered(|out, cap| {
            f(
                i32::from(id),
                payload.as_ptr(),
                payload.len() as i32,
                out,
                cap,
            )
        })
    }

    /// Disables plugins.
    pub fn shutdown(&self) {
        if let Some(f) = leaf::gate(self.table.up_shutdown) {
            f();
        }
    }

    /// Empty upcall used to measure call overhead.
    pub fn bench_upcall(&self) {
        if let Some(f) = leaf::gate(self.table.up_noop) {
            f();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffered_retries_with_the_full_length() {
        let text = "x".repeat(FIRST_CAP + 10);
        let mut calls = 0;
        let out = buffered(|out, cap| {
            calls += 1;
            downcalls::fill(out, cap, text.as_bytes())
        });
        assert_eq!(out.map(|b| b.len()), Some(FIRST_CAP + 10));
        assert_eq!(calls, 2);
        assert_eq!(buffered(|_, _| -1), None);
    }

    #[test]
    fn a_long_host_answer_runs_its_call_once() {
        let mut runs = 0;
        let mut ask = |input: &[u8], buf: &mut [u8]| {
            downcalls::call_once(7, 0, input, buf.as_mut_ptr(), buf.len() as i32, || {
                runs += 1;
                Ok(vec![runs; 10])
            })
        };
        let (mut small, mut whole) = ([0u8; 4], [0u8; 10]);
        assert_eq!(ask(b"a", &mut small), 10);
        assert_eq!(ask(b"a", &mut whole), 10);
        assert_eq!(whole, [1; 10], "the retry reads the first answer");
        assert_eq!(ask(b"a", &mut whole), 10);
        assert_eq!(whole, [2; 10], "a new call runs again");
        assert_eq!(ask(b"a", &mut small), 10);
        assert_eq!(ask(b"b", &mut whole), 10);
        assert_eq!(whole, [4; 10], "another input never gets the kept answer");
    }

    #[test]
    fn verdict_reads_the_reason() {
        let reason = b"{\"text\":\"no\"}";
        let got = verdict(|out, cap| downcalls::fill(out, cap, reason) + 1);
        assert_eq!(got.as_deref(), Some("{\"text\":\"no\"}"));
        assert_eq!(verdict(|_, _| 0), None);
    }
}
