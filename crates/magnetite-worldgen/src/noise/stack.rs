use super::{Noise, PerlinNoise};
use crate::density::DensityVolume;
use crate::random::RandomSource;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub(crate) struct Layer {
    pub noise: Arc<PerlinNoise>,
    pub frequency: f64,
    pub amplitude: f32,
}

/// A weighted sum of octaves at different frequencies.
#[derive(Debug, Clone)]
pub struct NoiseStack {
    pub(crate) layers: Vec<Layer>,
}

impl NoiseStack {
    /// Empty stack.
    pub fn new() -> Self {
        Self { layers: Vec::new() }
    }

    /// Adds one octave.
    pub fn add(&mut self, noise: Arc<PerlinNoise>, frequency: f64, amplitude: f32) {
        self.layers.push(Layer {
            noise,
            frequency,
            amplitude,
        });
    }

    /// Adds all layers of another stack.
    pub fn add_stack(&mut self, other: &NoiseStack, frequency: f64, amplitude: f32) {
        for l in &other.layers {
            self.layers.push(Layer {
                noise: l.noise.clone(),
                frequency: l.frequency * frequency,
                amplitude: l.amplitude * amplitude,
            });
        }
    }

    /// Number of layers.
    pub fn len(&self) -> usize {
        self.layers.len()
    }

    /// True when there are no layers.
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }
}

impl Default for NoiseStack {
    fn default() -> Self {
        Self::new()
    }
}

impl Noise for NoiseStack {
    fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        let mut value = 0.0f32;
        for l in &self.layers {
            let f = l.frequency;
            value += l.amplitude * l.noise.get(x * f, y * f, z * f);
        }
        value
    }

    fn add_to_volume(
        &self,
        buffer: &mut [f32],
        volume: &DensityVolume,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    ) {
        for l in &self.layers {
            let f = l.frequency;
            l.noise.add_to_volume(
                buffer,
                volume,
                xz_scale * f,
                y_scale * f,
                amplitude * l.amplitude,
            );
        }
    }
}

/// Builds one smeared fbm stack of the blended terrain noise.
pub fn create_fbm<R: RandomSource>(
    random: &mut R,
    first_octave: i32,
    smear_scale_y: f64,
    mut value_factor: f64,
) -> NoiseStack {
    let octaves = -first_octave + 1;
    let mut factor = 1.0f64;
    value_factor /= 2.0f64.powf(octaves as f64) - 1.0;
    let mut stack = NoiseStack::new();
    for _ in (0..octaves).rev() {
        stack.add(
            Arc::new(PerlinNoise::new_smeared(random, smear_scale_y * factor)),
            factor,
            value_factor as f32,
        );
        factor /= 2.0;
        value_factor *= 2.0;
    }
    stack
}

/// The three stacks of the blended terrain noise, min limit, max limit and main.
pub fn blended_fbm_set<R: RandomSource>(
    random: &mut R,
    y_scale: f64,
    y_factor: f64,
    smear_scale_multiplier: f64,
) -> (NoiseStack, NoiseStack, NoiseStack) {
    let y_mult = 684.412 * y_scale;
    let limit_smear = y_mult * smear_scale_multiplier;
    let main_smear = limit_smear / y_factor;
    let a = create_fbm(random, -15, limit_smear, 0.9999847412109375);
    let b = create_fbm(random, -15, limit_smear, 0.9999847412109375);
    let c = create_fbm(random, -7, main_smear, 12.75);
    (a, b, c)
}
