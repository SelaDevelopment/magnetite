// The legacy block and item tables and the outline and visual block shapes for op 136.

use magnetite_jvm::wire::{WireReader, WireWriter};
use std::sync::OnceLock;

/// The legacy tables, block keys with their states and item ids with data and item name.
struct Legacy {
    blocks: Vec<(i32, u32)>,
    items: Vec<(i32, i32, String)>,
}

fn legacy() -> &'static Legacy {
    static T: OnceLock<Legacy> = OnceLock::new();
    T.get_or_init(|| {
        let v: serde_json::Value =
            serde_json::from_str(magnetite_data::legacy::LEGACY_JSON).unwrap_or_default();
        let mut blocks = Vec::new();
        for e in v["blocks"].as_array().into_iter().flatten() {
            let (Some(key), Some(name)) = (e[0].as_i64(), e[1].as_str()) else {
                continue;
            };
            let Some(mut state) = magnetite_data::blocks::default_state(name) else {
                continue;
            };
            for (k, val) in e[2].as_object().into_iter().flatten() {
                if let Some(val) = val.as_str() {
                    state = magnetite_block::state::with(state, k, val);
                }
            }
            blocks.push((key as i32, state));
        }
        let mut items = Vec::new();
        for e in v["items"].as_array().into_iter().flatten() {
            if let (Some(id), Some(data), Some(name)) =
                (e[0].as_i64(), e[1].as_i64(), e[2].as_str())
            {
                items.push((id as i32, data as i32, name.to_owned()));
            }
        }
        Legacy { blocks, items }
    })
}

/// Op 136 kind 6, the legacy block keys with their states, then legacy items with their names.
pub(crate) fn write_table(w: &mut WireWriter) {
    let t = legacy();
    w.int(t.blocks.len() as i32);
    for &(key, state) in &t.blocks {
        w.int(key).int(state as i32);
    }
    w.int(t.items.len() as i32);
    for (id, data, name) in &t.items {
        w.int(*id).int(*data).str(name);
    }
}

/// Outline and visual shapes per state with the offset facts.
struct Shapes {
    boxes: Vec<Vec<[f64; 6]>>,
    // Outline shape, visual shape, flags, largest horizontal and vertical offset.
    states: Vec<(u32, u32, u8, f32, f32)>,
}

// Flag bits of a state, the offset kind in the low two bits.
const OUTLINE_MOVES: u8 = 4;
const VISUAL_MOVES: u8 = 8;

fn shapes() -> &'static Shapes {
    static T: OnceLock<Shapes> = OnceLock::new();
    T.get_or_init(|| {
        let v: serde_json::Value =
            serde_json::from_str(magnetite_data::legacy::SHAPES_JSON).unwrap_or_default();
        let boxes = v["shapes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| {
                s.as_array()
                    .into_iter()
                    .flatten()
                    .map(|b| std::array::from_fn(|i| b[i].as_f64().unwrap_or(0.0)))
                    .collect()
            })
            .collect();
        let states = v["states"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| {
                (
                    s[0].as_u64().unwrap_or(0) as u32,
                    s[1].as_u64().unwrap_or(0) as u32,
                    s[2].as_u64().unwrap_or(0) as u8,
                    s[3].as_f64().unwrap_or(0.0) as f32,
                    s[4].as_f64().unwrap_or(0.0) as f32,
                )
            })
            .collect();
        Shapes { boxes, states }
    })
}

// The position seed of vanilla Mth getSeed.
fn seed(x: i32, y: i32, z: i32) -> i64 {
    let mut s = i64::from(x.wrapping_mul(3_129_871))
        ^ i64::from(z).wrapping_mul(116_129_781)
        ^ i64::from(y);
    s = s
        .wrapping_mul(s)
        .wrapping_mul(42_317_861)
        .wrapping_add(s.wrapping_mul(11));
    s >> 16
}

/// The random offset of a state at a block, like the offset function of its block properties.
pub(crate) fn offset(kind: u8, max_h: f32, max_v: f32, x: i32, z: i32) -> [f64; 3] {
    if kind & 3 == 0 {
        return [0.0; 3];
    }
    let s = seed(x, 0, z);
    let h = f64::from(max_h);
    let part = |bits: i64| f64::from((bits & 15) as f32 / 15.0);
    let ox = ((part(s) - 0.5) * 0.5).clamp(-h, h);
    let oz = ((part(s >> 8) - 0.5) * 0.5).clamp(-h, h);
    let oy = if kind & 3 == 2 {
        (part(s >> 4) - 1.0) * f64::from(max_v)
    } else {
        0.0
    };
    [ox, oy, oz]
}

/// Boxes of a state by mode, zero collision, one outline, two visual, moved by the block offset.
pub(crate) fn boxes(state: u32, mode: i32, at: [i32; 3]) -> (bool, Vec<[f64; 6]>) {
    let t = shapes();
    let collision = || magnetite_data::blocks::collision_boxes(state).to_vec();
    if mode == 0 {
        return (false, collision());
    }
    let Some(&(outline, visual, flags, max_h, max_v)) = t.states.get(state as usize) else {
        return (false, collision());
    };
    let (index, moves) = if mode == 1 {
        (outline, flags & OUTLINE_MOVES != 0)
    } else {
        (visual, flags & VISUAL_MOVES != 0)
    };
    let mut out = t.boxes.get(index as usize).cloned().unwrap_or_default();
    if moves {
        let o = offset(flags, max_h, max_v, at[0], at[2]);
        for b in &mut out {
            for i in 0..6 {
                b[i] += o[i % 3];
            }
        }
    }
    (moves, out)
}

/// Op 136 kind 7, the boxes of a state by mode at a block.
pub(crate) fn shape(r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    let state = u32::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
    if state >= magnetite_data::blocks::STATE_COUNT {
        return Err(-1);
    }
    let mode = r.int().ok_or(-1)?;
    let at = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
    let (moves, list) = boxes(state, mode, at);
    w.int(i32::from(moves)).int(list.len() as i32);
    for b in list {
        for v in b {
            w.double(v);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_states_upgrade_like_the_flattening() {
        let t = legacy();
        if t.blocks.is_empty() {
            eprintln!("legacy table missing, run cargo xtask extract");
            return;
        }
        let find = |k: i32| t.blocks.iter().find(|b| b.0 == k).map(|b| b.1);
        let wool = find(35 << 4 | 14).expect("red wool");
        assert_eq!(magnetite_block::state::name(wool), "minecraft:red_wool");
        let stairs = find(53 << 4 | 2).expect("oak stairs");
        assert_eq!(
            magnetite_block::state::prop(stairs, "facing"),
            Some("south")
        );
        assert_eq!(
            magnetite_block::state::name(find(31 << 4 | 1).unwrap()),
            "minecraft:short_grass"
        );
        assert!(
            t.items
                .iter()
                .any(|(id, data, n)| *id == 351 && *data == 4 && n == "minecraft:lapis_lazuli")
        );
    }

    #[test]
    fn outline_shapes_follow_the_offset() {
        if shapes().states.is_empty() {
            eprintln!("shape table missing, run cargo xtask extract");
            return;
        }
        let poppy = magnetite_data::blocks::default_state("poppy").unwrap();
        assert!(magnetite_data::blocks::collision_boxes(poppy).is_empty());
        let (moves, outline) = boxes(poppy, 1, [5, 64, 9]);
        assert!(moves);
        assert_eq!(outline.len(), 1);
        let o = offset(1, 0.25, 0.0, 5, 9);
        assert!(
            (outline[0][0] - (0.3125 + o[0])).abs() < 1e-9,
            "{outline:?} {o:?}"
        );
        let fence = magnetite_data::blocks::default_state("oak_fence").unwrap();
        let (_, fence_outline) = boxes(fence, 1, [0, 0, 0]);
        assert!(fence_outline.iter().all(|b| b[4] <= 1.0));
        assert!(boxes(fence, 0, [0, 0, 0]).1.iter().any(|b| b[4] > 1.0));
        let glass = magnetite_data::blocks::default_state("glass").unwrap();
        assert!(boxes(glass, 2, [0, 0, 0]).1.is_empty());
        assert_eq!(boxes(glass, 1, [0, 0, 0]).1.len(), 1);
    }
}
