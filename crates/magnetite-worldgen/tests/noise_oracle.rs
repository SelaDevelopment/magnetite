mod common;
use common::*;
use magnetite_worldgen::density::{DensityVolume, SamplerContext, blended_noise_sampler};
use magnetite_worldgen::noise::{Noise, PerlinNoise, SimplexNoise};
use magnetite_worldgen::random::{LegacyRandomSource, Random, XoroshiroRandomSource};
use magnetite_worldgen::settings::NoiseGeneratorSettings;
use magnetite_worldgen::state::RandomState;
use std::collections::HashMap;

fn volume(t: &[&str]) -> DensityVolume {
    let n: Vec<i32> = t.iter().map(|v| v.parse().unwrap()).collect();
    DensityVolume::new(n[0], n[1], n[2], n[3], n[4], n[5], n[6], n[7], n[8])
}

#[test]
fn noise_matches_vanilla() {
    let Some(text) = read_oracle("noise.txt") else {
        return;
    };
    let mut states: HashMap<(String, i64), RandomState> = HashMap::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for line in text.lines() {
        let t: Vec<&str> = line.split(' ').collect();
        *counts.entry(t[0].to_owned()).or_default() += 1;
        match t[0] {
            "normal" => {
                let seed: i64 = t[2].parse().unwrap();
                let st = states.entry((t[1].to_owned(), seed)).or_insert_with(|| {
                    RandomState::new(seed, NoiseGeneratorSettings::load(t[1]).unwrap()).unwrap()
                });
                let n = st.noise(t[3]).unwrap();
                let v = n.get(double_bits(t[4]), double_bits(t[5]), double_bits(t[6]));
                assert_eq!(v.to_bits(), float_bits(t[7]).to_bits(), "{line}");
            }
            "normal_vol" => {
                let seed: i64 = t[2].parse().unwrap();
                let st = states.entry((t[1].to_owned(), seed)).or_insert_with(|| {
                    RandomState::new(seed, NoiseGeneratorSettings::load(t[1]).unwrap()).unwrap()
                });
                let n = st.noise(t[3]).unwrap();
                let vol = volume(&t[4..13]);
                let mut buf = vec![0.0f32; vol.size()];
                n.add_to_volume(
                    &mut buf,
                    &vol,
                    double_bits(t[13]),
                    double_bits(t[14]),
                    float_bits(t[15]),
                );
                let count: usize = t[16].parse().unwrap();
                assert_eq!(count, buf.len());
                for (i, v) in buf.iter().enumerate() {
                    assert_eq!(
                        v.to_bits(),
                        float_bits(t[17 + i]).to_bits(),
                        "{} index {i}",
                        &line[..60]
                    );
                }
            }
            "perlin" | "perlin_legacy" => {
                let seed: i64 = t[1].parse().unwrap();
                let n = PerlinNoise::new(&mut Random::new(t[0] == "perlin_legacy", seed));
                assert_eq!(
                    n.get(double_bits(t[2]), double_bits(t[3]), double_bits(t[4]))
                        .to_bits(),
                    float_bits(t[5]).to_bits(),
                    "{line}"
                );
            }
            "smeared" => {
                let seed: i64 = t[1].parse().unwrap();
                let n = PerlinNoise::new_smeared(
                    &mut XoroshiroRandomSource::new(seed),
                    double_bits(t[2]),
                );
                assert_eq!(
                    n.get(double_bits(t[3]), double_bits(t[4]), double_bits(t[5]))
                        .to_bits(),
                    float_bits(t[6]).to_bits(),
                    "{line}"
                );
            }
            k if k.starts_with("simplex") => {
                let seed: i64 = t[1].parse().unwrap();
                let s = if k.ends_with("legacy") {
                    SimplexNoise::new(&mut LegacyRandomSource::new(seed))
                } else {
                    SimplexNoise::with_offset(
                        &mut XoroshiroRandomSource::new(seed),
                        k.ends_with("nooffset"),
                    )
                };
                if k.starts_with("simplex3") {
                    assert_eq!(
                        s.get3(double_bits(t[2]), double_bits(t[3]), double_bits(t[4]))
                            .to_bits(),
                        float_bits(t[5]).to_bits(),
                        "{line}"
                    );
                } else {
                    assert_eq!(
                        s.get2(double_bits(t[2]), double_bits(t[3])).to_bits(),
                        float_bits(t[4]).to_bits(),
                        "{line}"
                    );
                }
            }
            "blended" | "blended_vol" => {
                let seed: i64 = t[1].parse().unwrap();
                let mut r = Random::new(t[2] == "legacy", seed);
                let s = blended_noise_sampler(&mut r, [0.25, 0.125, 80.0, 160.0, 8.0]);
                let mut ctx = SamplerContext::uncached();
                if t[0] == "blended" {
                    let v = s.sample_value(
                        &mut ctx,
                        t[3].parse().unwrap(),
                        t[4].parse().unwrap(),
                        t[5].parse().unwrap(),
                    );
                    assert_eq!(v.to_bits(), float_bits(t[6]).to_bits(), "{line}");
                } else {
                    let vol = DensityVolume::unit(5, 6, 4, -7, -20, 13);
                    let mut buf = vec![0.0f32; vol.size()];
                    s.sample_volume(&mut ctx, &mut buf, &vol);
                    for (i, v) in buf.iter().enumerate() {
                        assert_eq!(
                            v.to_bits(),
                            float_bits(t[4 + i]).to_bits(),
                            "{} index {i}",
                            &line[..30]
                        );
                    }
                }
            }
            other => panic!("unknown noise line {other}"),
        }
    }
    eprintln!("noise oracle lines {counts:?}");
}
