// Frames of hooked connections between Rust and the Java channel pipelines.

use crate::Bridge;
use std::sync::OnceLock;

/// Receives what leaves a Java pipeline. Returns 0, or minus one for an unknown connection.
pub type ChannelSink = fn(u64, i32, i64, &[u8]) -> i32;

static SINK: OnceLock<ChannelSink> = OnceLock::new();

/// Sets where Java pipeline output goes. Only the first call counts.
pub fn set_channel_sink(sink: ChannelSink) {
    let _ = SINK.set(sink);
}

pub(crate) extern "C" fn channel_emit(
    id: i64,
    kind: i32,
    value: i64,
    data: *const u8,
    len: i32,
) -> i32 {
    let data = if data.is_null() || len <= 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(data, len as usize) }
    };
    SINK.get()
        .map_or(-1, |sink| sink(id as u64, kind, value, data))
}

impl Bridge {
    /// Offers a new connection to plugin channel listeners. True when a verdict follows.
    pub fn channel_open(&self, id: u64, remote: &[u8], local: &[u8]) -> bool {
        crate::leaf::gate(self.table.up_channel_open).is_some_and(|f| {
            f(
                id as i64,
                remote.as_ptr(),
                remote.len() as i32,
                local.as_ptr(),
                local.len() as i32,
            ) == 1
        })
    }

    /// Queues packed frames of a hooked connection, direction 0 from and 1 for the client.
    pub fn channel_frames(&self, id: u64, direction: i32, batch: &[u8]) {
        if let Some(f) = crate::leaf::gate(self.table.up_channel_frames) {
            f(id as i64, direction, batch.as_ptr(), batch.len() as i32);
        }
    }

    /// Queues a close, compression or encryption event of a hooked connection. Any thread.
    pub fn channel_event(&self, id: u64, kind: i32, value: i64) {
        if let Some(f) = crate::leaf::gate(self.table.up_channel_event) {
            f(id as i64, kind, value);
        }
    }
}
