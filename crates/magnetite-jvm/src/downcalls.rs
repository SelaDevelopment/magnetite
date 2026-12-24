// Rust functions behind the downcall slots. Each reads Java buffers and asks the host.

use crate::table::{PLAYER_STATE_LEN, WORLD_INFO_LEN, host};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::slice;

// Reads a UTF-8 slice passed by Java.
unsafe fn text<'a>(ptr: *const u8, len: i32) -> &'a str {
    std::str::from_utf8(unsafe { bytes(ptr, len) }).unwrap_or("")
}

// Reads a byte slice passed by Java.
unsafe fn bytes<'a>(ptr: *const u8, len: i32) -> &'a [u8] {
    if ptr.is_null() || len <= 0 {
        return &[];
    }
    unsafe { slice::from_raw_parts(ptr, len as usize) }
}

/// Copies at most cap bytes and returns the full length.
pub(crate) fn fill(out: *mut u8, cap: i32, data: &[u8]) -> i32 {
    let n = data.len().min(cap.max(0) as usize);
    if !out.is_null() && n > 0 {
        unsafe { slice::from_raw_parts_mut(out, n) }.copy_from_slice(&data[..n]);
    }
    data.len() as i32
}

/// Answers a call of Java. A panic ends here and gives the failed answer.
pub(crate) fn guarded<R>(failed: R, call: impl FnOnce() -> R) -> R {
    catch_unwind(AssertUnwindSafe(call)).unwrap_or(failed)
}

fn code(ok: bool) -> i32 {
    if ok { 0 } else { -1 }
}

pub(crate) extern "C" fn log(level: i32, msg: *const u8, len: i32) {
    guarded((), || {
        host().log(level, unsafe { text(msg, len) });
    })
}

pub(crate) extern "C" fn current_tick() -> i64 {
    guarded(0, || {
        let _leaf = crate::leaf::Leaf::enter();
        host().current_tick()
    })
}

pub(crate) extern "C" fn online_players(out: *mut i32, cap: i32) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        let ids = host().online_players();
        if !out.is_null() && cap > 0 {
            let n = ids.len().min(cap as usize);
            unsafe { slice::from_raw_parts_mut(out, n) }.copy_from_slice(&ids[..n]);
        }
        ids.len() as i32
    })
}

pub(crate) extern "C" fn player_name(id: i32, out: *mut u8, cap: i32) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        match host().player_name(id) {
            Some(name) => fill(out, cap, name.as_bytes()),
            None => -1,
        }
    })
}

pub(crate) extern "C" fn player_uuid(id: i32, out: *mut i64) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        match host().player_uuid(id) {
            Some(u) if !out.is_null() => {
                unsafe { slice::from_raw_parts_mut(out, 2) }.copy_from_slice(&u);
                0
            }
            _ => -1,
        }
    })
}

pub(crate) extern "C" fn player_location(id: i32, out: *mut f64) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        match host().player_location(id) {
            Some(p) if !out.is_null() => {
                unsafe { slice::from_raw_parts_mut(out, 5) }.copy_from_slice(&p);
                0
            }
            _ => -1,
        }
    })
}

pub(crate) extern "C" fn player_send_message(id: i32, json: *const u8, len: i32) -> i32 {
    guarded(-1, || {
        code(host().send_message(id, unsafe { text(json, len) }))
    })
}

pub(crate) extern "C" fn player_kick(id: i32, json: *const u8, len: i32) -> i32 {
    guarded(-1, || code(host().kick(id, unsafe { text(json, len) })))
}

pub(crate) extern "C" fn player_teleport(id: i32, pos: *const f64) -> i32 {
    guarded(-1, || {
        if pos.is_null() {
            return -1;
        }
        let p = unsafe { slice::from_raw_parts(pos, 5) };
        if host().teleport(id, [p[0], p[1], p[2], p[3], p[4]]) {
            1
        } else {
            -1
        }
    })
}

pub(crate) extern "C" fn broadcast(json: *const u8, len: i32) {
    guarded((), || {
        host().broadcast(unsafe { text(json, len) });
    })
}

pub(crate) extern "C" fn player_op_level(id: i32) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        host().op_level(id).map_or(-1, i32::from)
    })
}

pub(crate) extern "C" fn player_set_op_level(id: i32, level: i32) -> i32 {
    guarded(-1, || {
        code(host().set_op_level(id, level.clamp(0, 4) as u8))
    })
}

pub(crate) extern "C" fn player_state(id: i32, out: *mut i64) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        match host().player_state(id) {
            Some(s) if !out.is_null() => {
                unsafe { slice::from_raw_parts_mut(out, PLAYER_STATE_LEN) }.copy_from_slice(&s);
                0
            }
            _ => -1,
        }
    })
}

pub(crate) extern "C" fn player_set_state(id: i32, field: i32, value: i64) -> i32 {
    guarded(-1, || host().set_player_state(id, field, value))
}

pub(crate) extern "C" fn player_address(id: i32, out: *mut u8, cap: i32) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        match host().player_address(id) {
            Some(a) => fill(out, cap, &a),
            None => -1,
        }
    })
}

pub(crate) extern "C" fn player_client_info(id: i32, kind: i32, out: *mut u8, cap: i32) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        match host().client_info(id, kind) {
            Some(s) => fill(out, cap, s.as_bytes()),
            None => -1,
        }
    })
}

pub(crate) extern "C" fn player_send_ui(id: i32, kind: i32, data: *const u8, len: i32) -> i32 {
    guarded(-1, || {
        code(host().send_ui(id, kind, unsafe { bytes(data, len) }))
    })
}

pub(crate) extern "C" fn player_plugin_message(
    id: i32,
    channel: *const u8,
    channel_len: i32,
    data: *const u8,
    len: i32,
) -> i32 {
    guarded(-1, || {
        let channel = unsafe { text(channel, channel_len) };
        code(host().plugin_message(id, channel, unsafe { bytes(data, len) }))
    })
}

pub(crate) extern "C" fn player_scoreboard_ops(id: i32, ops: *const u8, len: i32) -> i32 {
    guarded(-1, || {
        code(host().scoreboard_ops(id, unsafe { bytes(ops, len) }))
    })
}

pub(crate) extern "C" fn player_inventory_read(
    id: i32,
    container: i32,
    out: *mut u8,
    cap: i32,
) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        match host().inventory_read(id, container) {
            Some(b) => fill(out, cap, &b),
            None => -1,
        }
    })
}

pub(crate) extern "C" fn player_inventory_write(
    id: i32,
    container: i32,
    slot: i32,
    item: *const u8,
    len: i32,
) -> i32 {
    guarded(-1, || {
        host().inventory_write(id, container, slot, unsafe { bytes(item, len) })
    })
}

pub(crate) extern "C" fn world_block_states(
    world: i32,
    positions: *const i32,
    count: i32,
    out: *mut i32,
) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        if positions.is_null() || out.is_null() || count <= 0 {
            return 0;
        }
        let n = count as usize;
        let pos = unsafe { slice::from_raw_parts(positions, n * 3) };
        let out = unsafe { slice::from_raw_parts_mut(out, n) };
        host().block_states(world, pos, out)
    })
}

pub(crate) extern "C" fn world_set_blocks(
    world: i32,
    records: *const i32,
    count: i32,
    flags: i32,
) -> i32 {
    guarded(-1, || {
        if records.is_null() || count <= 0 {
            return 0;
        }
        let recs = unsafe { slice::from_raw_parts(records, count as usize * 4) };
        host().set_blocks(world, recs, flags)
    })
}

pub(crate) extern "C" fn world_info(world: i32, out: *mut i64) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        match host().world_info(world) {
            Some(w) if !out.is_null() => {
                unsafe { slice::from_raw_parts_mut(out, WORLD_INFO_LEN) }.copy_from_slice(&w);
                0
            }
            _ => -1,
        }
    })
}

pub(crate) extern "C" fn world_set_info(world: i32, field: i32, value: i64) -> i32 {
    guarded(-1, || host().set_world_info(world, field, value))
}

pub(crate) extern "C" fn world_loaded_chunks(world: i32, out: *mut i64, cap: i32) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        let Some(keys) = host().loaded_chunks(world) else {
            return -1;
        };
        if !out.is_null() && cap > 0 {
            let n = keys.len().min(cap as usize);
            unsafe { slice::from_raw_parts_mut(out, n) }.copy_from_slice(&keys[..n]);
        }
        keys.len() as i32
    })
}

pub(crate) extern "C" fn registry_snapshot(
    name: *const u8,
    len: i32,
    out: *mut u8,
    cap: i32,
) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        match host().registry_snapshot(unsafe { text(name, len) }) {
            Some(b) => fill(out, cap, &b),
            None => -1,
        }
    })
}

pub(crate) extern "C" fn tag_snapshot(name: *const u8, len: i32, out: *mut u8, cap: i32) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        match host().tag_snapshot(unsafe { text(name, len) }) {
            Some(b) => fill(out, cap, &b),
            None => -1,
        }
    })
}

pub(crate) extern "C" fn next_entity_id() -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        host().next_entity_id()
    })
}

pub(crate) extern "C" fn tick_times(out: *mut i64, cap: i32) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        let times = host().tick_times();
        if !out.is_null() && cap > 0 {
            let n = times.len().min(cap as usize);
            unsafe { slice::from_raw_parts_mut(out, n) }.copy_from_slice(&times[..n]);
        }
        times.len() as i32
    })
}

pub(crate) extern "C" fn request_shutdown(json: *const u8, len: i32) {
    guarded((), || {
        host().request_shutdown(unsafe { text(json, len) });
    })
}

pub(crate) extern "C" fn account_lists(list: i32, out: *mut u8, cap: i32) -> i32 {
    guarded(-1, || {
        let _leaf = crate::leaf::Leaf::enter();
        match host().account_list(list) {
            Some(b) => fill(out, cap, &b),
            None => -1,
        }
    })
}

pub(crate) extern "C" fn account_list_edit(list: i32, op: i32, record: *const u8, len: i32) -> i32 {
    guarded(-1, || {
        host().account_list_edit(list, op, unsafe { bytes(record, len) })
    })
}

pub(crate) extern "C" fn player_menu(id: i32, op: i32, data: *const u8, len: i32) -> i32 {
    guarded(-1, || {
        host().player_menu(id, op, unsafe { bytes(data, len) })
    })
}

pub(crate) extern "C" fn host_call(
    op: i32,
    world: i32,
    input: *const u8,
    len: i32,
    out: *mut u8,
    cap: i32,
) -> i32 {
    guarded(-1, || {
        let input = unsafe { bytes(input, len) };
        call_once(op, world, input, out, cap, || host().call(op, world, input))
    })
}

// Runs one host call.
pub(crate) fn call_once(
    op: i32,
    world: i32,
    input: &[u8],
    out: *mut u8,
    cap: i32,
    call: impl FnOnce() -> Result<Vec<u8>, i32>,
) -> i32 {
    let kept = KEPT.with(|k| k.borrow_mut().take());
    if let Some(k) = kept
        && k.op == op
        && k.world == world
        && k.input == input
    {
        return fill(out, cap, &k.answer);
    }
    match call() {
        Ok(answer) => {
            let length = fill(out, cap, &answer);
            if length > cap {
                let input = input.to_vec();
                KEPT.with(|k| {
                    *k.borrow_mut() = Some(Kept {
                        op,
                        world,
                        input,
                        answer,
                    });
                });
            }
            length
        }
        Err(code) => code.min(-1),
    }
}

// An answer longer than the buffer of its call.
struct Kept {
    op: i32,
    world: i32,
    input: Vec<u8>,
    answer: Vec<u8>,
}

thread_local! {
    static KEPT: std::cell::RefCell<Option<Kept>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::guarded;

    #[test]
    fn a_panic_becomes_the_failed_answer() {
        assert_eq!(guarded(-1, || 5), 5);
        assert_eq!(guarded(-1, || panic!("a panic of the test")), -1);
    }
}
