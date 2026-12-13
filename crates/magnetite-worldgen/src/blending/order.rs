// Visiting order of the long keyed open hash map vanilla keeps blending data in.

const LOAD: f64 = 0.75;
const DEFAULT_EXPECTED: usize = 16;

fn mix(k: i64) -> i64 {
    let h = k.wrapping_mul(-7_046_029_254_386_353_131);
    let h = h ^ ((h as u64) >> 32) as i64;
    h ^ ((h as u64) >> 16) as i64
}

fn array_size(expected: usize) -> usize {
    let s = (expected as f64 / LOAD).ceil() as u64;
    s.next_power_of_two().max(2) as usize
}

fn max_fill(n: usize) -> usize {
    ((n as f64 * LOAD).ceil() as usize).min(n - 1)
}

fn place(table: &mut [Option<usize>], key: i64, index: usize) {
    let mask = table.len() - 1;
    let mut pos = mix(key) as usize & mask;
    while table[pos].is_some() {
        pos = (pos + 1) & mask;
    }
    table[pos] = Some(index);
}

/// Indices of distinct keys in the order the map visits them after inserting them in slice order.
pub(crate) fn visit_order(keys: &[i64]) -> Vec<usize> {
    let mut table: Vec<Option<usize>> = vec![None; array_size(DEFAULT_EXPECTED)];
    let mut fill = max_fill(table.len());
    let mut zero = None;
    for (i, &k) in keys.iter().enumerate() {
        if k == 0 {
            zero = Some(i);
        } else {
            place(&mut table, k, i);
        }
        // The map grows after the insert that reaches its fill limit, reinserting from the top slot down.
        if i >= fill {
            let mut next = vec![None; array_size(i + 2)];
            for &j in table.iter().rev().flatten() {
                place(&mut next, keys[j], j);
            }
            table = next;
            fill = max_fill(table.len());
        }
    }
    zero.into_iter()
        .chain(table.iter().rev().flatten().copied())
        .collect()
}

/// The packed key of a chunk position like vanilla.
pub(crate) fn chunk_key(x: i32, z: i32) -> i64 {
    (x as u32 as u64 | (z as u32 as u64) << 32) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_maps_visit_from_the_top_slot() {
        let keys = [chunk_key(1, 0), chunk_key(0, 1), chunk_key(0, 0)];
        let order = visit_order(&keys);
        assert_eq!(order[0], 2, "the zero key comes first");
        assert_eq!(order.len(), 3);
    }

    #[test]
    fn every_key_is_visited_once_after_growing() {
        let keys: Vec<i64> = (-7..=7)
            .flat_map(|x| (-7..=7).map(move |z| chunk_key(x, z)))
            .collect();
        let mut order = visit_order(&keys);
        order.sort_unstable();
        assert_eq!(order, (0..keys.len()).collect::<Vec<_>>());
    }
}
