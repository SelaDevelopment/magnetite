// Java compatible numeric helpers.

pub fn floor_i32(v: f64) -> i32 {
    v.floor() as i32
}

pub fn floor_f32(v: f32) -> i32 {
    v.floor() as i32
}

// Java Math.max for floats, NaN wins and negative zero is smaller.
pub fn jmax(a: f32, b: f32) -> f32 {
    if a.is_nan() {
        return a;
    }
    if a == 0.0 && b == 0.0 && a.is_sign_negative() {
        return b;
    }
    if a >= b { a } else { b }
}

// Java Math.max for doubles.
pub fn jmax_f64(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        return a;
    }
    if a == 0.0 && b == 0.0 && a.is_sign_negative() {
        return b;
    }
    if a >= b { a } else { b }
}

// Java Math.min for floats.
pub fn jmin(a: f32, b: f32) -> f32 {
    if a.is_nan() {
        return a;
    }
    if a == 0.0 && b == 0.0 && b.is_sign_negative() {
        return b;
    }
    if a <= b { a } else { b }
}

pub fn jmin_f64(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        return a;
    }
    if a == 0.0 && b == 0.0 && b.is_sign_negative() {
        return b;
    }
    if a <= b { a } else { b }
}

// Java Math.signum for floats.
pub fn signum(x: f32) -> f32 {
    if x == 0.0 || x.is_nan() {
        x
    } else {
        1.0f32.copysign(x)
    }
}

// Java Math.round for floats, as a float.
pub fn round_f32(x: f32) -> f32 {
    if x.is_nan() {
        return 0.0;
    }
    let r = (x as f64 + 0.5).floor();
    (r.clamp(i32::MIN as f64, i32::MAX as f64) as i32) as f32
}

pub fn lerp(alpha: f32, p0: f32, p1: f32) -> f32 {
    p0 + alpha * (p1 - p0)
}

pub fn lerp64(alpha: f64, p0: f64, p1: f64) -> f64 {
    p0 + alpha * (p1 - p0)
}

pub fn lerp2(a1: f32, a2: f32, x00: f32, x10: f32, x01: f32, x11: f32) -> f32 {
    lerp(a2, lerp(a1, x00, x10), lerp(a1, x01, x11))
}

#[allow(clippy::too_many_arguments)]
pub fn lerp3(
    a1: f32,
    a2: f32,
    a3: f32,
    x000: f32,
    x100: f32,
    x010: f32,
    x110: f32,
    x001: f32,
    x101: f32,
    x011: f32,
    x111: f32,
) -> f32 {
    lerp(
        a3,
        lerp2(a1, a2, x000, x100, x010, x110),
        lerp2(a1, a2, x001, x101, x011, x111),
    )
}

pub fn smoothstep(x: f32) -> f32 {
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}

// The clamp follows Java NaN handling through jmin.
pub fn clamp_f32(v: f32, min: f32, max: f32) -> f32 {
    if v < min { min } else { jmin(v, max) }
}

// Java Math.clamp for floats, which differs from the old clamp on signed zeros.
pub fn jclamp(v: f32, min: f32, max: f32) -> f32 {
    jmin(max, jmax(v, min))
}

// Java Math.clamp for doubles.
pub fn jclamp_f64(v: f64, min: f64, max: f64) -> f64 {
    jmin_f64(max, jmax_f64(v, min))
}

const SIN_SCALE: f64 = 10430.378350470453;

fn sin_table() -> &'static [f32] {
    static T: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut t: Vec<f32> = (0..65536)
            .map(|i| (i as f64 / SIN_SCALE).sin() as f32)
            .collect();
        t[0] = 0.0;
        t[16384] = 1.0;
        t[32768] = 0.0;
        t[49152] = -1.0;
        t
    })
}

// Vanilla table sine, rounded to the nearest entry and odd around zero.
pub fn mth_sin(i: f64) -> f32 {
    if i >= 0.0 {
        sin_table()[((i * SIN_SCALE + 0.5) as i64 & 65535) as usize]
    } else {
        -sin_table()[((-i * SIN_SCALE + 0.5) as i64 & 65535) as usize]
    }
}

// Vanilla table cosine, rounded to the nearest entry and even around zero.
pub fn mth_cos(i: f64) -> f32 {
    let a = if i >= 0.0 { i } else { -i };
    sin_table()[((a * SIN_SCALE + 16384.0 + 0.5) as i64 & 65535) as usize]
}

pub fn floor_div(a: i32, b: i32) -> i32 {
    let q = a.wrapping_div(b);
    if (a % b != 0) && ((a < 0) != (b < 0)) {
        q - 1
    } else {
        q
    }
}

pub fn floor_mod(a: i32, b: i32) -> i32 {
    a.wrapping_sub(floor_div(a, b).wrapping_mul(b))
}

pub fn inverse_lerp64(v: f64, min: f64, max: f64) -> f64 {
    (v - min) / (max - min)
}

pub fn clamped_lerp64(f: f64, min: f64, max: f64) -> f64 {
    if f < 0.0 {
        min
    } else if f > 1.0 {
        max
    } else {
        lerp64(f, min, max)
    }
}

pub fn clamped_map64(v: f64, from_min: f64, from_max: f64, to_min: f64, to_max: f64) -> f64 {
    clamped_lerp64(inverse_lerp64(v, from_min, from_max), to_min, to_max)
}

pub fn clamped_map32(v: f32, from_min: f32, from_max: f32, to_min: f32, to_max: f32) -> f32 {
    let f = (v - from_min) / (from_max - from_min);
    if f < 0.0 {
        to_min
    } else if f > 1.0 {
        to_max
    } else {
        to_min + f * (to_max - to_min)
    }
}

pub fn map64(v: f64, from_min: f64, from_max: f64, to_min: f64, to_max: f64) -> f64 {
    lerp64(inverse_lerp64(v, from_min, from_max), to_min, to_max)
}

pub fn quantize(v: f64, resolution: i32) -> i32 {
    floor_i32(v / resolution as f64).wrapping_mul(resolution)
}

// Java String.hashCode.
pub fn string_hash(s: &str) -> i32 {
    let mut h: i32 = 0;
    for u in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(u as i32);
    }
    h
}

pub fn f32_of(v: f64) -> f32 {
    v as f32
}
