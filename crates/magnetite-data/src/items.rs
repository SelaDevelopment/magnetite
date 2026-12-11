include!(concat!(env!("OUT_DIR"), "/items.rs"));

/// Max stack size of an item by registry id, one for unknown ids.
pub fn max_stack_size(item: i32) -> i32 {
    usize::try_from(item)
        .ok()
        .and_then(|i| MAX_STACK_SIZE.get(i))
        .map_or(1, |&n| n as i32)
}
