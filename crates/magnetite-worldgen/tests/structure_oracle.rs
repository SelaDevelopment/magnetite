mod common;
use common::*;
use magnetite_world::ChunkPos;
use magnetite_worldgen::structure::{Direction, StructureGenerator, StructureStart};
use magnetite_worldgen::{Dimension, WorldGenerator};
use std::collections::BTreeMap;
use std::time::Instant;

fn dim_name(d: Dimension) -> &'static str {
    match d {
        Dimension::Overworld => "overworld",
        Dimension::Nether => "nether",
        Dimension::End => "end",
    }
}

fn dir_name(d: Option<Direction>) -> &'static str {
    d.map_or("-", Direction::name)
}

// Renders a start in the oracle format.
fn render(s: &StructureStart) -> Vec<String> {
    let b = &s.bbox;
    let mut out = vec![format!(
        "start {} {} {} {} {} {} {} {} {} {}",
        s.structure,
        s.chunk.x,
        s.chunk.z,
        s.pieces.len(),
        b.min_x,
        b.min_y,
        b.min_z,
        b.max_x,
        b.max_y,
        b.max_z
    )];
    for p in &s.pieces {
        let b = &p.bbox;
        out.push(format!(
            "piece {} {} {} {} {} {} {} {} {}",
            p.kind,
            b.min_x,
            b.min_y,
            b.min_z,
            b.max_x,
            b.max_y,
            b.max_z,
            dir_name(p.orientation),
            p.gen_depth
        ));
    }
    out
}

type Starts = BTreeMap<(String, i32, i32), Vec<String>>;

fn parse(text: &str) -> (Starts, Vec<(i32, i32)>) {
    let mut starts = Starts::new();
    let mut rings = Vec::new();
    let mut cur: Option<(String, i32, i32)> = None;
    for line in text.lines() {
        let t: Vec<&str> = line.split(' ').collect();
        match t[0] {
            "start" => {
                let key = (
                    t[1].to_owned(),
                    t[2].parse().unwrap(),
                    t[3].parse().unwrap(),
                );
                starts.insert(key.clone(), vec![line.to_owned()]);
                cur = Some(key);
            }
            "piece" => {
                if let Some(k) = &cur {
                    starts.get_mut(k).unwrap().push(line.to_owned());
                }
            }
            "ring" => rings.push((t[1].parse().unwrap(), t[2].parse().unwrap())),
            _ => {}
        }
    }
    (starts, rings)
}

struct Report {
    expected: usize,
    mismatches: usize,
    counts: BTreeMap<String, usize>,
    millis: u128,
}

fn check(dim: Dimension, seed: i64, radius: i32) -> Option<Report> {
    let name = dim_name(dim);
    let text = read_oracle(&format!("structures_{name}_{seed}_{radius}.txt"))?;
    let (expected, exp_rings) = parse(&text);
    let g = WorldGenerator::new(dim, seed).unwrap();
    let sg = StructureGenerator::new(&g);
    let t0 = Instant::now();
    let mut got = Starts::new();
    for cx in -radius..radius {
        for cz in -radius..radius {
            for s in sg.starts_in_chunk(ChunkPos::new(cx, cz)) {
                got.insert((s.structure.clone(), cx, cz), render(&s));
            }
        }
    }
    let millis = t0.elapsed().as_millis();
    let mut mismatches = 0;
    let mut bad_by: BTreeMap<String, usize> = BTreeMap::new();
    let mut shown: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut counts = BTreeMap::new();
    for (k, v) in &expected {
        *counts.entry(k.0.clone()).or_insert(0) += 1;
        if got.get(k) != Some(v) {
            *bad_by.entry(k.0.clone()).or_insert(0usize) += 1;
            if !shown.contains(&k.0) && std::env::var("STRUCT_VERBOSE").is_ok() {
                shown.insert(k.0.clone());
                let cut = |l: Option<&Vec<String>>| -> String {
                    l.map_or("none".into(), |l| {
                        l.iter().take(4).cloned().collect::<Vec<_>>().join(" | ")
                    })
                };
                eprintln!(
                    "MISMATCH {name} {seed} {k:?}\n  want {}\n  got  {}",
                    cut(Some(v)),
                    cut(got.get(k))
                );
            }
            mismatches += 1;
        }
    }
    for k in got.keys() {
        if !expected.contains_key(k) {
            *bad_by.entry(format!("extra {}", k.0)).or_insert(0usize) += 1;
            mismatches += 1;
        }
    }
    let rings: Vec<(i32, i32)> = sg.ring_positions().iter().map(|p| (p.x, p.z)).collect();
    if rings != exp_rings {
        eprintln!(
            "ring mismatch {name} {seed}: {} vs {}",
            rings.len(),
            exp_rings.len()
        );
        mismatches += 1;
    }
    if !bad_by.is_empty() {
        eprintln!("bad {name} {seed}: {bad_by:?}");
    }
    Some(Report {
        expected: expected.len(),
        mismatches,
        counts,
        millis,
    })
}

fn run(dim: Dimension, radius: i32) {
    let mut total = 0;
    let mut bad = 0;
    for seed in SEEDS {
        let Some(r) = check(dim, seed, radius) else {
            continue;
        };
        eprintln!(
            "{} seed {seed} r{radius}: {} starts, {} mismatches, {} ms, {:?}",
            dim_name(dim),
            r.expected,
            r.mismatches,
            r.millis,
            r.counts
        );
        total += r.expected;
        bad += r.mismatches;
    }
    eprintln!(
        "{} r{radius} total starts {total} mismatches {bad}",
        dim_name(dim)
    );
    assert_eq!(bad, 0);
}

#[test]
fn overworld_small() {
    run(Dimension::Overworld, 32);
}

#[test]
fn overworld_wide() {
    run(Dimension::Overworld, 128);
}

#[test]
fn nether_small() {
    run(Dimension::Nether, 32);
}

#[test]
fn nether_wide() {
    run(Dimension::Nether, 128);
}

#[test]
fn end_small() {
    run(Dimension::End, 32);
}

#[test]
fn end_wide() {
    run(Dimension::End, 128);
}

// Locate must agree with a spiral search over the oracle starts.
#[test]
fn locate_matches_dump() {
    use magnetite_worldgen::structure::defs::{Defs, Placement};
    use magnetite_worldgen::structure::placement::potential_chunk;
    let seed = 12345;
    let Some(text) = read_oracle(&format!("structures_overworld_{seed}_128.txt")) else {
        return;
    };
    let (starts, _) = parse(&text);
    let g = WorldGenerator::new(Dimension::Overworld, seed).unwrap();
    let sg = StructureGenerator::new(&g);
    let find = |id: &str, radius| {
        let found = sg.locate(&[id.to_owned()], [0; 3], radius, |_, _, _| true);
        found.map(|(p, _)| (p[0], p[2]))
    };
    let defs = Defs::get();
    let mut checked = 0;
    for id in [
        "minecraft:village_plains",
        "minecraft:village_desert",
        "minecraft:desert_pyramid",
        "minecraft:igloo",
        "minecraft:ocean_ruin_cold",
        "minecraft:shipwreck",
        "minecraft:trial_chambers",
        "minecraft:ancient_city",
    ] {
        let si = defs.structure_index(id).unwrap();
        let set = defs
            .sets
            .iter()
            .find(|s| s.structures.iter().any(|(i, _)| *i == si))
            .unwrap();
        let Placement::RandomSpread {
            spacing,
            separation,
            spread,
            salt,
            ..
        } = &set.placement
        else {
            continue;
        };
        // vanilla scans rings of grid cells and returns the first start found
        let mut want = None;
        'outer: for r in 0..=3i32 {
            for x in -r..=r {
                for z in -r..=r {
                    if x.abs() != r && z.abs() != r {
                        continue;
                    }
                    let c = potential_chunk(
                        seed,
                        spacing * x,
                        spacing * z,
                        *spacing,
                        *separation,
                        *spread,
                        *salt,
                    );
                    if starts.contains_key(&(id.to_owned(), c.0, c.1)) {
                        want = Some((c.0 * 16, c.1 * 16));
                        break 'outer;
                    }
                }
            }
        }
        let got = find(id, 3);
        eprintln!("locate {id}: {got:?} want {want:?}");
        assert_eq!(got, want, "{id}");
        checked += 1;
    }
    assert!(checked > 0);
    // strongholds use the nearest ring position
    let near = sg.ring_positions().iter().min_by_key(|p| {
        let (dx, dz) = (p.x * 16 + 8, p.z * 16 + 8);
        i64::from(dx) * i64::from(dx) + 1024 + i64::from(dz) * i64::from(dz)
    });
    if let Some(p) = near
        && let Some(found) = find("minecraft:stronghold", 100)
    {
        eprintln!("locate stronghold {found:?} nearest ring {p:?}");
        assert_eq!(found, (p.x * 16, p.z * 16));
    }
}
