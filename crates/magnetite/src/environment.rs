// Sky light level and sun angle of a world, like the vanilla environment attribute system.

use magnetite_entity::mth;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

const SKY_LIGHT: &str = "minecraft:gameplay/sky_light_level";
const SUN_ANGLE: &str = "minecraft:visual/sun_angle";

/// Sky light lost to time and weather, like Level.skyDarken. Rain and thunder if weather exists.
pub(crate) fn sky_darken(dim: u8, day_time: i64, rain_level: f32, thunder_level: f32) -> i32 {
    let t = tracks(dim);
    let mut v = t.sky_base;
    for track in &t.sky {
        v = track.apply(v, day_time);
    }
    // Thunder is weighed by the rain and the rest of the rain blends apart, like weather layers.
    let thunder = thunder_level * rain_level;
    let rain = rain_level - thunder;
    if rain > 0.0 {
        v = lerp(rain, v, lerp(0.3125, v, 4.0));
    }
    if thunder > 0.0 {
        v = lerp(thunder, v, lerp(0.527_343_75, v, 4.0));
    }
    (15.0 - v.clamp(0.0, 15.0)) as i32
}

/// The sun angle in radians, zero at noon, like the vanilla sun_angle attribute.
pub(crate) fn sun_angle(dim: u8, day_time: i64) -> f32 {
    let t = tracks(dim);
    let mut v = t.sun_base;
    for track in &t.sun {
        v = track.apply(v, day_time);
    }
    v * mth::DEG_TO_RAD
}

fn lerp(a: f32, from: f32, to: f32) -> f32 {
    from + a * (to - from)
}

struct DimTracks {
    sky_base: f32,
    sky: Vec<Track>,
    sun_base: f32,
    sun: Vec<Track>,
}

// The tracks of one dimension type, read once.
fn tracks(dim: u8) -> Arc<DimTracks> {
    static CACHE: OnceLock<parking_lot::RwLock<HashMap<&'static str, Arc<DimTracks>>>> =
        OnceLock::new();
    let ty = magnetite_data::dims::type_of(dim);
    let cache = CACHE.get_or_init(Default::default);
    if let Some(t) = cache.read().get(ty.key) {
        return t.clone();
    }
    let mut names = Vec::new();
    crate::spawning::rules::timelines(&ty.json["timelines"], &mut names, 0);
    let timelines: Vec<Value> = names
        .iter()
        .filter_map(|n| {
            let path = n.strip_prefix("minecraft:").unwrap_or(n);
            magnetite_data::files::data_json(&format!("timeline/{path}.json"))
        })
        .collect();
    let of = |attr: &str| -> Vec<Track> {
        timelines
            .iter()
            .filter_map(|t| Track::parse(&t["tracks"][attr], t["period_ticks"].as_i64()))
            .collect()
    };
    let base = |attr: &str, default: f32| {
        ty.json["attributes"][attr]
            .as_f64()
            .map_or(default, |v| v as f32)
    };
    let t = Arc::new(DimTracks {
        sky_base: base(SKY_LIGHT, 15.0),
        sky: of(SKY_LIGHT),
        sun_base: base(SUN_ANGLE, 0.0),
        sun: of(SUN_ANGLE),
    });
    cache.write().insert(ty.key, t.clone());
    t
}

#[derive(Clone, Copy)]
enum Modifier {
    Override,
    Add,
    Subtract,
    Multiply,
    Minimum,
    Maximum,
}

// One float track of a timeline, sampled like KeyframeTrackSampler.
struct Track {
    period: Option<i64>,
    // From ticks, from value, to ticks, to value.
    segments: Vec<(i64, f32, i64, f32)>,
    ease: Ease,
    modifier: Modifier,
}

impl Track {
    fn parse(json: &Value, period: Option<i64>) -> Option<Track> {
        let keys: Vec<(i64, f32)> = json["keyframes"]
            .as_array()?
            .iter()
            .filter_map(|k| Some((k["ticks"].as_i64()?, k["value"].as_f64()? as f32)))
            .collect();
        let modifier = match json["modifier"].as_str().unwrap_or("override") {
            "override" => Modifier::Override,
            "add" => Modifier::Add,
            "subtract" => Modifier::Subtract,
            "multiply" => Modifier::Multiply,
            "minimum" => Modifier::Minimum,
            "maximum" => Modifier::Maximum,
            // Other modifiers take arguments that are not plain floats.
            _ => return None,
        };
        let (first, last) = (*keys.first()?, *keys.last()?);
        let period = period.filter(|p| *p > 0);
        let mut segments = Vec::new();
        if keys.len() == 1 {
            segments.push((0, first.1, 0, first.1));
        } else {
            if let Some(p) = period {
                segments.push((last.0 - p, last.1, first.0, first.1));
            }
            segments.extend(keys.windows(2).map(|w| (w[0].0, w[0].1, w[1].0, w[1].1)));
            if let Some(p) = period {
                segments.push((last.0, last.1, first.0 + p, first.1));
            }
        }
        let ease = if keys.len() == 1 {
            Ease::Constant
        } else {
            Ease::parse(&json["ease"])
        };
        Some(Track {
            period,
            segments,
            ease,
            modifier,
        })
    }

    fn sample(&self, ticks: i64) -> f32 {
        let t = self.period.map_or(ticks, |p| ticks.rem_euclid(p));
        let Some(&(from, a, to, b)) = self
            .segments
            .iter()
            .find(|s| t < s.2)
            .or_else(|| self.segments.last())
        else {
            return 0.0;
        };
        if t <= from {
            return a;
        }
        if t >= to {
            return b;
        }
        let alpha = (t - from) as f32 / (to - from) as f32;
        lerp(self.ease.apply(alpha), a, b)
    }

    fn apply(&self, base: f32, ticks: i64) -> f32 {
        let v = self.sample(ticks);
        match self.modifier {
            Modifier::Override => v,
            Modifier::Add => base + v,
            Modifier::Subtract => base - v,
            Modifier::Multiply => base * v,
            Modifier::Minimum => base.min(v),
            Modifier::Maximum => base.max(v),
        }
    }
}

// The vanilla easing types.
#[derive(Clone, Copy)]
enum Ease {
    Constant,
    Linear,
    Simple(fn(f32) -> f32),
    Bezier([f32; 4]),
}

impl Ease {
    fn parse(json: &Value) -> Ease {
        if let Some(c) = json["cubic_bezier"].as_array() {
            let v: Vec<f32> = c
                .iter()
                .filter_map(|x| x.as_f64().map(|x| x as f32))
                .collect();
            if let [x1, y1, x2, y2] = v[..] {
                return Ease::Bezier([x1, y1, x2, y2]);
            }
        }
        match json.as_str().unwrap_or("linear") {
            "constant" => Ease::Constant,
            name => ease::by_name(name).map_or(Ease::Linear, Ease::Simple),
        }
    }

    fn apply(self, x: f32) -> f32 {
        match self {
            Ease::Constant => 0.0,
            Ease::Linear => x,
            Ease::Simple(f) => f(x),
            Ease::Bezier([x1, y1, x2, y2]) => {
                let xc = curve(x1, x2);
                let yc = curve(y1, y2);
                sample(yc, solve_t(xc, x))
            }
        }
    }
}

// Cubic curve coefficients through zero and one from two control values.
fn curve(v1: f32, v2: f32) -> [f32; 3] {
    [3.0 * v1 - 3.0 * v2 + 1.0, -6.0 * v1 + 3.0 * v2, 3.0 * v1]
}

fn sample(c: [f32; 3], t: f32) -> f32 {
    ((c[0] * t + c[1]) * t + c[2]) * t
}

fn gradient(c: [f32; 3], t: f32) -> f32 {
    (3.0 * c[0] * t + 2.0 * c[1]) * t + c[2]
}

// Newton steps first, then bisection, like the vanilla bezier easing.
fn solve_t(c: [f32; 3], x: f32) -> f32 {
    let mut t = x;
    for _ in 0..4 {
        let error = sample(c, t) - x;
        if error.abs() < 1.0e-5 {
            return t;
        }
        let g = gradient(c, t);
        if g < 1.0e-5 {
            break;
        }
        t -= (error / g).clamp(-0.25, 0.25);
    }
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    // Bisection reaches float precision long before the cap.
    for _ in 0..64 {
        if t0 >= t1 {
            break;
        }
        let error = sample(c, t) - x;
        if error.abs() < 1.0e-5 {
            return t;
        }
        if error < 0.0 {
            t0 = t;
        } else {
            t1 = t;
        }
        t = (t1 + t0) / 2.0;
    }
    t
}

// The named easing curves of vanilla Ease.
mod ease {
    use magnetite_entity::mth;

    fn sq(x: f32) -> f32 {
        x * x
    }

    fn cube(x: f32) -> f32 {
        x * x * x
    }

    fn out_bounce(x: f32) -> f32 {
        if x < 0.363_636_37 {
            7.5625 * sq(x)
        } else if x < 0.727_272_75 {
            7.5625 * sq(x - 0.545_454_56) + 0.75
        } else if f64::from(x) < 0.909_090_909_090_909_1 {
            7.5625 * sq(x - 0.818_181_8) + 0.9375
        } else {
            7.5625 * sq(x - 0.954_545_44) + 0.984_375
        }
    }

    fn pow2(e: f64) -> f64 {
        2f64.powf(e)
    }

    pub(super) fn by_name(name: &str) -> Option<fn(f32) -> f32> {
        let f: fn(f32) -> f32 = match name {
            "in_back" => |x| sq(x) * (2.701_58 * x - 1.701_58),
            "in_bounce" => |x| 1.0 - out_bounce(1.0 - x),
            "in_circ" => |x| -(1.0 - x * x).sqrt() + 1.0,
            "in_cubic" => cube,
            "in_elastic" => |x| match x {
                0.0 => 0.0,
                1.0 => 1.0,
                _ => {
                    let x = f64::from(x);
                    (-pow2(10.0 * x - 10.0) * ((x * 10.0 - 10.75) * 2.094_395_160_675_049).sin())
                        as f32
                }
            },
            "in_expo" => |x| {
                if x == 0.0 {
                    0.0
                } else {
                    pow2(10.0 * f64::from(x) - 10.0) as f32
                }
            },
            "in_quad" => sq,
            "in_quart" => |x| sq(sq(x)),
            "in_quint" => |x| sq(sq(x)) * x,
            "in_sine" => |x| 1.0 - mth::cos(f64::from(x * 1.570_796_4)),
            "in_out_back" => |x| {
                if x < 0.5 {
                    4.0 * x * x * (7.189_819 * x - 2.594_909_4) / 2.0
                } else {
                    let dt = 2.0 * x - 2.0;
                    (dt * dt * (3.594_909_4 * dt + 2.594_909_4) + 2.0) / 2.0
                }
            },
            "in_out_bounce" => |x| {
                if x < 0.5 {
                    (1.0 - out_bounce(1.0 - 2.0 * x)) / 2.0
                } else {
                    (1.0 + out_bounce(2.0 * x - 1.0)) / 2.0
                }
            },
            "in_out_circ" => |x| {
                let x = f64::from(x);
                if x < 0.5 {
                    ((1.0 - (1.0 - (2.0 * x).powi(2)).sqrt()) / 2.0) as f32
                } else {
                    (((1.0 - (-2.0 * x + 2.0).powi(2)).sqrt() + 1.0) / 2.0) as f32
                }
            },
            "in_out_cubic" => |x| {
                if x < 0.5 {
                    4.0 * cube(x)
                } else {
                    (1.0 - (-2.0 * f64::from(x) + 2.0).powi(3) / 2.0) as f32
                }
            },
            "in_out_elastic" => |x| match x {
                0.0 => 0.0,
                1.0 => 1.0,
                _ => {
                    let xd = f64::from(x);
                    let s = ((20.0 * xd - 11.125) * 1.396_263_480_186_462_4).sin();
                    if x < 0.5 {
                        (-(pow2(20.0 * xd - 10.0) * s) / 2.0) as f32
                    } else {
                        (pow2(-20.0 * xd + 10.0) * s / 2.0 + 1.0) as f32
                    }
                }
            },
            "in_out_expo" => |x| {
                let xd = f64::from(x);
                if x < 0.5 {
                    if x == 0.0 {
                        0.0
                    } else {
                        (pow2(20.0 * xd - 10.0) / 2.0) as f32
                    }
                } else if x == 1.0 {
                    1.0
                } else {
                    ((2.0 - pow2(-20.0 * xd + 10.0)) / 2.0) as f32
                }
            },
            "in_out_quad" => |x| {
                if x < 0.5 {
                    2.0 * sq(x)
                } else {
                    (1.0 - (-2.0 * f64::from(x) + 2.0).powi(2) / 2.0) as f32
                }
            },
            "in_out_quart" => |x| {
                if x < 0.5 {
                    8.0 * sq(sq(x))
                } else {
                    (1.0 - (-2.0 * f64::from(x) + 2.0).powi(4) / 2.0) as f32
                }
            },
            "in_out_quint" => |x| {
                if x < 0.5 {
                    16.0 * x * x * x * x * x
                } else {
                    (1.0 - (-2.0 * f64::from(x) + 2.0).powi(5) / 2.0) as f32
                }
            },
            "in_out_sine" => |x| -(mth::cos(f64::from(std::f32::consts::PI * x)) - 1.0) / 2.0,
            "out_back" => |x| 1.0 + 2.701_58 * cube(x - 1.0) + 1.701_58 * sq(x - 1.0),
            "out_bounce" => out_bounce,
            "out_circ" => |x| (1.0 - sq(x - 1.0)).sqrt(),
            "out_cubic" => |x| 1.0 - cube(1.0 - x),
            "out_elastic" => |x| match x {
                0.0 => 0.0,
                1.0 => 1.0,
                _ => {
                    let x = f64::from(x);
                    (pow2(-10.0 * x) * ((x * 10.0 - 0.75) * 2.094_395_160_675_049).sin() + 1.0)
                        as f32
                }
            },
            "out_expo" => |x| {
                if x == 1.0 {
                    1.0
                } else {
                    1.0 - pow2(-10.0 * f64::from(x)) as f32
                }
            },
            "out_quad" => |x| 1.0 - sq(1.0 - x),
            "out_quart" => |x| 1.0 - sq(sq(1.0 - x)),
            "out_quint" => |x| 1.0 - (1.0 - f64::from(x)).powi(5) as f32,
            "out_sine" => |x| mth::sin(f64::from(x * 1.570_796_4)),
            _ => return None,
        };
        Some(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overworld_darkens_at_night_and_in_storms_like_vanilla() {
        // Noon is full daylight, midnight drops the level to four.
        assert_eq!(sky_darken(0, 6000, 0.0, 0.0), 0);
        assert_eq!(sky_darken(0, 18000, 0.0, 0.0), 11);
        // Rain blends toward four by 0.3125, thunder by 0.52734375.
        assert_eq!(sky_darken(0, 6000, 1.0, 0.0), 3);
        assert_eq!(sky_darken(0, 6000, 1.0, 1.0), 5);
        // Levels on their way blend part of it, thunder counts only with rain.
        assert_eq!(sky_darken(0, 6000, 0.5, 0.0), 1);
        assert_eq!(sky_darken(0, 6000, 0.0, 1.0), 0);
        assert_eq!(sky_darken(0, 6000, 1.0, 0.5), 4);
        // Days repeat and a large clock wraps.
        assert_eq!(sky_darken(0, 24000 * 50 + 18000, 0.0, 0.0), 11);
        // Halfway through dusk the level is between the two.
        let dusk = sky_darken(0, 12768, 0.0, 0.0);
        assert!((1..11).contains(&dusk), "{dusk}");
    }

    #[test]
    fn the_nether_keeps_its_fixed_sky_level() {
        assert_eq!(sky_darken(1, 6000, 0.0, 0.0), 11);
        assert_eq!(sky_darken(1, 18000, 0.0, 0.0), 11);
    }

    #[test]
    fn the_sun_angle_follows_the_day_curve() {
        // Zero at noon, half a turn at midnight, a quarter turn near sunset.
        assert!(sun_angle(0, 6000).abs() < 1.0e-4);
        let midnight = sun_angle(0, 18000);
        assert!(
            (midnight - std::f32::consts::PI).abs() < 1.0e-3,
            "{midnight}"
        );
        let sunset = sun_angle(0, 12000);
        assert!(
            sunset > 0.5 && sunset < std::f32::consts::FRAC_PI_2,
            "{sunset}"
        );
    }

    #[test]
    fn named_easings_start_at_zero_and_end_at_one() {
        for name in [
            "in_back",
            "in_bounce",
            "in_circ",
            "in_cubic",
            "in_elastic",
            "in_expo",
            "in_quad",
            "in_quart",
            "in_quint",
            "in_sine",
            "in_out_back",
            "in_out_bounce",
            "in_out_circ",
            "in_out_cubic",
            "in_out_elastic",
            "in_out_expo",
            "in_out_quad",
            "in_out_quart",
            "in_out_quint",
            "in_out_sine",
            "out_back",
            "out_bounce",
            "out_circ",
            "out_cubic",
            "out_elastic",
            "out_expo",
            "out_quad",
            "out_quart",
            "out_quint",
            "out_sine",
        ] {
            let f = ease::by_name(name).expect(name);
            assert!(f(0.0).abs() < 1.0e-3, "{name} at zero");
            assert!((f(1.0) - 1.0).abs() < 1.0e-3, "{name} at one");
        }
    }
}
