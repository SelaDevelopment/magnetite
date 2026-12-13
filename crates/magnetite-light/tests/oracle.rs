// Compares Rust light with dumps of the vanilla light engine.

use magnetite_data::blocks::by_name;
use magnetite_light::{Neighbourhood, light_area, light_chunk, section_mask, set_blocks};
use magnetite_world::{Chunk, ChunkCell, ChunkLight, ChunkPos, MIN_Y, Nibbles};

// Light sections of the overworld the dumps cover.
const LIGHT_SECTIONS: usize = 26;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

fn oracle_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../generated/oracle/light")
}

/// One vanilla layer as the light packet sees it.
#[derive(Debug, Clone, PartialEq)]
enum Layer {
    None,
    Empty,
    Data(Vec<u8>),
}

/// Sky and block layers of the 25 chunks.
type Layers = (Vec<Vec<Layer>>, Vec<Vec<Layer>>);
/// Block edits of one round.
type Edits = Vec<([i32; 3], u32)>;

struct Dump {
    center: ChunkPos,
    chunks: Vec<Chunk>,
    sky: Vec<Vec<Layer>>,
    block: Vec<Vec<Layer>>,
    /// Block edits and the vanilla layers after each round.
    rounds: Vec<(Edits, Layers)>,
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a
    }
    fn i32(&mut self) -> i32 {
        i32::from_be_bytes(self.take(4).try_into().unwrap())
    }
    fn layers(&mut self) -> Layers {
        let (mut sky, mut block) = (Vec::new(), Vec::new());
        for _ in 0..25 {
            let (mut s, mut b) = (Vec::new(), Vec::new());
            for _ in 0..LIGHT_SECTIONS {
                s.push(self.layer());
                b.push(self.layer());
            }
            sky.push(s);
            block.push(b);
        }
        (sky, block)
    }
    fn layer(&mut self) -> Layer {
        match self.take(1)[0] {
            0 => Layer::None,
            1 => Layer::Empty,
            _ => Layer::Data(self.take(2048).to_vec()),
        }
    }
}

fn read_dump(bytes: &[u8]) -> Dump {
    let mut r = Reader(bytes);
    assert_eq!(r.i32(), 0x4D4C4954, "magic");
    assert_eq!(r.i32(), 2, "version");
    r.take(8);
    let center = ChunkPos::new(r.i32(), r.i32());
    assert_eq!((r.i32(), r.i32()), (MIN_Y, 384));
    assert_eq!(r.i32() as usize, LIGHT_SECTIONS);
    let (mut chunks, mut sky, mut block) = (Vec::new(), Vec::new(), Vec::new());
    for dz in -2..=2 {
        for dx in -2..=2 {
            let pos = ChunkPos::new(center.x + dx, center.z + dz);
            let mut c = Chunk::new(pos, 0);
            let states = r.take(384 * 256 * 2);
            for (i, s) in states.chunks_exact(2).enumerate() {
                let state = u16::from_be_bytes([s[0], s[1]]) as u32;
                if state != 0 {
                    c.set_block(i & 15, MIN_Y + (i >> 8) as i32, (i >> 4) & 15, state);
                }
            }
            let (mut s, mut b) = (Vec::new(), Vec::new());
            for _ in 0..LIGHT_SECTIONS {
                s.push(r.layer());
                b.push(r.layer());
            }
            chunks.push(c);
            sky.push(s);
            block.push(b);
        }
    }
    let mut rounds = Vec::new();
    for _ in 0..r.i32() {
        let edits = (0..r.i32())
            .map(|_| ([r.i32(), r.i32(), r.i32()], r.i32() as u32))
            .collect();
        rounds.push((edits, r.layers()));
    }
    assert!(r.0.is_empty(), "trailing bytes");
    Dump {
        center,
        chunks,
        sky,
        block,
        rounds,
    }
}

fn as_layer(n: &Option<Nibbles>) -> Layer {
    match n {
        None => Layer::None,
        Some(n) if n.is_empty() => Layer::Empty,
        Some(n) => Layer::Data(n.to_bytes()),
    }
}

#[derive(Default, Debug)]
struct Diff {
    layers: usize,
    kinds: usize,
    nibbles: usize,
}

fn nibble(bytes: &[u8], i: usize) -> u8 {
    (bytes[i >> 1] >> ((i & 1) * 4)) & 15
}

// Counts layer kind and value differences between vanilla and Rust.
fn compare(want: &[Layer], got: &ChunkLight, sky: bool, d: &mut Diff, label: &str) {
    let ours = if sky { &got.sky } else { &got.block };
    for (i, w) in want.iter().enumerate() {
        let g = as_layer(&ours[i]);
        d.layers += 1;
        let values = |l: &Layer| match l {
            Layer::None => None,
            Layer::Empty => Some(vec![0u8; 2048]),
            Layer::Data(b) => Some(b.clone()),
        };
        if std::mem::discriminant(w) != std::mem::discriminant(&g) {
            d.kinds += 1;
            if d.kinds <= 5 {
                eprintln!(
                    "{label} {} section {i} kind vanilla {w:?} rust {g:?}",
                    if sky { "sky" } else { "block" }
                );
            }
        }
        if let (Some(a), Some(b)) = (values(w), values(&g)) {
            let n = (0..4096)
                .filter(|&k| nibble(&a, k) != nibble(&b, k))
                .count();
            if n > 0 && d.nibbles == 0 {
                let k = (0..4096).find(|&k| nibble(&a, k) != nibble(&b, k)).unwrap();
                eprintln!(
                    "{label} {} section {i} first diff at {},{},{} vanilla {} rust {}",
                    if sky { "sky" } else { "block" },
                    k & 15,
                    k >> 8,
                    (k >> 4) & 15,
                    nibble(&a, k),
                    nibble(&b, k)
                );
            }
            d.nibbles += n;
        }
    }
}

// Counts blocks of interest so the report shows what the area covers.
fn coverage(chunks: &[Chunk]) -> String {
    let names = [
        "water",
        "lava",
        "glow_lichen",
        "oak_leaves",
        "spruce_leaves",
        "birch_leaves",
        "cave_air",
        "magma_block",
    ];
    let mut out = Vec::new();
    for name in names {
        let b = by_name(name).unwrap();
        let range = b.first_state..b.first_state + b.state_count;
        let mut n = 0;
        for c in chunks {
            for y in MIN_Y..MIN_Y + 384 {
                for z in 0..16 {
                    for x in 0..16 {
                        if range.contains(&c.block(x, y, z)) {
                            n += 1;
                        }
                    }
                }
            }
        }
        out.push(format!("{name} {n}"));
    }
    out.join(", ")
}

#[test]
fn light_matches_vanilla() {
    let Ok(dir) = std::fs::read_dir(oracle_dir()) else {
        magnetite_data::skip_test("the light dumps are missing, run cargo xtask fixtures");
        return;
    };
    let mut files: Vec<PathBuf> = dir.flatten().map(|e| e.path()).collect();
    files.sort();
    if files.is_empty() {
        magnetite_data::skip_test("there are no light dumps, run cargo xtask fixtures");
    }
    let mut total = (
        Diff::default(),
        Diff::default(),
        Diff::default(),
        Diff::default(),
    );
    for f in files {
        let dump = read_dump(&std::fs::read(&f).unwrap());
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        println!("{name}: {}", coverage(&dump.chunks));
        let c = dump.center;

        // The vanilla scenario, all chunks initialized and the center square lit.
        let mut chunks = dump
            .chunks
            .iter()
            .map(|ch| {
                let mut copy = Chunk::new(ch.pos, 0);
                copy.sections = ch.sections.clone();
                copy
            })
            .collect::<Vec<_>>();
        let lit: Vec<ChunkPos> = (-1..=1)
            .flat_map(|dz| (-1..=1).map(move |dx| ChunkPos::new(c.x + dx, c.z + dz)))
            .collect();
        let t = Instant::now();
        let mut refs: Vec<&mut Chunk> = chunks.iter_mut().collect();
        light_area(&mut refs, &lit);
        let area_ms = t.elapsed().as_secs_f64() * 1000.0;
        drop(refs);
        let (mut sky, mut block) = (Diff::default(), Diff::default());
        for (i, ch) in chunks.iter().enumerate() {
            let label = format!("{name} chunk {},{}", ch.pos.x, ch.pos.z);
            compare(&dump.sky[i], &ch.light, true, &mut sky, &label);
            compare(&dump.block[i], &ch.light, false, &mut block, &label);
        }
        println!(
            "  area of 25 chunks, sky {} kind and {} nibble mismatches, block {} kind and {} nibble mismatches, {:.1} ms",
            sky.kinds, sky.nibbles, block.kinds, block.nibbles, area_ms
        );

        // Vanilla block edits replayed through the in game update path.
        let order: Vec<ChunkPos> = chunks.iter().map(|c| c.pos).collect();
        let mut store: HashMap<ChunkPos, Box<ChunkCell>> = chunks
            .into_iter()
            .map(|c| (c.pos, Box::new(ChunkCell::new(c))))
            .collect();
        for (round, (edits, (want_sky, want_block))) in dump.rounds.iter().enumerate() {
            let t = Instant::now();
            set_blocks(&mut store, edits);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let mut d = Diff::default();
            for (i, pos) in order.iter().enumerate() {
                let ch = store.get_mut(pos).unwrap().inner_mut();
                let label = format!("{name} round {round} chunk {},{}", pos.x, pos.z);
                compare(&want_sky[i], &ch.light, true, &mut d, &label);
                compare(&want_block[i], &ch.light, false, &mut d, &label);
            }
            println!(
                "  edit round {round} with {} edits, {} kind and {} nibble mismatches, {ms:.2} ms",
                edits.len(),
                d.kinds,
                d.nibbles
            );
            total.3.layers += d.layers;
            total.3.kinds += d.kinds;
            total.3.nibbles += d.nibbles;
        }

        // The production job for the center chunk, lit from its neighbourhood alone.
        let at = |dx: i32, dz: i32| &dump.chunks[((dz + 2) * 5 + dx + 2) as usize];
        let n = Neighbourhood {
            center: c,
            min_y: MIN_Y,
            blocks: std::array::from_fn(|i| {
                Some(at(i as i32 % 3 - 1, i as i32 / 3 - 1).sections.as_slice())
            }),
            masks: std::array::from_fn(|i| {
                section_mask(&at(i as i32 % 5 - 2, i as i32 / 5 - 2).sections)
            }),
        };
        let t = Instant::now();
        let job = light_chunk(&n);
        let job_ms = t.elapsed().as_secs_f64() * 1000.0;
        let mut jd = Diff::default();
        compare(&dump.sky[12], &job, true, &mut jd, &format!("{name} job"));
        compare(
            &dump.block[12],
            &job,
            false,
            &mut jd,
            &format!("{name} job"),
        );
        println!(
            "  center job, {} kind and {} nibble mismatches, {:.2} ms",
            jd.kinds, jd.nibbles, job_ms
        );
        for (t, d) in [
            (&mut total.0, sky),
            (&mut total.1, block),
            (&mut total.2, jd),
        ] {
            t.layers += d.layers;
            t.kinds += d.kinds;
            t.nibbles += d.nibbles;
        }
    }
    println!(
        "totals sky {:?} block {:?} job {:?} edits {:?}",
        total.0, total.1, total.2, total.3
    );
    assert_eq!(
        total.0.kinds + total.0.nibbles,
        0,
        "sky light differs from vanilla"
    );
    assert_eq!(
        total.1.kinds + total.1.nibbles,
        0,
        "block light differs from vanilla"
    );
    assert_eq!(
        total.2.kinds + total.2.nibbles,
        0,
        "chunk job differs from vanilla"
    );
    assert_eq!(
        total.3.kinds + total.3.nibbles,
        0,
        "light after edits differs from vanilla"
    );
}
