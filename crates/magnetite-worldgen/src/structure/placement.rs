// Structure set placement, strongholds rings and locating.

use super::StructureGenerator;
use super::defs::{Placement, Reduction, SpreadType};
use crate::random::{LegacyRandomSource, Random, RandomSource, WorldgenRandom};
use magnetite_world::ChunkPos;

fn legacy_random() -> WorldgenRandom {
    WorldgenRandom::new(Random::Legacy(LegacyRandomSource::new(0)))
}

fn reduction_passes(
    method: Reduction,
    seed: i64,
    salt: i32,
    sx: i32,
    sz: i32,
    probability: f32,
) -> bool {
    let mut r = legacy_random();
    match method {
        // vanilla passes the salt as x and the chunk z as the salt here
        Reduction::Default => {
            r.set_large_feature_with_salt(seed, salt, sx, sz);
            r.next_float() < probability
        }
        Reduction::Type1 => {
            let cx = sx >> 4;
            let cz = sz >> 4;
            r.set_seed(((cx ^ (cz << 4)) as i64) ^ seed);
            r.next_int();
            r.next_int_bound((1.0f32 / probability) as i32) == 0
        }
        Reduction::Type2 => {
            r.set_large_feature_with_salt(seed, sx, sz, 10387320);
            r.next_float() < probability
        }
        Reduction::Type3 => {
            r.set_large_feature_seed(seed, sx, sz);
            r.next_double() < probability as f64
        }
    }
}

/// Potential structure chunk of a random spread grid cell.
pub fn potential_chunk(
    seed: i64,
    sx: i32,
    sz: i32,
    spacing: i32,
    separation: i32,
    spread: SpreadType,
    salt: i32,
) -> (i32, i32) {
    let gx = sx.div_euclid(spacing);
    let gz = sz.div_euclid(spacing);
    let mut r = legacy_random();
    r.set_large_feature_with_salt(seed, gx, gz, salt);
    let limit = spacing - separation;
    let eval = |r: &mut WorldgenRandom| match spread {
        SpreadType::Linear => r.next_int_bound(limit),
        SpreadType::Triangular => (r.next_int_bound(limit) + r.next_int_bound(limit)) / 2,
    };
    let dx = eval(&mut r);
    let dz = eval(&mut r);
    (gx * spacing + dx, gz * spacing + dz)
}

/// True when a chunk is a structure chunk of a set.
pub fn is_structure_chunk(sg: &StructureGenerator, set: usize, cx: i32, cz: i32) -> bool {
    let def = &sg.defs().sets[set];
    let seed = sg.seed();
    let (placement_ok, salt, frequency, reduction, exclusion) = match &def.placement {
        Placement::RandomSpread {
            spacing,
            separation,
            spread,
            salt,
            frequency,
            reduction,
            exclusion,
            ..
        } => (
            potential_chunk(seed, cx, cz, *spacing, *separation, *spread, *salt) == (cx, cz),
            *salt,
            *frequency,
            *reduction,
            exclusion,
        ),
        Placement::ConcentricRings {
            salt,
            frequency,
            reduction,
            exclusion,
            ..
        } => (
            sg.ring_positions().contains(&ChunkPos::new(cx, cz)),
            *salt,
            *frequency,
            *reduction,
            exclusion,
        ),
    };
    if !placement_ok {
        return false;
    }
    if frequency < 1.0 && !reduction_passes(reduction, seed, salt, cx, cz, frequency) {
        return false;
    }
    if let Some((other, range)) = exclusion
        && let Some(oi) = sg.defs().set_index(other)
    {
        for tx in cx - range..=cx + range {
            for tz in cz - range..=cz + range {
                if is_structure_chunk(sg, oi, tx, tz) {
                    return false;
                }
            }
        }
    }
    true
}

fn round(v: f64) -> i32 {
    (v + 0.5).floor() as i64 as i32
}

/// Ring positions of the first concentric rings placement of the dimension.
pub fn ring_positions(sg: &StructureGenerator) -> Vec<ChunkPos> {
    let defs = sg.defs();
    let Some(Placement::ConcentricRings {
        distance,
        spread,
        count,
        preferred,
        ..
    }) = sg
        .active_sets()
        .iter()
        .map(|&i| &defs.sets[i].placement)
        .find(|p| matches!(p, Placement::ConcentricRings { .. }))
    else {
        return Vec::new();
    };
    let (distance, mut spread, count) = (*distance, *spread, *count);
    let mut out = Vec::new();
    if count == 0 {
        return out;
    }
    // Rings of superflat worlds are the same for every seed.
    let seeded = sg.generator().flat().is_none_or(|f| f.seeded_rings());
    let mut random = Random::new(true, if seeded { sg.seed() } else { 0 });
    let mut angle = random.next_double() * std::f64::consts::PI * 2.0;
    let mut in_circle = 0;
    let mut circle = 0;
    for i in 0..count {
        let dist = (4 * distance + distance * circle * 6) as f64
            + (random.next_double() - 0.5) * (distance as f64 * 2.5);
        let ix = round(angle.cos() * dist);
        let iz = round(angle.sin() * dist);
        let mut search = random.fork();
        out.push(
            find_preferred(
                sg,
                (ix << 4) + 8,
                (iz << 4) + 8,
                112,
                preferred,
                &mut search,
            )
            .map_or(ChunkPos::new(ix, iz), |(x, z)| {
                ChunkPos::new(x >> 4, z >> 4)
            }),
        );
        angle += std::f64::consts::TAU / spread as f64;
        in_circle += 1;
        if in_circle == spread {
            circle += 1;
            in_circle = 0;
            spread += 2 * spread / (circle + 1);
            spread = spread.min(count - i);
            angle += random.next_double() * std::f64::consts::PI * 2.0;
        }
    }
    out
}

// Biome search on a square.
fn find_preferred(
    sg: &StructureGenerator,
    ox: i32,
    oz: i32,
    radius: i32,
    allowed: &super::defs::BiomeSet,
    random: &mut impl RandomSource,
) -> Option<(i32, i32)> {
    let (cx, cz) = (ox >> 2, oz >> 2);
    let r = radius >> 2;
    let mut result = None;
    let mut found = 0;
    for z in -r..=r {
        for x in -r..=r {
            let b = sg.generator().biome_at(cx + x, 0, cz + z);
            if allowed.contains(&*b.name) {
                if result.is_none() || random.next_int_bound(found + 1) == 0 {
                    result = Some(((cx + x) << 2, (cz + z) << 2));
                }
                found += 1;
            }
        }
    }
    result
}

/// Finds the nearest accepted start of the named structures with the index of its name.
pub fn locate(
    sg: &StructureGenerator,
    names: &[String],
    origin: [i32; 3],
    radius: i32,
    accept: &mut dyn FnMut(usize, i32, i32) -> bool,
) -> Option<([i32; 3], usize)> {
    let defs = sg.defs();
    // Wanted structures of each set that this world can have.
    let mut scans: Vec<(usize, Vec<(usize, usize)>)> = Vec::new();
    for (name, id) in names.iter().enumerate() {
        let Some(wanted) = defs.structure_index(id).filter(|&i| sg.fits_biomes(i)) else {
            continue;
        };
        for &set in sg.active_sets() {
            if !defs.sets[set].structures.iter().any(|s| s.0 == wanted) {
                continue;
            }
            match scans.iter_mut().find(|s| s.0 == set) {
                Some(scan) => scan.1.push((name, wanted)),
                None => scans.push((set, vec![(name, wanted)])),
            }
        }
    }
    let mut start_at = |set: usize, wanted: &[(usize, usize)], x: i32, z: i32| {
        wanted
            .iter()
            .find(|w| sg.has_start(set, w.1, x, z) && accept(w.0, x, z))
            .map(|w| w.0)
    };
    let mut best = None;
    let mut closest = f64::MAX;
    for (set, wanted) in &scans {
        let Placement::ConcentricRings { locate_offset, .. } = &defs.sets[*set].placement else {
            continue;
        };
        let mut found = None;
        let mut near = f64::MAX;
        for p in sg.ring_positions() {
            let away = distance([p.x * 16 + 8, 32, p.z * 16 + 8], origin);
            if away < near
                && let Some(name) = start_at(*set, wanted, p.x, p.z)
            {
                found = Some((place_of(p.x, p.z, *locate_offset), name));
                near = away;
            }
        }
        if let Some(found) = found
            && distance(found.0, origin) < closest
        {
            closest = distance(found.0, origin);
            best = Some(found);
        }
    }
    let (ox, oz) = (origin[0] >> 4, origin[2] >> 4);
    for r in 0..=radius {
        let mut any = false;
        for (set, wanted) in &scans {
            let Placement::RandomSpread {
                spacing,
                separation,
                spread,
                salt,
                locate_offset,
                ..
            } = &defs.sets[*set].placement
            else {
                continue;
            };
            let found = ring(r).find_map(|(x, z)| {
                let (x, z) = potential_chunk(
                    sg.seed(),
                    ox.wrapping_add(spacing.wrapping_mul(x)),
                    oz.wrapping_add(spacing.wrapping_mul(z)),
                    *spacing,
                    *separation,
                    *spread,
                    *salt,
                );
                let name = start_at(*set, wanted, x, z)?;
                Some((place_of(x, z, *locate_offset), name))
            });
            if let Some(found) = found {
                any = true;
                if distance(found.0, origin) < closest {
                    closest = distance(found.0, origin);
                    best = Some(found);
                }
            }
        }
        if any {
            break;
        }
    }
    best
}

// The cells on the edge of a square.
fn ring(r: i32) -> impl Iterator<Item = (i32, i32)> {
    (-r..=r).flat_map(move |x| {
        let step = if x.abs() == r { 1 } else { 2 * r };
        (-r..=r).step_by(step.max(1) as usize).map(move |z| (x, z))
    })
}

// The block a start chunk is located at.
fn place_of(x: i32, z: i32, offset: (i32, i32, i32)) -> [i32; 3] {
    [x * 16 + offset.0, offset.1, z * 16 + offset.2]
}

// The squared distance of two blocks.
fn distance(a: [i32; 3], b: [i32; 3]) -> f64 {
    (0..3)
        .map(|i| (f64::from(a[i]) - f64::from(b[i])).powi(2))
        .sum()
}
