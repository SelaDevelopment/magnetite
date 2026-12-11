use super::{NoiseStack, PerlinNoise};
use crate::random::{PositionalRandomFactory, RandomSource};
use std::sync::Arc;

const INPUT_FACTOR: f64 = 1.0181268882175227;

/// How octave amplitudes are normalized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Normalization {
    /// No normalization.
    Disabled,
    /// Current normalization.
    Enabled,
    /// Parity with the old noise.
    Legacy,
}

#[derive(Debug, Clone)]
struct OctaveInfo {
    index: i32,
    frequency: f64,
    amplitude: f64,
}

/// Parameters of a normal noise.
#[derive(Debug, Clone)]
pub struct NormalNoise {
    base_amplitude: f64,
    base_octave: i32,
    octave_count: i32,
    amplitude_modifiers: Vec<f64>,
    octaves: Vec<OctaveInfo>,
    normalization_factor: f64,
}

fn modifier(mods: &[f64], i: i32) -> f64 {
    if mods.is_empty() {
        1.0
    } else {
        mods[i as usize]
    }
}

fn build_octaves(
    base_octave: i32,
    base_amplitude: f64,
    count: i32,
    normalize: bool,
    mods: &[f64],
) -> Vec<OctaveInfo> {
    let mut frequency = 2.0f64.powf(base_octave as f64);
    let mut amplitude = base_amplitude;
    if normalize {
        amplitude *= 0.5f64.powf(-((count - 1) as f64)) / (0.5f64.powf(-(count as f64)) - 1.0);
    }
    let mut out = Vec::new();
    for i in 0..count {
        let m = modifier(mods, i);
        if m != 0.0 {
            out.push(OctaveInfo {
                index: base_octave + i,
                frequency,
                amplitude: amplitude * m,
            });
        }
        frequency *= 2.0;
        amplitude *= 0.5;
    }
    out
}

fn estimate_deviation(octaves: &[OctaveInfo]) -> f64 {
    let mut variance = 0.0;
    for o in octaves {
        let d = 0.2702247831245211 * o.amplitude.abs();
        variance += d * d;
    }
    variance.sqrt()
}

fn compute_normalization_factor(target: f64, octaves: &[OctaveInfo]) -> f64 {
    let dev = estimate_deviation(octaves);
    if dev == 0.0 {
        return 0.0;
    }
    let sum_dev = dev * 2.0f64.sqrt();
    let target_dev = target * 0.3333333333333333;
    target_dev / sum_dev
}

fn parity_expected_deviation(span: i32) -> f64 {
    0.1 * (1.0 + 1.0 / (span + 1) as f64)
}

fn compute_parity_normalization_factor(base_amplitude: f64, count: i32, mods: &[f64]) -> f64 {
    let mut min = i32::MAX;
    let mut max = i32::MIN;
    for i in 0..count {
        if modifier(mods, i) != 0.0 {
            min = min.min(i);
            max = max.max(i);
        }
    }
    base_amplitude * 0.5 * 0.3333333333333333 / parity_expected_deviation(max.wrapping_sub(min))
}

/// Normal noise made with the parity base amplitude.
pub fn create_parity(first_octave: i32, amplitudes: &[f64]) -> NormalNoise {
    let count = amplitudes.len() as i32;
    let octaves = build_octaves(first_octave, 1.0, count, true, amplitudes);
    let target: f64 = octaves.iter().map(|o| o.amplitude.abs()).sum();
    let new_factor = compute_normalization_factor(target, &octaves);
    let base = if new_factor == 0.0 {
        1.0
    } else {
        compute_parity_normalization_factor(1.0, count, amplitudes) / new_factor
    };
    let mods = if amplitudes.iter().any(|a| *a != 1.0) {
        amplitudes.to_vec()
    } else {
        Vec::new()
    };
    NormalNoise::new(base, first_octave, count, Normalization::Enabled, mods)
}

impl NormalNoise {
    /// Builds from the data pack parameters.
    pub fn new(
        base_amplitude: f64,
        base_octave: i32,
        octave_count: i32,
        normalize: Normalization,
        amplitude_modifiers: Vec<f64>,
    ) -> Self {
        let octaves = build_octaves(
            base_octave,
            base_amplitude,
            octave_count,
            normalize != Normalization::Disabled,
            &amplitude_modifiers,
        );
        let target: f64 = octaves.iter().map(|o| o.amplitude.abs()).sum();
        let mut factor = compute_normalization_factor(target, &octaves);
        if normalize == Normalization::Legacy && factor != 0.0 {
            let parity = compute_parity_normalization_factor(
                base_amplitude,
                octave_count,
                &amplitude_modifiers,
            );
            factor = parity;
        }
        Self {
            base_amplitude,
            base_octave,
            octave_count,
            amplitude_modifiers,
            octaves,
            normalization_factor: factor,
        }
    }

    /// Instantiates the noise from a random source.
    pub fn create<R: RandomSource>(&self, random: &mut R) -> NoiseStack {
        let first_random: PositionalRandomFactory = random.fork_positional();
        let second_random: PositionalRandomFactory = random.fork_positional();
        let mut stack = NoiseStack::new();
        for o in &self.octaves {
            let seed = format!("octave_{}", o.index);
            let mut r1 = first_random.from_hash_of(&seed);
            let mut r2 = second_random.from_hash_of(&seed);
            let first = PerlinNoise::new(&mut r1);
            let second = PerlinNoise::new(&mut r2);
            let value_factor = (self.normalization_factor * o.amplitude) as f32;
            stack.add(Arc::new(first), o.frequency, value_factor);
            stack.add(Arc::new(second), o.frequency * INPUT_FACTOR, value_factor);
        }
        stack
    }

    /// Instantiates with the legacy nether biome layout.
    pub fn create_for_legacy_nether_biome<R: RandomSource>(&self, random: &mut R) -> NoiseStack {
        let amps = if self.amplitude_modifiers.is_empty() {
            vec![1.0; self.octave_count as usize]
        } else {
            self.amplitude_modifiers.clone()
        };
        let first = create_for_legacy_nether_biome(random, self.base_octave, &amps);
        let second = create_for_legacy_nether_biome(random, self.base_octave, &amps);
        let vf = (self.normalization_factor * self.base_amplitude) as f32;
        let mut stack = NoiseStack::new();
        stack.add_stack(&first, 1.0, vf);
        stack.add_stack(&second, INPUT_FACTOR, vf);
        stack
    }
}

/// Legacy fbm initialisation used by the nether climate noises.
pub fn create_for_legacy_nether_biome<R: RandomSource>(
    random: &mut R,
    first_octave: i32,
    amplitudes: &[f64],
) -> NoiseStack {
    let octaves = amplitudes.len() as i32;
    let zero_index = -first_octave;
    let mut levels: Vec<Option<PerlinNoise>> = (0..octaves).map(|_| None).collect();
    let zero_octave = PerlinNoise::new(random);
    if zero_index >= 0 && zero_index < octaves && amplitudes[zero_index as usize] != 0.0 {
        levels[zero_index as usize] = Some(zero_octave);
    }
    let mut i = zero_index - 1;
    while i >= 0 {
        if i < octaves {
            if amplitudes[i as usize] != 0.0 {
                levels[i as usize] = Some(PerlinNoise::new(random));
            } else {
                random.consume_count(262);
            }
        } else {
            random.consume_count(262);
        }
        i -= 1;
    }
    assert!(
        zero_index >= octaves - 1,
        "Positive octaves are temporarily disabled"
    );
    let mut factor = 2.0f64.powf(-(zero_index as f64));
    let mut value_factor = 2.0f64.powf((octaves - 1) as f64) / (2.0f64.powf(octaves as f64) - 1.0);
    let mut stack = NoiseStack::new();
    for (i, level) in levels.into_iter().enumerate() {
        if let Some(n) = level {
            stack.add(Arc::new(n), factor, (value_factor * amplitudes[i]) as f32);
        }
        factor *= 2.0;
        value_factor /= 2.0;
    }
    stack
}
