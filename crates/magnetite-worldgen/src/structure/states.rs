// Block state helpers for structure code.

use super::geom::{Direction, Mirror, Rotation};
use magnetite_data::blocks;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// State id of a block default state by name.
pub fn state(name: &str) -> u32 {
    blocks::default_state(name).unwrap_or(0)
}

/// State id of a block with property values.
pub fn state_with(name: &str, props: &[(&str, &str)]) -> u32 {
    blocks::by_name(name)
        .and_then(|b| b.state_with(props))
        .unwrap_or_else(|| state(name))
}

/// True for air states.
pub fn is_air(s: u32) -> bool {
    blocks::is_air_state(s)
}

/// Registry name of the block of a state.
pub fn block_name(s: u32) -> &'static str {
    blocks::block_of_state(s).map_or("minecraft:air", |b| b.name)
}

/// True when the state belongs to the named block.
pub fn is_block(s: u32, name: &str) -> bool {
    let n = block_name(s);
    n == name || n.strip_prefix("minecraft:") == Some(name)
}

/// Property values of a state.
pub fn props(s: u32) -> Vec<(&'static str, &'static str)> {
    let Some(b) = blocks::block_of_state(s) else {
        return Vec::new();
    };
    let mut idx = s - b.first_state;
    let mut out = Vec::new();
    for (name, vals) in b.properties.iter().rev() {
        let n = vals.len() as u32;
        out.push((*name, vals[(idx % n) as usize]));
        idx /= n;
    }
    out.reverse();
    out
}

/// Value of one property.
pub fn get(s: u32, prop: &str) -> Option<&'static str> {
    props(s)
        .into_iter()
        .find(|(k, _)| *k == prop)
        .map(|(_, v)| v)
}

/// State with one property replaced, unchanged when missing.
pub fn set(s: u32, prop: &str, value: &str) -> u32 {
    let Some(b) = blocks::block_of_state(s) else {
        return s;
    };
    let mut idx = s - b.first_state;
    let mut stride = 1;
    for (pname, vals) in b.properties.iter().rev() {
        let n = vals.len() as u32;
        if *pname == prop {
            let Some(new) = vals.iter().position(|x| *x == value) else {
                return s;
            };
            let cur = (idx / stride) % n;
            idx = idx - cur * stride + new as u32 * stride;
            return b.first_state + idx;
        }
        stride *= n;
    }
    s
}

fn rotate_dir_name(v: &str, r: Rotation) -> &'static str {
    Direction::from_name(v).map_or("north", |d| d.rotate(r).name())
}

fn mirror_dir(d: Direction, m: Mirror) -> Direction {
    match m {
        Mirror::LeftRight if d.is_z_axis() => d.opposite(),
        Mirror::FrontBack if matches!(d, Direction::West | Direction::East) => d.opposite(),
        _ => d,
    }
}

fn rail_shape(v: &str, r: Rotation) -> String {
    let parts: Vec<&str> = v.split('_').collect();
    let map = |p: &str| -> String {
        match p {
            "north" | "east" | "south" | "west" => rotate_dir_name(p, r).to_owned(),
            other => other.to_owned(),
        }
    };
    if parts.len() == 2 && parts[0] != "ascending" {
        if v == "north_south" || v == "east_west" {
            return match r {
                Rotation::Cw90 | Rotation::Ccw90 => if v == "north_south" {
                    "east_west"
                } else {
                    "north_south"
                }
                .to_owned(),
                _ => v.to_owned(),
            };
        }
        // corner shapes keep their order of names
        let a = map(parts[0]);
        let b = map(parts[1]);
        let order = ["south_east", "south_west", "north_west", "north_east"];
        let cand = format!("{a}_{b}");
        let cand2 = format!("{b}_{a}");
        return order
            .iter()
            .find(|o| **o == cand || **o == cand2)
            .map_or(cand, |o| (*o).to_owned());
    }
    if parts.len() == 2 {
        return format!("ascending_{}", map(parts[1]));
    }
    v.to_owned()
}

// Rotated states for the three turns, filled on first use since each result never changes.
fn rotated() -> &'static [AtomicU32] {
    static T: OnceLock<Vec<AtomicU32>> = OnceLock::new();
    T.get_or_init(|| {
        (0..blocks::STATE_COUNT as usize * 3)
            .map(|_| AtomicU32::new(u32::MAX))
            .collect()
    })
}

/// Rotates a state around the y axis.
pub fn rotate(s: u32, r: Rotation) -> u32 {
    let turn = match r {
        Rotation::None => return s,
        Rotation::Cw90 => 0,
        Rotation::Cw180 => 1,
        Rotation::Ccw90 => 2,
    };
    let Some(slot) = rotated().get(s as usize * 3 + turn) else {
        return rotate_uncached(s, r);
    };
    let v = slot.load(Ordering::Relaxed);
    if v != u32::MAX {
        return v;
    }
    let v = rotate_uncached(s, r);
    slot.store(v, Ordering::Relaxed);
    v
}

fn rotate_uncached(s: u32, r: Rotation) -> u32 {
    let Some(b) = blocks::block_of_state(s) else {
        return s;
    };
    let pr = props(s);
    if pr.is_empty() {
        return s;
    }
    let has = |n: &str| pr.iter().any(|(k, _)| *k == n);
    let mut out = s;
    let is_rail = b.name.ends_with("rail");
    if is_rail && has("shape") {
        let v = pr
            .iter()
            .find(|(k, _)| *k == "shape")
            .map(|(_, v)| *v)
            .unwrap_or("");
        return set(s, "shape", &rail_shape(v, r));
    }
    if b.name == "minecraft:jigsaw" || has("orientation") {
        let v = get(s, "orientation").unwrap_or("north_up");
        if let Some((f, t)) = v.split_once('_') {
            let nf = rotate_dir_name(f, r);
            let nt = rotate_dir_name(t, r);
            return set(s, "orientation", &format!("{nf}_{nt}"));
        }
    }
    if has("facing") && !b.name.ends_with("shulker_box") {
        let v = get(s, "facing").unwrap_or("north");
        out = set(out, "facing", rotate_dir_name(v, r));
    }
    if let Some(v) = get(s, "axis")
        && matches!(r, Rotation::Cw90 | Rotation::Ccw90)
    {
        let nv = match v {
            "x" => "z",
            "z" => "x",
            o => o,
        };
        out = set(out, "axis", nv);
    }
    if let Some(v) = get(s, "rotation")
        && let Ok(n) = v.parse::<i32>()
    {
        out = set(
            out,
            "rotation",
            &((n + r.index() as i32 * 4) & 15).to_string(),
        );
    }
    if has("north") && has("east") && has("south") && has("west") {
        let vals: Vec<(Direction, &str)> = Direction::HORIZONTAL
            .iter()
            .map(|d| (*d, get(s, d.name()).unwrap_or("false")))
            .collect();
        for (d, v) in vals {
            out = set(out, d.rotate(r).name(), v);
        }
    }
    out
}

/// Mirrors a state.
pub fn mirror(s: u32, m: Mirror) -> u32 {
    if m == Mirror::None {
        return s;
    }
    let Some(b) = blocks::block_of_state(s) else {
        return s;
    };
    let mut out = s;
    let mut flipped = true;
    if let Some(v) = get(s, "facing")
        && let Some(d) = Direction::from_name(v)
    {
        flipped = mirror_dir(d, m) != d;
        out = set(out, "facing", mirror_dir(d, m).name());
    }
    if let Some(v) = get(s, "shape")
        && b.name.contains("stairs")
        && flipped
    {
        {
            // inner and outer shapes swap handedness
            let nv = match v {
                "inner_left" => "inner_right",
                "inner_right" => "inner_left",
                "outer_left" => "outer_right",
                "outer_right" => "outer_left",
                o => o,
            };
            out = set(out, "shape", nv);
        }
    }
    if let Some(v) = get(s, "hinge") {
        out = set(out, "hinge", if v == "left" { "right" } else { "left" });
    }
    if get(s, "north").is_some() && get(s, "east").is_some() {
        let (a, c) = match m {
            Mirror::LeftRight => ("north", "south"),
            _ => ("east", "west"),
        };
        if let (Some(va), Some(vc)) = (get(s, a), get(s, c)) {
            out = set(out, a, vc);
            out = set(out, c, va);
        }
    }
    out
}

/// State of another block with every property copied that both blocks have.
pub fn with_properties_of(name: &str, from: u32) -> u32 {
    let Some(b) = blocks::by_name(name) else {
        return 0;
    };
    let mut out = b.default_state;
    for (k, v) in props(from) {
        if b.properties
            .iter()
            .any(|(pk, vals)| *pk == k && vals.contains(&v))
        {
            out = set(out, k, v);
        }
    }
    out
}
