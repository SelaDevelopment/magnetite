// Tests of the maps a world keeps.

use super::*;

#[test]
fn a_map_without_a_file_is_looked_up_once() {
    let name = format!("magnetite-test-maps-{}", std::process::id());
    let root = std::env::temp_dir().join(name);
    let mut store = MapStore::new(root.clone());
    let fresh = || MapData::fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
    assert!(store.get(5).is_none());
    // A file that comes later is not read any more.
    let path = store.path(5);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    std::fs::write(&path, b"no map").expect("a file");
    assert!(store.missing.contains(&5));
    assert!(store.get(5).is_none());
    assert!(store.put(5, fresh()));
    assert!(store.get(5).is_some(), "a new map takes the id");
    for id in 10..20 + MOST_MISSING as i32 {
        assert!(store.get(id).is_none());
    }
    assert!(store.missing.len() <= MOST_MISSING);
    let _ = std::fs::remove_dir_all(root);
}
