use super::sampler::{ContextKey, Sampler, SamplerContext, SamplerRef, sample_volume_naive};
use super::{Axis, DensityVolume, Metric, Tiling};
use crate::math::{
    clamp_f32, floor_div, floor_f32, floor_mod, jmax, jmin, lerp, lerp3, round_f32, signum,
};
use crate::noise::{Noise, SimplexNoise};
use std::sync::Arc;

type Ctx<'a> = &'a mut SamplerContext;

pub(crate) struct ConstantSampler(pub f32);

impl Sampler for ConstantSampler {
    fn sample_volume(&self, _: Ctx, out: &mut [f32], _: &DensityVolume) {
        out.fill(self.0);
    }
    fn sample_value(&self, _: Ctx, _: i32, _: i32, _: i32) -> f32 {
        self.0
    }
}

pub(crate) struct DistanceSampler {
    pub p: [i32; 3],
    pub metric: Metric,
}

impl Sampler for DistanceSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        sample_volume_naive(self, ctx, out, v);
    }
    fn sample_value(&self, _: Ctx, x: i32, y: i32, z: i32) -> f32 {
        self.metric.compute(
            self.p[0].wrapping_sub(x) as f32,
            self.p[1].wrapping_sub(y) as f32,
            self.p[2].wrapping_sub(z) as f32,
        )
    }
}

pub(crate) struct EndIslandSampler {
    pub noise: SimplexNoise,
}

impl EndIslandSampler {
    fn height_value(&self, section_x: i32, section_z: i32) -> f32 {
        let chunk_x = section_x / 2;
        let chunk_z = section_z / 2;
        let sub_x = section_x % 2;
        let sub_z = section_z % 2;
        let mut doffs = -100.0f32;
        for xo in -12..=12i32 {
            for zo in -12..=12i32 {
                let tx = (chunk_x + xo) as i64;
                let tz = (chunk_z + zo) as i64;
                if tx * tx + tz * tz > 4096 && self.noise.get2(tx as f64, tz as f64) < -0.9f32 {
                    let island_size =
                        (((tx as f32).abs() * 3439.0 + (tz as f32).abs() * 147.0) % 13.0) + 9.0;
                    let xd = (sub_x - xo * 2) as f32;
                    let zd = (sub_z - zo * 2) as f32;
                    let mut nd = 100.0 - (xd * xd + zd * zd).sqrt() * island_size;
                    nd = clamp_f32(nd, -100.0, 80.0);
                    doffs = jmax(doffs, nd);
                }
            }
        }
        doffs
    }
}

impl Sampler for EndIslandSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        for z in 0..v.size_z {
            let bz = v.block_z(z);
            for x in 0..v.size_x {
                let bx = v.block_x(x);
                let value = self.sample_value(ctx, bx, 0, bz);
                let i = v.index(x, 0, z);
                out[i..i + v.size_y as usize].fill(value);
            }
        }
    }
    fn sample_value(&self, _: Ctx, x: i32, _: i32, z: i32) -> f32 {
        (self.height_value(x / 8, z / 8) - 8.0) / 128.0
    }
}

pub(crate) struct GradientSampler {
    pub axis: Axis,
    pub tiling: Tiling,
    pub from: i32,
    pub min: i32,
    pub max: i32,
    pub range: i32,
    pub from_value: f32,
    pub factor: f32,
}

impl GradientSampler {
    fn compute(&self, c: i32) -> f32 {
        match self.tiling {
            Tiling::ClampToEdge => {
                let rel = c.clamp(self.min, self.max).wrapping_sub(self.from);
                self.from_value + rel as f32 * self.factor
            }
            Tiling::Repeat => {
                let rel = c.wrapping_sub(self.from);
                self.from_value + floor_mod(rel, self.range) as f32 * self.factor
            }
            Tiling::MirroredRepeat => {
                let rel = c.wrapping_sub(self.from);
                let tile = floor_div(rel, self.range);
                let local = rel.wrapping_sub(tile.wrapping_mul(self.range));
                if (tile & 1) == 0 {
                    self.from_value + local as f32 * self.factor
                } else {
                    self.from_value + self.range.wrapping_sub(local) as f32 * self.factor
                }
            }
        }
    }
}

impl Sampler for GradientSampler {
    fn sample_volume(&self, _: Ctx, out: &mut [f32], v: &DensityVolume) {
        match self.axis {
            Axis::X => {
                for x in 0..v.size_x {
                    let value = self.compute(v.block_x(x));
                    for z in 0..v.size_z {
                        let i = v.index(x, 0, z);
                        out[i..i + v.size_y as usize].fill(value);
                    }
                }
            }
            Axis::Y => {
                for y in 0..v.size_y {
                    let value = self.compute(v.block_y(y));
                    for z in 0..v.size_z {
                        for x in 0..v.size_x {
                            out[v.index(x, y, z)] = value;
                        }
                    }
                }
            }
            Axis::Z => {
                for z in 0..v.size_z {
                    let value = self.compute(v.block_z(z));
                    let i = v.index(0, 0, z);
                    out[i..i + (v.size_x * v.size_y) as usize].fill(value);
                }
            }
        }
    }
    fn sample_value(&self, _: Ctx, x: i32, y: i32, z: i32) -> f32 {
        self.compute(self.axis.choose(x, y, z))
    }
}

pub(crate) struct ContextBound {
    pub key: ContextKey,
    pub fallback: f32,
}

impl Sampler for ContextBound {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        match ctx.user(self.key) {
            Some(s) => s.sample_volume(ctx, out, v),
            None => out.fill(self.fallback),
        }
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        match ctx.user(self.key) {
            Some(s) => s.sample_value(ctx, x, y, z),
            None => self.fallback,
        }
    }
}

pub(crate) struct NoiseSampler {
    pub noise: Arc<dyn Noise>,
    pub xz: f64,
    pub y: f64,
}

impl Sampler for NoiseSampler {
    fn sample_volume(&self, _: Ctx, out: &mut [f32], v: &DensityVolume) {
        out.fill(0.0);
        self.noise.add_to_volume(out, v, self.xz, self.y, 1.0);
    }
    fn sample_value(&self, _: Ctx, x: i32, y: i32, z: i32) -> f32 {
        self.noise
            .get(x as f64 * self.xz, y as f64 * self.y, z as f64 * self.xz)
    }
}

pub(crate) struct ShiftedNoiseSampler {
    pub shift_x: SamplerRef,
    pub shift_y: Option<SamplerRef>,
    pub shift_z: SamplerRef,
    pub noise: Arc<dyn Noise>,
    pub xz: f64,
    pub y: f64,
}

impl Sampler for ShiftedNoiseSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        self.shift_x.sample_volume(ctx, out, v);
        let mut sy = None;
        if let Some(s) = &self.shift_y {
            let mut b = ctx.acquire(v.size());
            s.sample_volume(ctx, &mut b, v);
            sy = Some(b);
        }
        let mut sz = ctx.acquire(v.size());
        self.shift_z.sample_volume(ctx, &mut sz, v);
        let mut index = 0;
        for z in 0..v.size_z {
            let base_z = v.block_z(z) as f64 * self.xz;
            for x in 0..v.size_x {
                let base_x = v.block_x(x) as f64 * self.xz;
                for y in 0..v.size_y {
                    let nx = base_x + out[index] as f64;
                    let mut ny = v.block_y(y) as f64 * self.y;
                    if let Some(b) = &sy {
                        ny += b[index] as f64;
                    }
                    let nz = base_z + sz[index] as f64;
                    out[index] = self.noise.get(nx, ny, nz);
                    index += 1;
                }
            }
        }
        ctx.release(sz);
        if let Some(b) = sy {
            ctx.release(b);
        }
    }
    fn sample_value(&self, ctx: Ctx, bx: i32, by: i32, bz: i32) -> f32 {
        let x = bx as f64 * self.xz + self.shift_x.sample_value(ctx, bx, by, bz) as f64;
        let mut y = by as f64 * self.y;
        if let Some(s) = &self.shift_y {
            y += s.sample_value(ctx, bx, by, bz) as f64;
        }
        let z = bz as f64 * self.xz + self.shift_z.sample_value(ctx, bx, by, bz) as f64;
        self.noise.get(x, y, z)
    }
}

pub(crate) struct ShiftBSampler {
    pub noise: Arc<dyn Noise>,
}

impl Sampler for ShiftBSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        let t = DensityVolume::new(
            v.size_z, v.size_x, 1, v.min_z, v.min_x, 0, v.step_z, v.step_x, 1,
        );
        let mut tb = ctx.acquire(t.size());
        tb.fill(0.0);
        self.noise.add_to_volume(&mut tb, &t, 0.25, 0.25, 4.0);
        for z in 0..v.size_z {
            for x in 0..v.size_x {
                let value = tb[t.index(z, x, 0)];
                let i = v.index(x, 0, z);
                out[i..i + v.size_y as usize].fill(value);
            }
        }
        ctx.release(tb);
    }
    fn sample_value(&self, _: Ctx, x: i32, _: i32, z: i32) -> f32 {
        self.noise.get(z as f64 * 0.25, x as f64 * 0.25, 0.0) * 4.0
    }
}

pub(crate) struct MapSampler<F> {
    pub input: SamplerRef,
    pub f: F,
}

impl<F: Fn(f32) -> f32 + Send + Sync> Sampler for MapSampler<F> {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        self.input.sample_volume(ctx, out, v);
        for o in out.iter_mut() {
            *o = (self.f)(*o);
        }
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        (self.f)(self.input.sample_value(ctx, x, y, z))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(crate) enum Bin {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
}

pub(crate) struct BinarySampler {
    pub op: Bin,
    pub left: SamplerRef,
    pub right: SamplerRef,
}

impl Sampler for BinarySampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        self.left.sample_volume(ctx, out, v);
        let mut rb = ctx.acquire(v.size());
        self.right.sample_volume(ctx, &mut rb, v);
        match self.op {
            Bin::Add => out.iter_mut().zip(&rb).for_each(|(o, r)| *o += *r),
            Bin::Sub => out.iter_mut().zip(&rb).for_each(|(o, r)| *o += -*r),
            Bin::Mul => out.iter_mut().zip(&rb).for_each(|(o, r)| *o *= *r),
            Bin::Div => out.iter_mut().zip(&rb).for_each(|(o, r)| *o /= *r),
            Bin::Min => out.iter_mut().zip(&rb).for_each(|(o, r)| {
                if *r < *o {
                    *o = *r
                }
            }),
            Bin::Max => out.iter_mut().zip(&rb).for_each(|(o, r)| {
                if *r > *o {
                    *o = *r
                }
            }),
        }
        ctx.release(rb);
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        let l = self.left.sample_value(ctx, x, y, z);
        match self.op {
            Bin::Add => l + self.right.sample_value(ctx, x, y, z),
            Bin::Sub => l - self.right.sample_value(ctx, x, y, z),
            Bin::Mul => {
                if l == 0.0 {
                    0.0
                } else {
                    l * self.right.sample_value(ctx, x, y, z)
                }
            }
            Bin::Div => {
                if l == 0.0 {
                    0.0
                } else {
                    l / self.right.sample_value(ctx, x, y, z)
                }
            }
            Bin::Min => jmin(l, self.right.sample_value(ctx, x, y, z)),
            Bin::Max => jmax(l, self.right.sample_value(ctx, x, y, z)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConstBin {
    Add,
    // constant minus input
    SubFrom,
    Mul,
    // constant divided by input
    DivFrom,
    Min,
    Max,
}

pub(crate) struct ConstBinarySampler {
    pub op: ConstBin,
    pub input: SamplerRef,
    pub c: f32,
}

impl Sampler for ConstBinarySampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        self.input.sample_volume(ctx, out, v);
        let c = self.c;
        match self.op {
            ConstBin::Add => out.iter_mut().for_each(|o| *o += c),
            ConstBin::SubFrom => out.iter_mut().for_each(|o| *o = c - *o),
            ConstBin::Mul => out.iter_mut().for_each(|o| *o *= c),
            ConstBin::DivFrom => out.iter_mut().for_each(|o| *o = c / *o),
            ConstBin::Min => out.iter_mut().for_each(|o| {
                if c < *o {
                    *o = c
                }
            }),
            ConstBin::Max => out.iter_mut().for_each(|o| {
                if c > *o {
                    *o = c
                }
            }),
        }
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        let i = self.input.sample_value(ctx, x, y, z);
        let c = self.c;
        match self.op {
            ConstBin::Add => i + c,
            ConstBin::SubFrom => c - i,
            ConstBin::Mul => i * c,
            ConstBin::DivFrom => c / i,
            ConstBin::Min => jmin(i, c),
            ConstBin::Max => jmax(i, c),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(crate) enum RoundKind {
    Floor,
    Round,
    Ceil,
    Truncate,
}

pub(crate) fn round_to_integer(v: f32, kind: RoundKind) -> f32 {
    match kind {
        RoundKind::Floor => v.floor(),
        RoundKind::Round => round_f32(v),
        RoundKind::Ceil => v.ceil(),
        RoundKind::Truncate => {
            if v > 0.0 {
                v.floor()
            } else {
                v.ceil()
            }
        }
    }
}

pub(crate) struct RoundSampler {
    pub kind: RoundKind,
    pub input: SamplerRef,
    pub multiple: Option<SamplerRef>,
}

impl RoundSampler {
    fn apply(&self, input: f32, multiple: f32) -> f32 {
        if multiple == 0.0 {
            input
        } else {
            round_to_integer(input / multiple, self.kind) * multiple
        }
    }
}

impl Sampler for RoundSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        self.input.sample_volume(ctx, out, v);
        match &self.multiple {
            None => out
                .iter_mut()
                .for_each(|o| *o = round_to_integer(*o, self.kind)),
            Some(m) => {
                let mut mb = ctx.acquire(v.size());
                m.sample_volume(ctx, &mut mb, v);
                for (o, m) in out.iter_mut().zip(&mb) {
                    *o = self.apply(*o, *m);
                }
                ctx.release(mb);
            }
        }
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        let i = self.input.sample_value(ctx, x, y, z);
        match &self.multiple {
            None => round_to_integer(i, self.kind),
            Some(m) => {
                let mv = m.sample_value(ctx, x, y, z);
                self.apply(i, mv)
            }
        }
    }
}

pub(crate) struct PowSampler {
    pub base: SamplerRef,
    pub exponent: SamplerRef,
}

impl Sampler for PowSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        self.base.sample_volume(ctx, out, v);
        let mut eb = ctx.acquire(v.size());
        self.exponent.sample_volume(ctx, &mut eb, v);
        for (o, e) in out.iter_mut().zip(&eb) {
            *o = (*o as f64).powf(*e as f64) as f32;
        }
        ctx.release(eb);
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        let b = self.base.sample_value(ctx, x, y, z) as f64;
        let e = self.exponent.sample_value(ctx, x, y, z) as f64;
        b.powf(e) as f32
    }
}

pub(crate) struct LerpSampler {
    pub alpha: SamplerRef,
    pub first: Option<SamplerRef>,
    pub first_c: f32,
    pub second: Option<SamplerRef>,
    pub second_c: f32,
}

impl Sampler for LerpSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        self.alpha.sample_volume(ctx, out, v);
        let mut fb = None;
        if let Some(f) = &self.first {
            let mut b = ctx.acquire(v.size());
            f.sample_volume(ctx, &mut b, v);
            fb = Some(b);
        }
        let mut sb = None;
        if let Some(s) = &self.second {
            let mut b = ctx.acquire(v.size());
            s.sample_volume(ctx, &mut b, v);
            sb = Some(b);
        }
        for i in 0..out.len() {
            let alpha = out[i];
            let first = fb.as_ref().map_or(self.first_c, |b| b[i]);
            let second = sb.as_ref().map_or(self.second_c, |b| b[i]);
            out[i] = if alpha == 0.0 {
                first
            } else if alpha == 1.0 {
                second
            } else {
                lerp(alpha, first, second)
            };
        }
        if let Some(b) = fb {
            ctx.release(b);
        }
        if let Some(b) = sb {
            ctx.release(b);
        }
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        let alpha = self.alpha.sample_value(ctx, x, y, z);
        if alpha == 0.0 {
            return match &self.first {
                Some(f) => f.sample_value(ctx, x, y, z),
                None => self.first_c,
            };
        }
        if alpha == 1.0 {
            return match &self.second {
                Some(s) => s.sample_value(ctx, x, y, z),
                None => self.second_c,
            };
        }
        let first = match &self.first {
            Some(f) => f.sample_value(ctx, x, y, z),
            None => self.first_c,
        };
        let second = match &self.second {
            Some(s) => s.sample_value(ctx, x, y, z),
            None => self.second_c,
        };
        lerp(alpha, first, second)
    }
}

pub(crate) struct ClampSampler {
    pub input: SamplerRef,
    pub min: f32,
    pub max: f32,
}

impl Sampler for ClampSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        self.input.sample_volume(ctx, out, v);
        out.iter_mut()
            .for_each(|o| *o = clamp_f32(*o, self.min, self.max));
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        clamp_f32(self.input.sample_value(ctx, x, y, z), self.min, self.max)
    }
}

pub(crate) struct RangeChoiceSampler {
    pub input: SamplerRef,
    pub min: f32,
    pub max: f32,
    pub in_range: Option<SamplerRef>,
    pub in_c: f32,
    pub out_range: Option<SamplerRef>,
    pub out_c: f32,
}

impl Sampler for RangeChoiceSampler {
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        match (&self.in_range, &self.out_range) {
            (None, None) => {
                self.input.sample_volume(ctx, out, v);
                for o in out.iter_mut() {
                    *o = if *o >= self.min && *o < self.max {
                        self.in_c
                    } else {
                        self.out_c
                    };
                }
            }
            (Some(inr), Some(outr)) => {
                inr.sample_volume(ctx, out, v);
                let mut ib = ctx.acquire(v.size());
                self.input.sample_volume(ctx, &mut ib, v);
                let mut ob = ctx.acquire(v.size());
                outr.sample_volume(ctx, &mut ob, v);
                for i in 0..out.len() {
                    let x = ib[i];
                    if !(x >= self.min) || !(x < self.max) {
                        out[i] = ob[i];
                    }
                }
                ctx.release(ob);
                ctx.release(ib);
            }
            _ => unreachable!("range choice sides are both constant or both samplers"),
        }
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        let i = self.input.sample_value(ctx, x, y, z);
        let inside = i >= self.min && i < self.max;
        match (&self.in_range, &self.out_range) {
            (None, None) => {
                if inside {
                    self.in_c
                } else {
                    self.out_c
                }
            }
            (Some(a), Some(b)) => {
                if inside {
                    a.sample_value(ctx, x, y, z)
                } else {
                    b.sample_value(ctx, x, y, z)
                }
            }
            _ => unreachable!("range choice sides are both constant or both samplers"),
        }
    }
}

pub(crate) struct IntervalSelectSampler {
    pub input: SamplerRef,
    pub thresholds: Vec<f32>,
    pub samplers: Vec<SamplerRef>,
}

impl IntervalSelectSampler {
    fn select(&self, input: f32) -> usize {
        for (i, t) in self.thresholds.iter().enumerate() {
            if input < *t {
                return i;
            }
        }
        self.samplers.len() - 1
    }
}

impl Sampler for IntervalSelectSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        self.input.sample_volume(ctx, out, v);
        let mut bufs = Vec::new();
        for s in &self.samplers {
            let mut b = ctx.acquire(v.size());
            s.sample_volume(ctx, &mut b, v);
            bufs.push(b);
        }
        for (i, o) in out.iter_mut().enumerate() {
            *o = bufs[self.select(*o)][i];
        }
        for b in bufs {
            ctx.release(b);
        }
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        let i = self.input.sample_value(ctx, x, y, z);
        self.samplers[self.select(i)].sample_value(ctx, x, y, z)
    }
}

pub(crate) struct CachingSampler {
    pub id: usize,
    pub input: SamplerRef,
}

impl Sampler for CachingSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        if !ctx.caches_enabled() {
            self.input.sample_volume(ctx, out, v);
            return;
        }
        let need = {
            let cell = ctx.cell(self.id);
            cell.buffer.is_none() || cell.volume != Some(*v)
        };
        if need {
            let old = ctx.cell(self.id).buffer.take();
            if let Some(o) = old {
                ctx.release(o);
            }
            let mut buf = ctx.acquire(v.size());
            self.input.sample_volume(ctx, &mut buf, v);
            let cell = ctx.cell(self.id);
            cell.volume = Some(*v);
            cell.buffer = Some(buf);
        }
        let cell = ctx.cell(self.id);
        out.copy_from_slice(cell.buffer.as_ref().expect("cached buffer"));
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        if !ctx.caches_enabled() {
            return self.input.sample_value(ctx, x, y, z);
        }
        {
            let cell = ctx.cell(self.id);
            if cell.key == Some((x, y, z)) && !cell.value.is_nan() {
                return cell.value;
            }
            if let (Some(buf), Some(vol)) = (&cell.buffer, &cell.volume)
                && let Some(i) = vol.index_of_block(x, y, z)
            {
                return buf[i];
            }
        }
        let value = self.input.sample_value(ctx, x, y, z);
        let cell = ctx.cell(self.id);
        cell.key = Some((x, y, z));
        cell.value = value;
        value
    }
}

pub(crate) struct InterpolatedSampler {
    pub input: SamplerRef,
    pub cell_xz: i32,
    pub cell_y: i32,
    pub inv_xz: f32,
    pub inv_y: f32,
}

impl InterpolatedSampler {
    fn sample_with_non_block_step(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        let bv = DensityVolume::unit(
            v.size_x * v.step_x,
            v.size_y * v.step_y,
            v.size_z * v.step_z,
            v.min_x,
            v.min_y,
            v.min_z,
        );
        let mut bb = ctx.acquire(bv.size());
        self.sample_with_block_step(ctx, &mut bb, &bv);
        for z in 0..v.size_z {
            for x in 0..v.size_x {
                for y in 0..v.size_y {
                    let value = bb[bv.index(x * v.step_x, y * v.step_y, z * v.step_z)];
                    out[v.index(x, y, z)] = value;
                }
            }
        }
        ctx.release(bb);
    }

    fn sample_with_block_step(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        let min_cx = floor_div(v.min_x, self.cell_xz);
        let min_cy = floor_div(v.min_y, self.cell_y);
        let min_cz = floor_div(v.min_z, self.cell_xz);
        let max_cx = floor_div(v.max_block_x(), self.cell_xz);
        let max_cy = floor_div(v.max_block_y(), self.cell_y);
        let max_cz = floor_div(v.max_block_z(), self.cell_xz);
        let count_x = max_cx - min_cx + 1;
        let count_y = max_cy - min_cy + 1;
        let count_z = max_cz - min_cz + 1;
        let cv = DensityVolume::new(
            if floor_mod(v.max_block_x(), self.cell_xz) == 0 {
                count_x
            } else {
                count_x + 1
            },
            if floor_mod(v.max_block_y(), self.cell_y) == 0 {
                count_y
            } else {
                count_y + 1
            },
            if floor_mod(v.max_block_z(), self.cell_xz) == 0 {
                count_z
            } else {
                count_z + 1
            },
            min_cx * self.cell_xz,
            min_cy * self.cell_y,
            min_cz * self.cell_xz,
            self.cell_xz,
            self.cell_y,
            self.cell_xz,
        );
        let mut cb = ctx.acquire(cv.size());
        self.input.sample_volume(ctx, &mut cb, &cv);
        for cell_z in 0..count_z {
            let next_z = (cell_z + 1).min(cv.size_z - 1);
            for cell_x in 0..count_x {
                let next_x = (cell_x + 1).min(cv.size_x - 1);
                let mut v000 = cb[cv.index(cell_x, 0, cell_z)];
                let mut v100 = cb[cv.index(next_x, 0, cell_z)];
                let mut v001 = cb[cv.index(cell_x, 0, next_z)];
                let mut v101 = cb[cv.index(next_x, 0, next_z)];
                for cell_y in 0..count_y {
                    let next_y = (cell_y + 1).min(cv.size_y - 1);
                    let v010 = cb[cv.index(cell_x, next_y, cell_z)];
                    let v110 = cb[cv.index(next_x, next_y, cell_z)];
                    let v011 = cb[cv.index(cell_x, next_y, next_z)];
                    let v111 = cb[cv.index(next_x, next_y, next_z)];
                    self.fill_cell(
                        out,
                        v,
                        &cv,
                        (cell_x, cell_y, cell_z),
                        [v000, v100, v010, v110, v001, v101, v011, v111],
                    );
                    v000 = v010;
                    v100 = v110;
                    v001 = v011;
                    v101 = v111;
                }
            }
        }
        ctx.release(cb);
    }

    fn fill_cell(
        &self,
        out: &mut [f32],
        ov: &DensityVolume,
        cv: &DensityVolume,
        cell: (i32, i32, i32),
        c: [f32; 8],
    ) {
        let [v000, v100, v010, v110, v001, v101, v011, v111] = c;
        let cox = cv.block_x(cell.0) - ov.min_x;
        let coy = cv.block_y(cell.1) - ov.min_y;
        let coz = cv.block_z(cell.2) - ov.min_z;
        let x0 = 0.max(-cox);
        let y0 = 0.max(-coy);
        let z0 = 0.max(-coz);
        let x1 = self.cell_xz.min(ov.size_x - cox) - 1;
        let y1 = self.cell_y.min(ov.size_y - coy) - 1;
        let z1 = self.cell_xz.min(ov.size_z - coz) - 1;
        for z in z0..=z1 {
            let out_z = coz + z;
            let alpha_z = z as f32 * self.inv_xz;
            let v00_ = lerp(alpha_z, v000, v001);
            let v01_ = lerp(alpha_z, v010, v011);
            let v10_ = lerp(alpha_z, v100, v101);
            let v11_ = lerp(alpha_z, v110, v111);
            for x in x0..=x1 {
                let out_x = cox + x;
                let alpha_x = x as f32 * self.inv_xz;
                let v_0_ = lerp(alpha_x, v00_, v10_);
                let v_1_ = lerp(alpha_x, v01_, v11_);
                let value_step = (v_1_ - v_0_) * self.inv_y;
                let mut value = v_0_ + value_step * y0 as f32;
                let idx = ov.index(out_x, coy + y0, out_z);
                let count = (y1 - y0 + 1).max(0) as usize;
                for o in &mut out[idx..idx + count] {
                    *o = value;
                    value += value_step;
                }
            }
        }
    }
}

impl Sampler for InterpolatedSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        if (v.step_x == self.cell_xz || v.size_x == 1)
            && (v.step_y == self.cell_y || v.size_y == 1)
            && (v.step_z == self.cell_xz || v.size_z == 1)
            && floor_mod(v.min_x, self.cell_xz) == 0
            && floor_mod(v.min_y, self.cell_y) == 0
            && floor_mod(v.min_z, self.cell_xz) == 0
        {
            self.input.sample_volume(ctx, out, v);
        } else if v.step_x == 1 && v.step_y == 1 && v.step_z == 1 {
            self.sample_with_block_step(ctx, out, v);
        } else {
            self.sample_with_non_block_step(ctx, out, v);
        }
    }

    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        let xc = floor_mod(x, self.cell_xz);
        let yc = floor_mod(y, self.cell_y);
        let zc = floor_mod(z, self.cell_xz);
        if xc == 0 && yc == 0 && zc == 0 {
            return self.input.sample_value(ctx, x, y, z);
        }
        let vol = DensityVolume::new(
            2,
            2,
            2,
            x - xc,
            y - yc,
            z - zc,
            self.cell_xz,
            self.cell_y,
            self.cell_xz,
        );
        let mut b = ctx.acquire(vol.size());
        self.input.sample_volume(ctx, &mut b, &vol);
        let r = lerp3(
            xc as f32 / self.cell_xz as f32,
            yc as f32 / self.cell_y as f32,
            zc as f32 / self.cell_xz as f32,
            b[vol.index(0, 0, 0)],
            b[vol.index(1, 0, 0)],
            b[vol.index(0, 1, 0)],
            b[vol.index(1, 1, 0)],
            b[vol.index(0, 0, 1)],
            b[vol.index(1, 0, 1)],
            b[vol.index(0, 1, 1)],
            b[vol.index(1, 1, 1)],
        );
        ctx.release(b);
        r
    }
}

pub(crate) struct SliceX {
    pub input: SamplerRef,
    pub x: i32,
}

impl Sampler for SliceX {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        if v.size_x == 1 && v.min_x == self.x {
            self.input.sample_volume(ctx, out, v);
            return;
        }
        let iv = DensityVolume::new(
            1, v.size_y, v.size_z, self.x, v.min_y, v.min_z, v.step_x, v.step_y, v.step_z,
        );
        let mut ib = ctx.acquire(iv.size());
        self.input.sample_volume(ctx, &mut ib, &iv);
        let mut index = 0;
        for z in 0..v.size_z {
            for _x in 0..v.size_x {
                for y in 0..v.size_y {
                    out[index] = ib[iv.index(0, y, z)];
                    index += 1;
                }
            }
        }
        ctx.release(ib);
    }
    fn sample_value(&self, ctx: Ctx, _: i32, y: i32, z: i32) -> f32 {
        self.input.sample_value(ctx, self.x, y, z)
    }
}

pub(crate) struct SliceXz {
    pub input: SamplerRef,
    pub x: i32,
    pub z: i32,
}

impl Sampler for SliceXz {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        if v.size_x == 1 && v.size_z == 1 && v.min_x == self.x && v.min_z == self.z {
            self.input.sample_volume(ctx, out, v);
            return;
        }
        let iv = DensityVolume::new(
            1, v.size_y, 1, self.x, v.min_y, self.z, v.step_x, v.step_y, v.step_z,
        );
        let mut ib = ctx.acquire(iv.size());
        self.input.sample_volume(ctx, &mut ib, &iv);
        for y in 0..v.size_y {
            let input = ib[iv.index(0, y, 0)];
            let mut index = v.index(0, y, 0);
            for _z in 0..v.size_z {
                for _x in 0..v.size_x {
                    out[index] = input;
                    index += v.size_y as usize;
                }
            }
        }
        ctx.release(ib);
    }
    fn sample_value(&self, ctx: Ctx, _: i32, y: i32, _: i32) -> f32 {
        self.input.sample_value(ctx, self.x, y, self.z)
    }
}

pub(crate) struct SliceY {
    pub input: SamplerRef,
    pub y: i32,
}

impl Sampler for SliceY {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        if v.size_y == 1 && v.min_y == self.y {
            self.input.sample_volume(ctx, out, v);
            return;
        }
        let iv = DensityVolume::new(
            v.size_x, 1, v.size_z, v.min_x, self.y, v.min_z, v.step_x, v.step_y, v.step_z,
        );
        let mut ib = ctx.acquire(iv.size());
        self.input.sample_volume(ctx, &mut ib, &iv);
        for z in 0..v.size_z {
            for x in 0..v.size_x {
                let input = ib[iv.index(x, 0, z)];
                let i = v.index(x, 0, z);
                out[i..i + v.size_y as usize].fill(input);
            }
        }
        ctx.release(ib);
    }
    fn sample_value(&self, ctx: Ctx, x: i32, _: i32, z: i32) -> f32 {
        self.input.sample_value(ctx, x, self.y, z)
    }
}

pub(crate) struct SliceZ {
    pub input: SamplerRef,
    pub z: i32,
}

impl Sampler for SliceZ {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        if v.size_z == 1 && v.min_z == self.z {
            self.input.sample_volume(ctx, out, v);
            return;
        }
        let iv = DensityVolume::new(
            v.size_x, v.size_y, 1, v.min_x, v.min_y, self.z, v.step_x, v.step_y, v.step_z,
        );
        let mut ib = ctx.acquire(iv.size());
        self.input.sample_volume(ctx, &mut ib, &iv);
        let mut index = 0;
        for _z in 0..v.size_z {
            for x in 0..v.size_x {
                for y in 0..v.size_y {
                    out[index] = ib[iv.index(x, y, 0)];
                    index += 1;
                }
            }
        }
        ctx.release(ib);
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, _: i32) -> f32 {
        self.input.sample_value(ctx, x, y, self.z)
    }
}

pub(crate) struct FindTopSurfaceSampler {
    pub density: SamplerRef,
    pub upper: SamplerRef,
    pub lower: i32,
    pub cell_height: i32,
}

impl FindTopSurfaceSampler {
    fn find_surface_from(&self, ctx: Ctx, x: i32, z: i32, upper: f32) -> i32 {
        let top = floor_f32(upper / self.cell_height as f32).wrapping_mul(self.cell_height);
        if top <= self.lower {
            return self.lower;
        }
        let mut probe = top;
        while probe >= self.lower {
            if self.density.sample_value(ctx, x, probe, z) > 0.0 {
                return probe;
            }
            probe -= self.cell_height;
        }
        self.lower
    }
}

impl Sampler for FindTopSurfaceSampler {
    fn sample_volume(&self, ctx: Ctx, out: &mut [f32], v: &DensityVolume) {
        assert!(v.size_y == 1, "Cannot sample with sizeY other than one");
        self.upper.sample_volume(ctx, out, v);
        let mut index = 0;
        for z in 0..v.size_z {
            let bz = v.block_z(z);
            for x in 0..v.size_x {
                let bx = v.block_x(x);
                let upper = out[index];
                out[index] = self.find_surface_from(ctx, bx, bz, upper) as f32;
                index += 1;
            }
        }
    }
    fn sample_value(&self, ctx: Ctx, x: i32, y: i32, z: i32) -> f32 {
        let upper = self.upper.sample_value(ctx, x, y, z);
        self.find_surface_from(ctx, x, z, upper) as f32
    }
}

pub(crate) fn map_unary(
    input: SamplerRef,
    f: impl Fn(f32) -> f32 + Send + Sync + 'static,
) -> SamplerRef {
    Arc::new(MapSampler { input, f })
}

pub(crate) fn signum_f(x: f32) -> f32 {
    signum(x)
}
