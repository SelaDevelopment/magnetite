// Checks that the trees the first flush skips would show nothing.

use super::*;

#[test]
fn skipped_trees_show_nothing() {
    let reg = adv::registry();
    // Recipe unlocks have no display, so they would only thin out the sample as recipes grow.
    let mut ids: Vec<&String> = reg
        .map
        .keys()
        .filter(|k| !k.starts_with("minecraft:recipes/"))
        .collect();
    ids.sort();
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let (mut skipped, mut kept) = (0, 0);
    for round in 0..400 {
        let mut p = Progress::default();
        for _ in 0..round % 10 {
            let a = &reg.map[ids[next(ids.len())]];
            if a.criteria.is_empty() || next(2) == 0 {
                for c in &a.criteria {
                    p.grant(a, &c.name, 1);
                }
                if a.criteria.is_empty() {
                    p.grant(a, "", 1);
                }
            } else {
                p.grant(a, &a.criteria[next(a.criteria.len())].name, 1);
            }
        }
        let lively = lively_roots(&p, &reg).expect("small progress");
        for root in &reg.roots {
            if reg.map[root].display.is_none() {
                continue;
            }
            let shown = reg.visible(root, &|i| reg.map.get(i).is_some_and(|a| p.is_done(a)));
            if lively.contains(root) {
                kept += 1;
            } else {
                skipped += 1;
                assert!(shown.is_empty(), "{root} shows {shown:?}");
            }
        }
    }
    assert!(skipped > 100 && kept > 100, "skipped {skipped} kept {kept}");
}
