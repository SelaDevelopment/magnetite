use super::DensityVolume;
use super::sampler::{Sampler, SamplerContext, SamplerRef};
use crate::math::lerp;

pub(crate) enum CSpline {
    Constant(f32),
    Multipoint {
        coordinate: usize,
        locations: Vec<f32>,
        derivatives: Vec<f32>,
        values: Vec<CSpline>,
    },
}

trait SplineInput {
    fn coordinate(&mut self, samplers: &[SamplerRef], index: usize) -> f32;
}

fn linear_extend(
    input: f32,
    locations: &[f32],
    value: f32,
    derivatives: &[f32],
    index: usize,
) -> f32 {
    let d = derivatives[index];
    if d == 0.0 {
        value
    } else {
        value + d * (input - locations[index])
    }
}

fn find_interval_start(locations: &[f32], input: f32) -> i32 {
    let mut from = 0usize;
    let mut len = locations.len();
    while len > 0 {
        let half = len / 2;
        let middle = from + half;
        if input < locations[middle] {
            len = half;
        } else {
            from = middle + 1;
            len -= half + 1;
        }
    }
    from as i32 - 1
}

impl CSpline {
    fn sample(&self, samplers: &[SamplerRef], input: &mut dyn SplineInput) -> f32 {
        match self {
            CSpline::Constant(v) => *v,
            CSpline::Multipoint {
                coordinate,
                locations,
                derivatives,
                values,
            } => {
                let x = input.coordinate(samplers, *coordinate);
                let start = find_interval_start(locations, x);
                let last = locations.len() - 1;
                if start < 0 {
                    let v = values[0].sample(samplers, input);
                    return linear_extend(x, locations, v, derivatives, 0);
                }
                let start = start as usize;
                if start == last {
                    let v = values[last].sample(samplers, input);
                    return linear_extend(x, locations, v, derivatives, last);
                }
                let x1 = locations[start];
                let x2 = locations[start + 1];
                let t = (x - x1) / (x2 - x1);
                let d1 = derivatives[start];
                let d2 = derivatives[start + 1];
                let y1 = values[start].sample(samplers, input);
                let y2 = values[start + 1].sample(samplers, input);
                let a = d1 * (x2 - x1) - (y2 - y1);
                let b = -d2 * (x2 - x1) + (y2 - y1);
                lerp(t, y1, y2) + t * (1.0 - t) * lerp(t, a, b)
            }
        }
    }
}

struct BufferInput<'a> {
    ctx: &'a mut SamplerContext,
    volume: &'a DensityVolume,
    buffers: Vec<Option<Vec<f32>>>,
    index: usize,
}

impl SplineInput for BufferInput<'_> {
    fn coordinate(&mut self, samplers: &[SamplerRef], index: usize) -> f32 {
        if self.buffers[index].is_none() {
            let mut b = self.ctx.acquire(self.volume.size());
            samplers[index].sample_volume(self.ctx, &mut b, self.volume);
            self.buffers[index] = Some(b);
        }
        self.buffers[index].as_ref().expect("buffer")[self.index]
    }
}

struct PointInput<'a> {
    ctx: &'a mut SamplerContext,
    x: i32,
    y: i32,
    z: i32,
    cached: Vec<f32>,
}

impl SplineInput for PointInput<'_> {
    fn coordinate(&mut self, samplers: &[SamplerRef], index: usize) -> f32 {
        let c = self.cached[index];
        if !c.is_nan() {
            return c;
        }
        let v = samplers[index].sample_value(self.ctx, self.x, self.y, self.z);
        self.cached[index] = v;
        v
    }
}

pub(crate) struct SplineSampler {
    pub samplers: Vec<SamplerRef>,
    pub spline: CSpline,
}

impl Sampler for SplineSampler {
    fn sample_volume(&self, ctx: &mut SamplerContext, out: &mut [f32], volume: &DensityVolume) {
        let mut input = BufferInput {
            ctx,
            volume,
            buffers: (0..self.samplers.len()).map(|_| None).collect(),
            index: 0,
        };
        for (i, o) in out.iter_mut().enumerate() {
            input.index = i;
            *o = self.spline.sample(&self.samplers, &mut input);
        }
        let BufferInput { ctx, buffers, .. } = input;
        for b in buffers.into_iter().flatten() {
            ctx.release(b);
        }
    }

    fn sample_value(&self, ctx: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let mut input = PointInput {
            ctx,
            x,
            y,
            z,
            cached: vec![f32::NAN; self.samplers.len()],
        };
        self.spline.sample(&self.samplers, &mut input)
    }
}
