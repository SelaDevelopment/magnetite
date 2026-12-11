// Template files in the vanilla format, names and the shared cache.

use super::*;

fn st(name: &str, props: &[(&str, &str)]) -> u32 {
    states::state_with(name, props)
}

fn sample() -> Template {
    let mut chest = Compound::new();
    chest.insert("id".into(), Tag::String("minecraft:chest".into()));
    chest.insert(
        "LootTable".into(),
        Tag::String("minecraft:chests/igloo".into()),
    );
    let blocks = vec![
        BlockInfo {
            pos: (1, 1, 0),
            state: st("minecraft:chest", &[("facing", "east")]),
            nbt: Some(Arc::new(chest)),
        },
        BlockInfo {
            pos: (0, 1, 0),
            state: st("minecraft:oak_stairs", &[("facing", "west")]),
            nbt: None,
        },
        BlockInfo {
            pos: (1, 0, 0),
            state: st("minecraft:stone", &[]),
            nbt: None,
        },
        BlockInfo {
            pos: (0, 0, 0),
            state: st("minecraft:stone", &[]),
            nbt: None,
        },
    ];
    let mut cow = Compound::new();
    cow.insert("id".into(), Tag::String("minecraft:cow".into()));
    let entities = vec![TemplateEntity {
        pos: (0.5, 1.0, 0.5),
        block_pos: (0, 1, 0),
        nbt: cow,
    }];
    Template::from_blocks((2, 2, 1), blocks, entities, "Steve".into())
}

#[test]
fn blocks_sort_like_vanilla() {
    let t = sample();
    let order: Vec<Pos> = t.palettes[0].iter().map(|b| b.pos).collect();
    // Full blocks by y then x then z, then other blocks, then block entities.
    assert_eq!(order, vec![(0, 0, 0), (1, 0, 0), (0, 1, 0), (1, 1, 0)]);
    assert_eq!(t.author, "Steve");
}

#[test]
fn saved_form_matches_the_vanilla_layout() {
    let root = sample().to_nbt();
    assert_eq!(
        root.get("DataVersion"),
        Some(&Tag::Int(magnetite_data::version::DATA_VERSION))
    );
    assert_eq!(
        root.get("size"),
        Some(&Tag::List(vec![Tag::Int(2), Tag::Int(2), Tag::Int(1)]))
    );
    let Some(Tag::List(palette)) = root.get("palette") else {
        panic!("palette list");
    };
    assert_eq!(palette.len(), 3, "stone appears once");
    let first = palette[0].as_compound().expect("state");
    assert_eq!(
        first.get("id").and_then(Tag::as_str),
        Some("minecraft:stone")
    );
    assert!(first.get("properties").is_none(), "stone has no properties");
    let stairs = palette[1].as_compound().expect("state");
    let props = stairs
        .get("properties")
        .and_then(Tag::as_compound)
        .expect("props");
    assert_eq!(props.get("facing").and_then(Tag::as_str), Some("west"));
    let Some(Tag::List(blocks)) = root.get("blocks") else {
        panic!("blocks list");
    };
    let states: Vec<i64> = blocks
        .iter()
        .map(|b| {
            b.as_compound()
                .and_then(|c| c.get("state"))
                .and_then(Tag::as_i64)
                .unwrap()
        })
        .collect();
    assert_eq!(states, vec![0, 0, 1, 2]);
    let chest = blocks[3].as_compound().expect("chest");
    assert!(chest.get("nbt").is_some());
    let Some(Tag::List(entities)) = root.get("entities") else {
        panic!("entities list");
    };
    let e = entities[0].as_compound().expect("entity");
    assert_eq!(
        e.get("pos"),
        Some(&Tag::List(vec![
            Tag::Double(0.5),
            Tag::Double(1.0),
            Tag::Double(0.5)
        ]))
    );
    assert_eq!(
        e.get("blockPos"),
        Some(&Tag::List(vec![Tag::Int(0), Tag::Int(1), Tag::Int(0)]))
    );
    // Reading the saved form gives the same blocks back, the author stays in memory only.
    let back = Template::from_nbt(&root);
    assert_eq!(back.size, (2, 2, 1));
    assert_eq!(back.author, "?");
    let a: Vec<(Pos, u32)> = sample().palettes[0]
        .iter()
        .map(|b| (b.pos, b.state))
        .collect();
    let b: Vec<(Pos, u32)> = back.palettes[0].iter().map(|b| (b.pos, b.state)).collect();
    assert_eq!(a, b);
    assert_eq!(back.entities.len(), 1);
}

#[test]
fn file_names_follow_vanilla_rules() {
    let dir = Path::new("gen");
    let path = |n: &str| Template::file_path(dir, n);
    assert_eq!(
        path("house"),
        Some(dir.join("minecraft").join("structure").join("house.nbt"))
    );
    assert_eq!(
        path("ns:a/b"),
        Some(dir.join("ns").join("structure").join("a").join("b.nbt"))
    );
    for bad in [
        "a//b", "../x", "a/./b", "con", "aux/x", "Upper", "..:x", "a b", "x/lpt3",
    ] {
        assert_eq!(path(bad), None, "{bad} is refused");
    }
    assert_eq!(parse_id("x:y/z"), Some(("x", "y/z")));
    assert_eq!(parse_id(":y"), Some(("minecraft", "y")));
    assert_eq!(parse_id("A:b"), None);
}

#[test]
fn files_and_the_cache_round_trip() {
    let dir = std::env::temp_dir().join(format!("magnetite-template-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = Template::file_path(&dir, "magnetite_test:unit/house").expect("path");
    sample().write_file(&path).expect("write");
    let bytes = std::fs::read(&path).expect("read");
    assert_eq!(
        &bytes[..2],
        &[0x1f, 0x8b],
        "gzip like NbtIo writeCompressed"
    );
    let back = Template::read_file(&path).expect("template");
    assert_eq!(back.palettes[0].len(), 4);
    let _ = std::fs::remove_dir_all(&dir);
    // A stored template wins over the sources until it is forgotten.
    let name = "magnetite_test:unit/cached";
    assert!(Template::load(name).is_none());
    Template::store(name, Arc::new(sample()));
    assert_eq!(Template::load(name).expect("cached").author, "Steve");
    Template::forget(name);
    assert!(Template::load(name).is_none());
}

#[test]
fn plugin_values_ride_along_like_paper() {
    let mut t = sample();
    assert!(!t.to_nbt().contains_key("BukkitValues"));
    let mut values = Compound::new();
    values.insert("plugin:mark".into(), Tag::String("hello".into()));
    t.values = Some(values.clone());
    let back = Template::from_nbt(&t.to_nbt());
    assert_eq!(back.values, Some(values));
    t.values = Some(Compound::new());
    assert!(!t.to_nbt().contains_key("BukkitValues"));
}
