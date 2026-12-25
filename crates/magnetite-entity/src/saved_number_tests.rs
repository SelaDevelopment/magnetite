use super::*;
use crate::math::Aabb;
use crate::physics::tests::TestWorld;

const EXTREMES: [Tag; 9] = [
    Tag::Double(f64::NAN),
    Tag::Float(f32::INFINITY),
    Tag::Double(f64::NEG_INFINITY),
    Tag::Double(1.0e300),
    Tag::Float(-1.0e30),
    Tag::Int(i32::MAX),
    Tag::Int(i32::MIN),
    Tag::Int(1_000_000),
    Tag::Int(-1),
];

// Every place of a number inside some data.
fn places(tag: &Tag, path: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    match tag {
        Tag::Compound(c) => {
            for (k, v) in c {
                path.push(k.clone());
                places(v, path, out);
                path.pop();
            }
        }
        Tag::List(l) => {
            for (i, v) in l.iter().enumerate() {
                path.push(i.to_string());
                places(v, path, out);
                path.pop();
            }
        }
        Tag::String(_) => {}
        _ => out.push(path.clone()),
    }
}

fn put(tag: &mut Tag, path: &[String], new: &Tag) {
    let Some((first, rest)) = path.split_first() else {
        *tag = new.clone();
        return;
    };
    match tag {
        Tag::Compound(c) => put(c.get_mut(first).expect("a key"), rest, new),
        Tag::List(l) => put(&mut l[first.parse::<usize>().expect("an index")], rest, new),
        _ => {}
    }
}

fn live(e: &mut Entity<()>, world: &TestWorld) {
    let mut fx = Vec::new();
    for _ in 0..3 {
        match &e.body {
            Body::Mob(_) => {
                e.tick_mob(world, &mut fx);
                e.tick_mob_effects(0, &mut fx);
            }
            Body::Falling(_) => {
                e.tick_falling(world, &mut fx);
            }
            Body::Item(_) => {
                e.tick_item(world, &mut fx);
            }
            Body::Thing(_) => e.tick_thing(world, &mut fx),
            _ => {}
        }
    }
}

fn reach(b: &Aabb) -> f64 {
    let size = b.max - b.min;
    size.x.max(size.y)
}

fn fields(kind: &str) -> Compound {
    let at = Vec3::new(0.5, 70.0, 0.5);
    let plain = entity_from_nbt(kind, at, &Compound::new(), 1);
    let saved = plain.and_then(|e| entity_to_nbt(&crate::entity::spawned::<()>(e)));
    let mut tag = saved.unwrap_or_default();
    let more = [
        ("Fuse", Tag::Short(30)),
        ("ExplosionPower", Tag::Byte(1)),
        ("explosion_power", Tag::Float(4.0)),
        ("acceleration_power", Tag::Double(0.1)),
        ("Radius", Tag::Float(3.0)),
        ("RadiusPerTick", Tag::Float(0.0)),
        ("size", Tag::Int(0)),
        ("fuse", Tag::Int(80)),
    ];
    for (k, v) in more {
        tag.entry(k.into()).or_insert(v);
    }
    tag
}

#[test]
fn any_saved_number_makes_an_entity_that_can_live() {
    let world = TestWorld {
        floor: 70,
        ..Default::default()
    };
    let at = Vec3::new(0.5, 70.0, 0.5);
    let kinds = (0..).map_while(magnetite_data::entities::by_id);
    let mut tried = 0;
    for kind in kinds.map(|k| k.name) {
        let tag = Tag::Compound(fields(kind));
        let mut all = Vec::new();
        places(&tag, &mut Vec::new(), &mut all);
        for path in &all {
            for new in &EXTREMES {
                let mut wild = tag.clone();
                put(&mut wild, path, new);
                let Tag::Compound(wild) = wild else {
                    unreachable!()
                };
                let what = format!("{kind} {path:?} {new:?}");
                let done = std::panic::catch_unwind(|| {
                    let e = entity_from_nbt(kind, at, &wild, 1)?;
                    let mut e = crate::entity::spawned::<()>(e);
                    live(&mut e, &world);
                    Some(reach(&e.bbox()))
                });
                let wide = done.unwrap_or_else(|_| panic!("{what}"));
                let free = kind == "minecraft:interaction";
                assert!(free || wide.is_none_or(|w| w <= 256.0), "{what} {wide:?}");
                tried += 1;
            }
        }
    }
    assert!(tried > 10_000);
}

#[test]
fn saved_blasts_and_clouds_keep_their_limits() {
    let load = |kind: &str, key: &str, value: Tag| {
        let tag: Compound = [(key.to_owned(), value)].into_iter().collect();
        entity_from_nbt(kind, Vec3::new(0.5, 70.0, 0.5), &tag, 1).expect(kind)
    };
    let tnt = |p: f32| match load("minecraft:tnt", "explosion_power", Tag::Float(p)).thing() {
        Some(t) => match t.kind {
            ThingKind::Tnt { power, .. } => power,
            _ => panic!("no tnt"),
        },
        None => panic!("no thing"),
    };
    assert_eq!([tnt(6.0), tnt(1.0e9), tnt(-3.0)], [6.0, 128.0, 0.0]);
    let creeper = |r: i32| {
        let e = load("minecraft:creeper", "ExplosionRadius", Tag::Int(r));
        e.mob().expect("a mob").x.blast_radius
    };
    assert_eq!(creeper(5), 5);
    assert!((-128..=127).contains(&creeper(1_000_000)));
    let cloud = |r: f32| {
        let e = load("minecraft:area_effect_cloud", "Radius", Tag::Float(r));
        match e.ext() {
            Some(crate::Ext::Cloud(c)) => c.radius,
            _ => panic!("no cloud"),
        }
    };
    assert_eq!([cloud(4.0), cloud(1.0e9), cloud(-1.0)], [4.0, 32.0, 0.0]);
    let phantom = |s: i32| load("minecraft:phantom", "size", Tag::Int(s)).size().width;
    assert_eq!(phantom(1_000_000), phantom(64));
    assert_eq!(phantom(-7), phantom(0));
}
