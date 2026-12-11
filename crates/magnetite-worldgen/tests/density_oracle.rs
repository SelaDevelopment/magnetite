mod common;
use common::*;
use magnetite_worldgen::density::{DensityVolume, SamplerContext};
use magnetite_worldgen::settings::NoiseGeneratorSettings;
use magnetite_worldgen::state::RandomState;
use std::collections::HashMap;

fn points() -> Vec<(i32, i32, i32)> {
    (0..24i64)
        .map(|i| {
            (
                (((i * 7919 + 13) % 4001) - 2000) as i32,
                (((i * 104729 + 5) % 384) - 64) as i32,
                (((i * 15485863 + 7) % 4001) - 2000) as i32,
            )
        })
        .collect()
}

#[test]
fn density_functions_match_vanilla() {
    let Some(text) = read_oracle("density.txt") else {
        return;
    };
    let mut states: HashMap<(String, i64), RandomState> = HashMap::new();
    let mut checked = 0usize;
    let mut failures: Vec<String> = Vec::new();
    for line in text.lines() {
        let t: Vec<&str> = line.split(' ').collect();
        let seed: i64 = t[2].parse().unwrap();
        let st = states.entry((t[1].to_owned(), seed)).or_insert_with(|| {
            RandomState::new(seed, NoiseGeneratorSettings::load(t[1]).unwrap()).unwrap()
        });
        let key = t[3];
        let s = st.sampler_for(key).unwrap();
        let mut bad = None;
        match t[0] {
            "df_point" => {
                let mut ctx = SamplerContext::uncached();
                let v = s.sample_value(
                    &mut ctx,
                    t[4].parse().unwrap(),
                    t[5].parse().unwrap(),
                    t[6].parse().unwrap(),
                );
                if v.to_bits() != float_bits(t[7]).to_bits()
                    && !(v.is_nan() && float_bits(t[7]).is_nan())
                {
                    bad = Some(format!("got {v} want {}", float_bits(t[7])));
                }
            }
            "df_vol" => {
                let n: Vec<i32> = t[5..14].iter().map(|v| v.parse().unwrap()).collect();
                let vol = DensityVolume::new(n[0], n[1], n[2], n[3], n[4], n[5], n[6], n[7], n[8]);
                let mut ctx = if t[4] == "cached" {
                    SamplerContext::with_caches()
                } else {
                    SamplerContext::uncached()
                };
                let mut buf = vec![0.0f32; vol.size()];
                s.sample_volume(&mut ctx, &mut buf, &vol);
                for (i, v) in buf.iter().enumerate() {
                    let w = float_bits(t[15 + i]);
                    if v.to_bits() != w.to_bits() && !(v.is_nan() && w.is_nan()) {
                        bad = Some(format!("index {i} got {v} want {w}"));
                        break;
                    }
                }
            }
            "df_cached_points" => {
                let mut ctx = SamplerContext::with_caches();
                let vol = DensityVolume::unit(5, 7, 4, -20, -30, 13);
                let mut buf = vec![0.0f32; vol.size()];
                s.sample_volume(&mut ctx, &mut buf, &vol);
                let mut got = Vec::new();
                for (x, y, z) in points() {
                    got.push(s.sample_value(&mut ctx, x, y, z));
                }
                for (x, y, z) in points() {
                    got.push(s.sample_value(&mut ctx, x + 1, y, z));
                }
                for (i, v) in got.iter().enumerate() {
                    let w = float_bits(t[5 + i]);
                    if v.to_bits() != w.to_bits() && !(v.is_nan() && w.is_nan()) {
                        bad = Some(format!("point {i} got {v} want {w}"));
                        break;
                    }
                }
            }
            other => panic!("unknown density line {other}"),
        }
        checked += 1;
        if let Some(b) = bad {
            failures.push(format!("{} {} {} {} {b}", t[0], t[1], t[2], key));
        }
    }
    eprintln!(
        "density lines checked {checked} failures {}",
        failures.len()
    );
    let mut by: HashMap<String, usize> = HashMap::new();
    for fl in &failures {
        let p: Vec<&str> = fl.split(' ').collect();
        *by.entry(format!("{} {}", p[0], p[3])).or_default() += 1;
    }
    let mut keys: Vec<_> = by.into_iter().collect();
    keys.sort();
    for (k, n) in keys.iter().take(40) {
        eprintln!("  fail {k} x{n}");
    }
    for fl in failures.iter().take(10) {
        eprintln!("  e.g. {fl}");
    }
    assert!(failures.is_empty(), "{} density mismatches", failures.len());
}
