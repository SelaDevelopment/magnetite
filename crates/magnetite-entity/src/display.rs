// Block, item and text displays and interaction entities, between saved data and synched data.

use crate::entity::Entity;
use crate::item_nbt::{item_from_nbt, item_to_nbt, text_from_tag};
use magnetite_data::entity_data::{
    display as d, display_block_display as bd, display_item_display as id,
    display_text_display as td, interaction as it,
};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};
use magnetite_text::Component;

const BILLBOARDS: [&str; 4] = ["fixed", "vertical", "horizontal", "center"];
const CONTEXTS: [&str; 10] = [
    "none",
    "thirdperson_lefthand",
    "thirdperson_righthand",
    "firstperson_lefthand",
    "firstperson_righthand",
    "head",
    "gui",
    "ground",
    "fixed",
    "on_shelf",
];
const DEFAULT_BACKGROUND: i32 = 0x4000_0000;
// Text display style bits.
const SHADOW: i8 = 1;
const SEE_THROUGH: i8 = 2;
const DEFAULT_BG: i8 = 4;
const ALIGN_LEFT: i8 = 8;
const ALIGN_RIGHT: i8 = 16;

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn is_display(name: &str) -> bool {
    matches!(
        short(name),
        "block_display" | "item_display" | "text_display"
    )
}

fn num(tag: &Compound, key: &str) -> Option<f64> {
    match tag.get(key)? {
        Tag::Float(f) => Some(*f as f64),
        Tag::Double(v) => Some(*v),
        other => other.as_i64().map(|v| v as f64),
    }
}

fn floats_of(t: &Tag) -> Option<Vec<f64>> {
    let list: Vec<f64> = match t {
        Tag::List(l) => l
            .iter()
            .map(|v| match v {
                Tag::Float(f) => Some(*f as f64),
                Tag::Double(v) => Some(*v),
                other => other.as_i64().map(|v| v as f64),
            })
            .collect::<Option<_>>()?,
        Tag::IntArray(a) => a.iter().map(|v| *v as f64).collect(),
        _ => return None,
    };
    Some(list)
}

fn vec3(t: Option<&Tag>, default: [f64; 3]) -> [f64; 3] {
    match t.and_then(floats_of) {
        Some(v) if v.len() == 3 => [v[0], v[1], v[2]],
        _ => default,
    }
}

type Quat = [f64; 4];

const IDENTITY: Quat = [0.0, 0.0, 0.0, 1.0];

// A rotation as four components or as an angle around an axis, like vanilla QUATERNIONF.
fn quat(t: Option<&Tag>) -> Quat {
    match t {
        Some(Tag::Compound(c)) => {
            let angle = num(c, "angle").unwrap_or(0.0);
            let [x, y, z] = vec3(c.get("axis"), [0.0, 0.0, 0.0]);
            let s = (angle * 0.5).sin();
            [x * s, y * s, z * s, (angle * 0.5).cos()]
        }
        Some(t) => match floats_of(t) {
            Some(v) if v.len() == 4 => normalize([v[0], v[1], v[2], v[3]]),
            _ => IDENTITY,
        },
        None => IDENTITY,
    }
}

fn normalize(q: Quat) -> Quat {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if n < 1.0e-12 {
        IDENTITY
    } else {
        [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
    }
}

type Mat3 = [[f64; 3]; 3];

fn mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

fn transpose(a: &Mat3) -> Mat3 {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in a.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            out[j][i] = *v;
        }
    }
    out
}

fn det(a: &Mat3) -> f64 {
    a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
        - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
}

fn column(a: &Mat3, j: usize) -> [f64; 3] {
    [a[0][j], a[1][j], a[2][j]]
}

fn set_column(a: &mut Mat3, j: usize, v: [f64; 3]) {
    for (i, x) in v.iter().enumerate() {
        a[i][j] = *x;
    }
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

// Eigen vectors of a symmetric matrix by Jacobi rotations, as columns, with the eigen values.
fn eigen(mut a: Mat3) -> (Mat3, [f64; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..64 {
        let (mut p, mut q, mut big) = (0, 1, 0.0);
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            if a[i][j].abs() > big {
                (p, q, big) = (i, j, a[i][j].abs());
            }
        }
        if big < 1.0e-15 {
            break;
        }
        let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
        let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
        let t = if theta == 0.0 { 1.0 } else { t };
        let c = 1.0 / (t * t + 1.0).sqrt();
        let s = t * c;
        let mut r = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        r[p][p] = c;
        r[q][q] = c;
        r[p][q] = s;
        r[q][p] = -s;
        a = mul(&transpose(&r), &mul(&a, &r));
        v = mul(&v, &r);
    }
    (v, [a[0][0], a[1][1], a[2][2]])
}

// Quaternion of a rotation matrix acting on column vectors.
fn quat_of(r: &Mat3) -> Quat {
    let trace = r[0][0] + r[1][1] + r[2][2];
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [
            (r[2][1] - r[1][2]) / s,
            (r[0][2] - r[2][0]) / s,
            (r[1][0] - r[0][1]) / s,
            0.25 * s,
        ]
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1.0 + r[0][0] - r[1][1] - r[2][2]).sqrt() * 2.0;
        [
            0.25 * s,
            (r[0][1] + r[1][0]) / s,
            (r[0][2] + r[2][0]) / s,
            (r[2][1] - r[1][2]) / s,
        ]
    } else if r[1][1] > r[2][2] {
        let s = (1.0 + r[1][1] - r[0][0] - r[2][2]).sqrt() * 2.0;
        [
            (r[0][1] + r[1][0]) / s,
            0.25 * s,
            (r[1][2] + r[2][1]) / s,
            (r[0][2] - r[2][0]) / s,
        ]
    } else {
        let s = (1.0 + r[2][2] - r[0][0] - r[1][1]).sqrt() * 2.0;
        [
            (r[0][2] + r[2][0]) / s,
            (r[1][2] + r[2][1]) / s,
            0.25 * s,
            (r[1][0] - r[0][1]) / s,
        ]
    };
    normalize(q)
}

/// The translation, left rotation, scale and right rotation of a row major four by four matrix.
pub fn decompose(m: &[f64; 16]) -> ([f64; 3], Quat, [f64; 3], Quat) {
    let w = if m[15].abs() < 1.0e-12 { 1.0 } else { m[15] };
    let t = [m[3] / w, m[7] / w, m[11] / w];
    let a: Mat3 = [
        [m[0] / w, m[1] / w, m[2] / w],
        [m[4] / w, m[5] / w, m[6] / w],
        [m[8] / w, m[9] / w, m[10] / w],
    ];
    // The matrix is U times the scale times V transposed, U and V rotations.
    let (mut v, _) = eigen(mul(&transpose(&a), &a));
    if det(&v) < 0.0 {
        let c = column(&v, 2);
        set_column(&mut v, 2, [-c[0], -c[1], -c[2]]);
    }
    let av = mul(&a, &v);
    let mut s = [0.0; 3];
    let mut u = [[0.0; 3]; 3];
    let mut known = [false; 3];
    for j in 0..3 {
        let c = column(&av, j);
        s[j] = length(c);
        if s[j] > 1.0e-9 {
            set_column(&mut u, j, [c[0] / s[j], c[1] / s[j], c[2] / s[j]]);
            known[j] = true;
        }
    }
    // Columns for a zero scale complete the basis.
    for j in 0..3 {
        if known[j] {
            continue;
        }
        let others: Vec<[f64; 3]> = (0..3)
            .filter(|&k| k != j && known[k])
            .map(|k| column(&u, k))
            .collect();
        let pick = match others.as_slice() {
            [a, b] => cross(*a, *b),
            [a] => {
                let axis = if a[0].abs() < 0.9 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 1.0, 0.0]
                };
                cross(*a, axis)
            }
            _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]][j],
        };
        let n = length(pick).max(1.0e-12);
        set_column(&mut u, j, [pick[0] / n, pick[1] / n, pick[2] / n]);
        known[j] = true;
    }
    // A mirror goes into the scale so both rotations stay proper.
    if det(&u) < 0.0 {
        let k = (0..3).min_by(|&x, &y| s[x].total_cmp(&s[y])).unwrap_or(2);
        s[k] = -s[k];
        let c = column(&u, k);
        set_column(&mut u, k, [-c[0], -c[1], -c[2]]);
    }
    (t, quat_of(&u), s, quat_of(&transpose(&v)))
}

fn f3(v: [f64; 3]) -> MetaValue {
    MetaValue::Vector3(v[0] as f32, v[1] as f32, v[2] as f32)
}

fn f4(q: Quat) -> MetaValue {
    MetaValue::Quaternion(q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32)
}

fn float_list(v: &[f32]) -> Tag {
    Tag::List(v.iter().map(|f| Tag::Float(*f)).collect())
}

fn named(names: &[&str], t: Option<&Tag>) -> Option<usize> {
    let s = short(t?.as_str()?);
    names.iter().position(|n| *n == s)
}

impl<P> Entity<P> {
    /// Applies saved display or interaction data to the synched data clients draw.
    pub(crate) fn load_display(&mut self, tag: &Compound) {
        let name = self.kind.name;
        if short(name) == "interaction" {
            let w = num(tag, "width").unwrap_or(1.0) as f32;
            let h = num(tag, "height").unwrap_or(1.0) as f32;
            let response = tag
                .get("response")
                .and_then(Tag::as_i64)
                .is_some_and(|v| v != 0);
            self.meta.init(it::DATA_WIDTH_ID.index, MetaValue::Float(w));
            self.meta
                .init(it::DATA_HEIGHT_ID.index, MetaValue::Float(h));
            self.meta
                .init(it::DATA_RESPONSE_ID.index, MetaValue::Boolean(response));
            return;
        }
        if !is_display(name) {
            return;
        }
        let (t, l, s, r) = match tag.get("transformation") {
            Some(Tag::Compound(c)) => (
                vec3(c.get("translation"), [0.0; 3]),
                quat(c.get("left_rotation")),
                vec3(c.get("scale"), [1.0; 3]),
                quat(c.get("right_rotation")),
            ),
            Some(m) => match floats_of(m) {
                Some(v) if v.len() == 16 => {
                    let mut a = [0.0; 16];
                    a.copy_from_slice(&v);
                    decompose(&a)
                }
                _ => ([0.0; 3], IDENTITY, [1.0; 3], IDENTITY),
            },
            None => ([0.0; 3], IDENTITY, [1.0; 3], IDENTITY),
        };
        let int = |k: &str, def: i32| tag.get(k).and_then(Tag::as_i64).map_or(def, |v| v as i32);
        let flt = |k: &str, def: f64| num(tag, k).unwrap_or(def) as f32;
        let m = &mut self.meta;
        m.init(d::DATA_TRANSLATION_ID.index, f3(t));
        m.init(d::DATA_LEFT_ROTATION_ID.index, f4(l));
        m.init(d::DATA_SCALE_ID.index, f3(s));
        m.init(d::DATA_RIGHT_ROTATION_ID.index, f4(r));
        m.init(
            d::DATA_TRANSFORMATION_INTERPOLATION_DURATION_ID.index,
            MetaValue::Int(int("interpolation_duration", 0)),
        );
        let start = d::DATA_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS_ID.index;
        m.init(start, MetaValue::Int(int("start_interpolation", 0)));
        m.init(
            d::DATA_POS_ROT_INTERPOLATION_DURATION_ID.index,
            MetaValue::Int(int("teleport_duration", 0).clamp(0, 59)),
        );
        let billboard = named(&BILLBOARDS, tag.get("billboard")).unwrap_or(0);
        m.init(
            d::DATA_BILLBOARD_RENDER_CONSTRAINTS_ID.index,
            MetaValue::Byte(billboard as i8),
        );
        let bright = match tag.get("brightness") {
            Some(Tag::Compound(c)) => {
                let block = c
                    .get("block")
                    .and_then(Tag::as_i64)
                    .unwrap_or(0)
                    .clamp(0, 15) as i32;
                let sky = c.get("sky").and_then(Tag::as_i64).unwrap_or(0).clamp(0, 15) as i32;
                (block << 4) | (sky << 20)
            }
            _ => -1,
        };
        m.init(d::DATA_BRIGHTNESS_OVERRIDE_ID.index, MetaValue::Int(bright));
        m.init(
            d::DATA_VIEW_RANGE_ID.index,
            MetaValue::Float(flt("view_range", 1.0)),
        );
        m.init(
            d::DATA_SHADOW_RADIUS_ID.index,
            MetaValue::Float(flt("shadow_radius", 0.0)),
        );
        m.init(
            d::DATA_SHADOW_STRENGTH_ID.index,
            MetaValue::Float(flt("shadow_strength", 1.0)),
        );
        m.init(d::DATA_WIDTH_ID.index, MetaValue::Float(flt("width", 0.0)));
        m.init(
            d::DATA_HEIGHT_ID.index,
            MetaValue::Float(flt("height", 0.0)),
        );
        m.init(
            d::DATA_GLOW_COLOR_OVERRIDE_ID.index,
            MetaValue::Int(int("glow_color_override", -1)),
        );
        match short(name) {
            "block_display" => {
                let state = tag
                    .get("block_state")
                    .and_then(crate::falling::state_from_tag)
                    .unwrap_or(0);
                m.init(
                    bd::DATA_BLOCK_STATE_ID.index,
                    MetaValue::BlockState(state as i32),
                );
            }
            "item_display" => {
                let item = tag
                    .get("item")
                    .and_then(Tag::as_compound)
                    .and_then(item_from_nbt)
                    .unwrap_or_else(ItemStack::empty);
                m.init(id::DATA_ITEM_STACK_ID.index, MetaValue::ItemStack(item));
                let ctx = named(&CONTEXTS, tag.get("item_display")).unwrap_or(0);
                m.init(id::DATA_ITEM_DISPLAY_ID.index, MetaValue::Byte(ctx as i8));
            }
            _ => {
                let text = tag
                    .get("text")
                    .map(text_from_tag)
                    .unwrap_or_else(|| Component::text(""));
                m.init(td::DATA_TEXT_ID.index, MetaValue::Component(text));
                m.init(
                    td::DATA_LINE_WIDTH_ID.index,
                    MetaValue::Int(int("line_width", 200)),
                );
                m.init(
                    td::DATA_BACKGROUND_COLOR_ID.index,
                    MetaValue::Int(int("background", DEFAULT_BACKGROUND)),
                );
                m.init(
                    td::DATA_TEXT_OPACITY_ID.index,
                    MetaValue::Byte(int("text_opacity", -1) as i8),
                );
                let on = |k: &str| tag.get(k).and_then(Tag::as_i64).is_some_and(|v| v != 0);
                let mut flags = 0;
                for (k, bit) in [
                    ("shadow", SHADOW),
                    ("see_through", SEE_THROUGH),
                    ("default_background", DEFAULT_BG),
                ] {
                    if on(k) {
                        flags |= bit;
                    }
                }
                match tag.get("alignment").and_then(Tag::as_str) {
                    Some("left") => flags |= ALIGN_LEFT,
                    Some("right") => flags |= ALIGN_RIGHT,
                    _ => {}
                }
                m.init(td::DATA_STYLE_FLAGS_ID.index, MetaValue::Byte(flags));
            }
        }
    }

    /// Writes display or interaction data from the synched data, like vanilla.
    pub(crate) fn save_display(&self, tag: &mut Compound) {
        let name = self.kind.name;
        let m = &self.meta;
        let float = |i: u8, def: f32| match m.get(i) {
            Some(MetaValue::Float(f)) => *f,
            _ => def,
        };
        let int = |i: u8, def: i32| match m.get(i) {
            Some(MetaValue::Int(v)) => *v,
            _ => def,
        };
        let byte = |i: u8, def: i8| match m.get(i) {
            Some(MetaValue::Byte(v)) => *v,
            _ => def,
        };
        if short(name) == "interaction" {
            tag.insert(
                "width".into(),
                Tag::Float(float(it::DATA_WIDTH_ID.index, 1.0)),
            );
            tag.insert(
                "height".into(),
                Tag::Float(float(it::DATA_HEIGHT_ID.index, 1.0)),
            );
            let response = matches!(
                m.get(it::DATA_RESPONSE_ID.index),
                Some(MetaValue::Boolean(true))
            );
            tag.insert("response".into(), Tag::from(response));
            return;
        }
        if !is_display(name) {
            return;
        }
        let v3 = |i: u8, def: [f32; 3]| match m.get(i) {
            Some(MetaValue::Vector3(x, y, z)) => [*x, *y, *z],
            _ => def,
        };
        let q4 = |i: u8| match m.get(i) {
            Some(MetaValue::Quaternion(x, y, z, w)) => [*x, *y, *z, *w],
            _ => [0.0, 0.0, 0.0, 1.0],
        };
        let mut tr = Compound::new();
        tr.insert(
            "left_rotation".into(),
            float_list(&q4(d::DATA_LEFT_ROTATION_ID.index)),
        );
        tr.insert(
            "right_rotation".into(),
            float_list(&q4(d::DATA_RIGHT_ROTATION_ID.index)),
        );
        tr.insert(
            "scale".into(),
            float_list(&v3(d::DATA_SCALE_ID.index, [1.0; 3])),
        );
        tr.insert(
            "translation".into(),
            float_list(&v3(d::DATA_TRANSLATION_ID.index, [0.0; 3])),
        );
        tag.insert("transformation".into(), Tag::Compound(tr));
        let billboard = byte(d::DATA_BILLBOARD_RENDER_CONSTRAINTS_ID.index, 0);
        tag.insert(
            "billboard".into(),
            Tag::from(
                BILLBOARDS
                    .get(billboard as usize)
                    .copied()
                    .unwrap_or("fixed"),
            ),
        );
        tag.insert(
            "interpolation_duration".into(),
            Tag::Int(int(
                d::DATA_TRANSFORMATION_INTERPOLATION_DURATION_ID.index,
                0,
            )),
        );
        tag.insert(
            "teleport_duration".into(),
            Tag::Int(int(d::DATA_POS_ROT_INTERPOLATION_DURATION_ID.index, 0)),
        );
        for (k, i, def) in [
            ("view_range", d::DATA_VIEW_RANGE_ID.index, 1.0),
            ("shadow_radius", d::DATA_SHADOW_RADIUS_ID.index, 0.0),
            ("shadow_strength", d::DATA_SHADOW_STRENGTH_ID.index, 1.0),
            ("width", d::DATA_WIDTH_ID.index, 0.0),
            ("height", d::DATA_HEIGHT_ID.index, 0.0),
        ] {
            tag.insert(k.into(), Tag::Float(float(i, def)));
        }
        tag.insert(
            "glow_color_override".into(),
            Tag::Int(int(d::DATA_GLOW_COLOR_OVERRIDE_ID.index, -1)),
        );
        let bright = int(d::DATA_BRIGHTNESS_OVERRIDE_ID.index, -1);
        if bright != -1 {
            let mut b = Compound::new();
            b.insert("block".into(), Tag::Int((bright >> 4) & 15));
            b.insert("sky".into(), Tag::Int((bright >> 20) & 15));
            tag.insert("brightness".into(), Tag::Compound(b));
        }
        match short(name) {
            "block_display" => {
                let state = match m.get(bd::DATA_BLOCK_STATE_ID.index) {
                    Some(MetaValue::BlockState(s)) => *s as u32,
                    _ => 0,
                };
                tag.insert("block_state".into(), crate::falling::state_tag(state));
            }
            "item_display" => {
                if let Some(MetaValue::ItemStack(s)) = m.get(id::DATA_ITEM_STACK_ID.index)
                    && !s.is_empty()
                {
                    tag.insert("item".into(), Tag::Compound(item_to_nbt(s)));
                }
                let ctx = byte(id::DATA_ITEM_DISPLAY_ID.index, 0);
                tag.insert(
                    "item_display".into(),
                    Tag::from(CONTEXTS.get(ctx as usize).copied().unwrap_or("none")),
                );
            }
            _ => {
                let text = match m.get(td::DATA_TEXT_ID.index) {
                    Some(MetaValue::Component(c)) => c.to_nbt(),
                    _ => Tag::from(""),
                };
                tag.insert("text".into(), text);
                tag.insert(
                    "line_width".into(),
                    Tag::Int(int(td::DATA_LINE_WIDTH_ID.index, 200)),
                );
                tag.insert(
                    "background".into(),
                    Tag::Int(int(td::DATA_BACKGROUND_COLOR_ID.index, DEFAULT_BACKGROUND)),
                );
                tag.insert(
                    "text_opacity".into(),
                    Tag::Byte(byte(td::DATA_TEXT_OPACITY_ID.index, -1)),
                );
                let flags = byte(td::DATA_STYLE_FLAGS_ID.index, 0);
                for (k, bit) in [
                    ("shadow", SHADOW),
                    ("see_through", SEE_THROUGH),
                    ("default_background", DEFAULT_BG),
                ] {
                    tag.insert(k.into(), Tag::from(flags & bit != 0));
                }
                let align = if flags & ALIGN_LEFT != 0 {
                    "left"
                } else if flags & ALIGN_RIGHT != 0 {
                    "right"
                } else {
                    "center"
                };
                tag.insert("alignment".into(), Tag::from(align));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rot(q: Quat) -> Mat3 {
        let [x, y, z, w] = q;
        [
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y - z * w),
                2.0 * (x * z + y * w),
            ],
            [
                2.0 * (x * y + z * w),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z - x * w),
            ],
            [
                2.0 * (x * z - y * w),
                2.0 * (y * z + x * w),
                1.0 - 2.0 * (x * x + y * y),
            ],
        ]
    }

    fn compose(t: [f64; 3], l: Quat, s: [f64; 3], r: Quat) -> [f64; 16] {
        let sm = [[s[0], 0.0, 0.0], [0.0, s[1], 0.0], [0.0, 0.0, s[2]]];
        let a = mul(&rot(l), &mul(&sm, &rot(r)));
        [
            a[0][0], a[0][1], a[0][2], t[0], a[1][0], a[1][1], a[1][2], t[1], a[2][0], a[2][1],
            a[2][2], t[2], 0.0, 0.0, 0.0, 1.0,
        ]
    }

    #[test]
    fn matrices_decompose_into_parts_that_compose_back() {
        let l = normalize([0.2, 0.7, -0.1, 0.6]);
        let r = normalize([-0.4, 0.1, 0.3, 0.8]);
        for s in [
            [2.0, 0.5, 1.5],
            [1.0, 1.0, 1.0],
            [3.0, 0.0, 1.0],
            [-1.0, 2.0, 2.0],
        ] {
            let m = compose([1.0, -2.0, 0.5], l, s, r);
            let (t, l2, s2, r2) = decompose(&m);
            let back = compose(t, l2, s2, r2);
            for (a, b) in m.iter().zip(back.iter()) {
                assert!((a - b).abs() < 1.0e-6, "{m:?} came back as {back:?}");
            }
        }
    }

    #[test]
    fn text_display_roundtrips_through_synched_data() {
        let mut tag = Compound::new();
        tag.insert("id".into(), Tag::from("minecraft:text_display"));
        tag.insert(
            "Pos".into(),
            Tag::List(vec![Tag::Double(0.0), Tag::Double(64.0), Tag::Double(0.0)]),
        );
        tag.insert("text".into(), Tag::from("hi"));
        tag.insert("billboard".into(), Tag::from("center"));
        tag.insert("alignment".into(), Tag::from("left"));
        tag.insert("see_through".into(), Tag::from(true));
        let mut tr = Compound::new();
        tr.insert("scale".into(), float_list(&[2.0, 2.0, 2.0]));
        tag.insert("transformation".into(), Tag::Compound(tr));
        let e = crate::nbt::entity_from_tag(&tag, 1).unwrap();
        assert_eq!(
            e.meta.get(td::DATA_STYLE_FLAGS_ID.index),
            Some(&MetaValue::Byte(SEE_THROUGH | ALIGN_LEFT))
        );
        assert_eq!(
            e.meta.get(d::DATA_SCALE_ID.index),
            Some(&MetaValue::Vector3(2.0, 2.0, 2.0))
        );
        let out = crate::nbt::entity_to_nbt(&e).unwrap();
        assert_eq!(out.get("billboard"), Some(&Tag::from("center")));
        assert_eq!(out.get("alignment"), Some(&Tag::from("left")));
        assert_eq!(out.get("text"), Some(&Tag::from("hi")));
    }
}
