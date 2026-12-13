mod common;
use common::*;
use magnetite_world::{Chunk, ChunkPos};
use magnetite_worldgen::structure::level::{HeightProvider, Placed};
use magnetite_worldgen::structure::{StructureGenerator, states};
use magnetite_worldgen::{Dimension, WorldGenerator};
use std::collections::{BTreeMap, BTreeSet};

type Diff = BTreeMap<usize, u32>;

#[derive(Default)]
struct Record {
    kind: String,
    id: String,
    cx: i32,
    cz: i32,
    status: String,
    tsum: i32,
    ntsum: Vec<(i32, i32, i32)>,
    diff: Diff,
    nbrs: BTreeMap<(i32, i32), Diff>,
    bes: BTreeSet<String>,
    ents: BTreeSet<String>,
}

fn parse(text: &str) -> (Vec<(i32, i32, String)>, Vec<Record>) {
    let mut order = Vec::new();
    let mut recs: Vec<Record> = Vec::new();
    let mut lines = text.lines().peekable();
    let mut cur_nbr: Option<(i32, i32)> = None;
    while let Some(line) = lines.next() {
        let t: Vec<&str> = line.split(' ').collect();
        match t[0] {
            "tsum" => recs.last_mut().unwrap().tsum = t[1].parse().unwrap(),
            "ntsum" => recs.last_mut().unwrap().ntsum.push((
                t[1].parse().unwrap(),
                t[2].parse().unwrap(),
                t[3].parse().unwrap(),
            )),
            "nbr" => cur_nbr = Some((t[1].parse().unwrap(), t[2].parse().unwrap())),
            "order" => order.push((t[1].parse().unwrap(), t[2].parse().unwrap(), t[3].into())),
            "beard" => {
                cur_nbr = None;
                recs.push(Record {
                    kind: "beard".into(),
                    cx: t[1].parse().unwrap(),
                    cz: t[2].parse().unwrap(),
                    ..Record::default()
                });
            }
            "place" => {
                cur_nbr = None;
                recs.push(Record {
                    kind: "place".into(),
                    id: t[1].into(),
                    cx: t[2].parse().unwrap(),
                    cz: t[3].parse().unwrap(),
                    status: t[4..].join(" "),
                    ..Record::default()
                });
            }
            "diff" => {
                let body = lines.next().unwrap_or("");
                let r = recs.last_mut().unwrap();
                let target = match cur_nbr {
                    Some(k) => r.nbrs.entry(k).or_default(),
                    None => &mut r.diff,
                };
                for tok in body.split_whitespace() {
                    let (i, v) = tok.split_once(':').unwrap();
                    target.insert(i.parse().unwrap(), v.parse().unwrap());
                }
            }
            "be" => {
                let r = recs.last_mut().unwrap();
                let loot = t[5];
                let seed = if loot == "-" { "-" } else { t[6] };
                r.bes.insert(format!(
                    "{} {} {} {} {} {} {}",
                    t[1], t[2], t[3], t[4], loot, seed, t[7]
                ));
            }
            "ent" => {
                recs.last_mut().unwrap().ents.insert(t[1..].join(" "));
            }
            _ => {}
        }
    }
    (order, recs)
}

// Vanilla reads a section that only holds air kinds back as plain air, so the same is done here.
fn air_sections(c: &Chunk, min_y: i32, height: i32) -> Vec<bool> {
    (0..height / 16)
        .map(|s| {
            (0..16).all(|dy| {
                (0..16).all(|z| {
                    (0..16).all(|x| {
                        magnetite_data::blocks::is_air_state(c.block(x, min_y + s * 16 + dy, z))
                    })
                })
            })
        })
        .collect()
}

fn diff_of(a: &Chunk, b: &Chunk, min_y: i32, height: i32) -> Diff {
    let (aa, ab) = (
        air_sections(a, min_y, height),
        air_sections(b, min_y, height),
    );
    let mut d = Diff::new();
    for y in 0..height {
        for z in 0..16 {
            for x in 0..16 {
                let mut s0 = a.block(x, min_y + y, z);
                let mut s1 = b.block(x, min_y + y, z);
                if aa[(y / 16) as usize] {
                    s0 = 0;
                }
                if ab[(y / 16) as usize] {
                    s1 = 0;
                }
                if s0 != s1 {
                    d.insert(((y * 16 + z as i32) * 16 + x as i32) as usize, s1);
                }
            }
        }
    }
    d
}

fn name(s: u32) -> String {
    let p = states::props(s);
    let props = p
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("{}[{}]", states::block_name(s), props)
}

fn pos_of(i: usize, min_y: i32) -> (i32, i32, i32) {
    (
        (i % 16) as i32,
        min_y + (i / 256) as i32,
        ((i / 16) % 16) as i32,
    )
}

fn be_lines(placed: &Placed) -> BTreeSet<String> {
    placed
        .block_entities
        .iter()
        .map(|b| {
            let loot = b.loot_table().unwrap_or("-");
            let seed = if loot == "-" {
                "-".to_owned()
            } else {
                b.loot_seed().map_or("-".into(), |s| s.to_string())
            };
            format!(
                "{} {} {} {} {} {} {}",
                b.pos.0,
                b.pos.1,
                b.pos.2,
                b.id,
                loot,
                seed,
                b.spawner_entity().unwrap_or("-")
            )
        })
        .collect()
}

#[derive(Default)]
struct Stats {
    records: usize,
    bad: usize,
    blocks_bad: usize,
    be_bad: usize,
    ent_bad: usize,
    errors: usize,
}

// The oracle cannot build villagers, so they are left out of the entity comparison.
fn oracle_entity(line: &str) -> bool {
    !line.starts_with("minecraft:villager ")
}

fn run(dim: Dimension, dname: &str, seed: i64, file: &str) -> Vec<(String, usize)> {
    let Some(text) = read_oracle(file) else {
        return Vec::new();
    };
    eprintln!("file {file}");
    let (order, recs) = parse(&text);
    let g = WorldGenerator::new(dim, seed).unwrap();
    let sg = StructureGenerator::new(&g);
    let defs = sg.defs();
    // Registry order must match vanilla.
    for (step, idx, id) in &order {
        let i = defs
            .structure_index(id)
            .unwrap_or_else(|| panic!("structure {id} missing"));
        assert_eq!(defs.step_ordinal(&defs.structures[i].step), *step, "{id}");
        assert_eq!(defs.index_in_step(i), *idx, "{id} index");
    }
    let (min_y, height) = (dim.min_y(), dim.height());
    let verbose = std::env::var("PLACE_VERBOSE").is_ok();
    let lim: usize = std::env::var("PLACE_SAMPLES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8);
    let only = std::env::var("PLACE_ONLY").ok();
    let mut by: BTreeMap<String, Stats> = BTreeMap::new();
    let mut shown: BTreeSet<String> = BTreeSet::new();
    for r in &recs {
        let pos = ChunkPos::new(r.cx, r.cz);
        let key = if r.kind == "beard" {
            "beardifier".to_owned()
        } else {
            r.id.clone()
        };
        if let Some(o) = &only
            && !key.contains(o.as_str())
        {
            continue;
        }
        let st = by.entry(key.clone()).or_default();
        st.records += 1;
        if r.status.starts_with("error") {
            st.errors += 1;
            continue;
        }
        let mut got_nbrs: BTreeMap<(i32, i32), Diff> = BTreeMap::new();
        let (got, got_be, got_ent) = if r.kind == "beard" {
            let (plain, _) = sg.noise_chunk(pos, false);
            let (with, _) = sg.noise_chunk(pos, true);
            (
                diff_of(&plain, &with, min_y, height),
                BTreeSet::new(),
                BTreeSet::new(),
            )
        } else {
            let (mut chunk, _) = sg.noise_chunk(pos, true);
            let mut h: i32 = 1;
            for y in 0..height {
                for z in 0..16 {
                    for x in 0..16 {
                        h = h
                            .wrapping_mul(31)
                            .wrapping_add(i32::from(chunk.block(x, min_y + y, z) as u16 as i16));
                    }
                }
            }
            for (dx, dz, want) in &r.ntsum {
                let (n, _) = sg.noise_chunk(ChunkPos::new(r.cx + dx, r.cz + dz), true);
                let mut h: i32 = 1;
                for y in 0..height {
                    for z in 0..16 {
                        for x in 0..16 {
                            h = h
                                .wrapping_mul(31)
                                .wrapping_add(i32::from(n.block(x, min_y + y, z) as u16 as i16));
                        }
                    }
                }
                if h != *want {
                    eprintln!(
                        "NEIGHBOUR TERRAIN differs {} {} {} at {dx} {dz}",
                        r.id, r.cx, r.cz
                    );
                }
            }
            if h != r.tsum {
                eprintln!("TERRAIN differs {} {} {}", r.id, r.cx, r.cz);
            }
            let (base, _) = sg.noise_chunk(pos, true);
            let mut placed = Placed::default();
            let idx = defs.structure_index(&r.id).unwrap();
            sg.place_structure(idx, &mut chunk, &sg, &mut placed);
            let ents = placed
                .entities
                .iter()
                .map(|e| format!("{} {} {} {}", e.id, e.pos.0, e.pos.1, e.pos.2))
                .filter(|l: &String| oracle_entity(l))
                .collect();
            let mut last: BTreeMap<(i32, i32, i32), u32> = BTreeMap::new();
            for (p, st) in &placed.spill {
                last.insert(*p, *st);
            }
            for ((x, y, z), st) in last {
                if sg.block_at(x, y, z) != st {
                    let idx = (((y - min_y) * 16 + (z & 15)) * 16 + (x & 15)) as usize;
                    got_nbrs
                        .entry(((x >> 4) - r.cx, (z >> 4) - r.cz))
                        .or_default()
                        .insert(idx, st);
                }
            }
            (
                diff_of(&base, &chunk, min_y, height),
                be_lines(&placed),
                ents,
            )
        };
        let mut bad_blocks = 0;
        let mut sample = Vec::new();
        for i in r.diff.keys().chain(got.keys()).collect::<BTreeSet<_>>() {
            if r.diff.get(i) != got.get(i) {
                bad_blocks += 1;
                if sample.len() < lim {
                    let (x, y, z) = pos_of(*i, min_y);
                    sample.push(format!(
                        "  ({},{},{}) want {} got {}",
                        r.cx * 16 + x,
                        y,
                        r.cz * 16 + z,
                        r.diff.get(i).map_or("unchanged".into(), |s| name(*s)),
                        got.get(i).map_or("unchanged".into(), |s| name(*s)),
                    ));
                }
            }
        }
        let empty = Diff::new();
        for k in r
            .nbrs
            .keys()
            .chain(got_nbrs.keys())
            .collect::<BTreeSet<_>>()
        {
            let (a, b) = (
                r.nbrs.get(k).unwrap_or(&empty),
                got_nbrs.get(k).unwrap_or(&empty),
            );
            for i in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
                if a.get(i) != b.get(i) {
                    bad_blocks += 1;
                    if sample.len() < lim {
                        let (x, y, z) = pos_of(*i, min_y);
                        sample.push(format!(
                            "  neighbour {k:?} ({},{},{}) want {} got {}",
                            (r.cx + k.0) * 16 + x,
                            y,
                            (r.cz + k.1) * 16 + z,
                            a.get(i).map_or("unchanged".into(), |s| name(*s)),
                            b.get(i).map_or("unchanged".into(), |s| name(*s)),
                        ));
                    }
                }
            }
        }
        let be_bad = r.bes.symmetric_difference(&got_be).count();
        let ent_bad = r.ents.symmetric_difference(&got_ent).count();
        if bad_blocks > 0 || be_bad > 0 || ent_bad > 0 {
            st.bad += 1;
            st.blocks_bad += bad_blocks;
            st.be_bad += be_bad;
            st.ent_bad += ent_bad;
            if (verbose || shown.insert(key.clone())) && std::env::var("PLACE_QUIET").is_err() {
                eprintln!(
                    "{key} chunk {} {} blocks {bad_blocks}/{} be {be_bad} ent {ent_bad}",
                    r.cx,
                    r.cz,
                    r.diff.len()
                );
                for l in &sample {
                    eprintln!("{l}");
                }
                for l in r.bes.symmetric_difference(&got_be).take(12) {
                    if let Some(p) = l
                        .split(' ')
                        .take(3)
                        .map(|v| v.parse::<i32>().ok())
                        .collect::<Option<Vec<_>>>()
                        && let Some(b) = r.diff.get(
                            &((((p[1] - min_y) * 16 + (p[2] & 15)) * 16 + (p[0] & 15)) as usize),
                        )
                    {
                        eprintln!("  vanilla block there {}", name(*b));
                    }
                    eprintln!(
                        "  be {} {l}",
                        if r.bes.contains(l) { "want" } else { "got" }
                    );
                }
                for l in r.ents.symmetric_difference(&got_ent).take(4) {
                    eprintln!(
                        "  ent {} {l}",
                        if r.ents.contains(l) { "want" } else { "got" }
                    );
                }
                if std::env::var("PLACE_PIECES").is_ok()
                    && let Some(first) = r
                        .diff
                        .keys()
                        .chain(got.keys())
                        .find(|i| r.diff.get(*i) != got.get(*i))
                {
                    let (x, y, z) = pos_of(*first, min_y);
                    let _ = (x, z);
                    for s in sg.starts_reaching(pos) {
                        for p in &s.pieces {
                            let mut one = s.as_ref().clone();
                            one.pieces = vec![p.clone()];
                            let (mut c2, _) = sg.noise_chunk(pos, true);
                            let before = c2.block(x as usize, y, z as usize);
                            sg.place_in_chunk(&one, &mut c2);
                            if c2.block(x as usize, y, z as usize) != before {
                                eprintln!("  piece {} {:?} {:?}", p.kind, p.bbox, p.data);
                                if let magnetite_worldgen::structure::PieceData::Pool(pp) = &p.data
                                {
                                    eprintln!("    {:?} pos {:?}", pp.element, pp.position);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    eprintln!(
        "{dname} seed {seed} parity per structure (records, bad records, bad blocks, bad block entities, bad entities, java errors)"
    );
    let mut total_bad = 0;
    for (k, s) in &by {
        eprintln!(
            "  {k:44} {:3} {:3} {:6} {:4} {:4} {:3}",
            s.records, s.bad, s.blocks_bad, s.be_bad, s.ent_bad, s.errors
        );
        total_bad += s.bad;
    }
    eprintln!("{dname} seed {seed} total bad records {total_bad}");
    by.iter().map(|(k, s)| (k.clone(), s.bad)).collect()
}

fn files_for(dname: &str, seed: i64) -> Vec<String> {
    if let Ok(f) = std::env::var("PLACE_FILE") {
        return vec![f.replace("{seed}", &seed.to_string())];
    }
    let prefix = format!("structplace_{dname}_{seed}_");
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generated/oracle/worldgen");
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.starts_with(&prefix) && n.ends_with(".txt"))
                // Files of radius below 96 come from an older format.
                .filter(|n| {
                    n[prefix.len()..]
                        .split(['_', '.'])
                        .next()
                        .and_then(|r| r.parse::<i32>().ok())
                        .is_some_and(|r| r >= 96)
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

// Compares placed blocks and terrain adaptation against vanilla for every oracle seed.
#[test]
fn placement_matches_vanilla() {
    // A file given in PLACE_FILE names its dimension, such as structplace_nether_{seed}_96_fortress.txt.
    let dims = match std::env::var("PLACE_FILE") {
        Ok(f) if f.contains("structplace_nether") => vec![(Dimension::Nether, "nether")],
        Ok(f) if f.contains("structplace_end") => vec![(Dimension::End, "end")],
        Ok(_) => vec![(Dimension::Overworld, "overworld")],
        Err(_) => vec![
            (Dimension::Overworld, "overworld"),
            (Dimension::Nether, "nether"),
            (Dimension::End, "end"),
        ],
    };
    let mut failures = Vec::new();
    for seed in SEEDS.iter().copied().chain([1, 2, 4, 777]) {
        for (dim, name) in &dims {
            let files = files_for(name, seed);
            if files.is_empty() && SEEDS.contains(&seed) {
                magnetite_data::skip_test(
                    "structure placement files are missing, run cargo xtask fixtures",
                );
            }
            for file in files {
                for (key, bad) in run(*dim, name, seed, &file) {
                    if bad > 0 {
                        failures.push(format!("{name} {seed} {file} {key} {bad}"));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "inexact structures {failures:#?}");
}
