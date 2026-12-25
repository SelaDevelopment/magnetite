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
    assert!(store.missing.contains_key(&5));
    assert!(store.get(5).is_none());
    assert!(store.put(5, fresh()));
    assert!(store.get(5).is_some(), "a new map takes the id");
    for id in 10..20 + MOST_MISSING as i32 {
        assert!(store.get(id).is_none());
    }
    assert!(store.missing.len() <= MOST_MISSING);
    // A file that does not open is tried again later.
    let path = store.path(6);
    std::fs::create_dir_all(&path).expect("a folder in its place");
    assert!(store.get(6).is_none());
    std::fs::remove_dir(&path).expect("no folder");
    let tag = magnetite_nbt::compound! { "data" => fresh().to_nbt() };
    let mut raw = Vec::new();
    magnetite_nbt::write_named(&mut raw, "", &tag);
    std::fs::write(&path, raw).expect("a file");
    assert!(store.get(6).is_none());
    store.time += RETRY_AFTER;
    assert!(store.get(6).is_some());
    assert!(!store.missing.contains_key(&6));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn maps_nobody_looks_at_leave_the_memory_and_come_back() {
    let name = format!("magnetite-test-resting-maps-{}", std::process::id());
    let root = std::env::temp_dir().join(name);
    let mut store = MapStore::new(root.clone());
    let count = MOST_RESTING as i32 + 40;
    for id in 0..count {
        let mut m = MapData::fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        m.colors[7] = (id % 100) as u8;
        assert_eq!(store.add(m), id);
    }
    store.unseen.clear();
    // The first save reaches the disk for all but one map.
    let late = store.path(3);
    for (path, tag) in store.take_saves() {
        if path != late {
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
            let mut raw = Vec::new();
            magnetite_nbt::write_named(&mut raw, "", &tag);
            std::fs::write(path, raw).expect("a file");
        }
    }
    let saved = |p: &Path| p.exists();
    store.rest(saved);
    assert_eq!(store.maps.len(), count as usize, "all are in use");
    store.time = RESTS_AFTER;
    // A look, a change and pixels no file has keep a map.
    store.get(0);
    store.maps.get_mut(&1).expect("a map").dirty = true;
    let pixels = Drawn {
        x: 0,
        y: 0,
        width: 1,
        colors: &[9],
        unsent: false,
    };
    assert!(store.maps.get_mut(&2).expect("a map").take_drawn(&pixels));
    store.rest(saved);
    assert!((0..4).all(|id| store.maps.contains_key(&id)));
    assert!(store.maps.len() <= MOST_RESTING + 1);
    for id in 0..count {
        let m = store.get(id).expect("the map comes back");
        assert_eq!(i32::from(m.colors[7]), id % 100);
    }
    assert!(store.unseen.is_empty(), "plugins know them already");
    let _ = std::fs::remove_dir_all(root);
}
