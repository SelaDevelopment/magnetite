// The upscale density function, which samples its input on a coarse grid and interpolates between cells.

use super::DensityVolume;
use super::sampler::{Sampler, SamplerContext, SamplerRef};
use crate::math::{floor_div, floor_mod, mth_cos};

/// How one axis of an upscale function fills the space between samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UpscaleMode {
    /// The value of the cell corner below.
    NearestNeighbor,
    /// Linear interpolation between two samples.
    Linear,
    /// Cosine eased interpolation between two samples.
    Cosine,
    /// Cubic interpolation through four samples.
    Cubic,
    /// Cubic b-spline smoothing over four samples.
    BSpline,
}

impl UpscaleMode {
    /// Mode by its data pack name.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "nearest_neighbor" => Self::NearestNeighbor,
            "interpolate_linear" => Self::Linear,
            "interpolate_cosine" => Self::Cosine,
            "interpolate_cubic" => Self::Cubic,
            "b_spline_cubic" => Self::BSpline,
            _ => return None,
        })
    }

    fn before(self) -> i32 {
        match self {
            Self::Cubic | Self::BSpline => 1,
            _ => 0,
        }
    }

    fn after(self) -> i32 {
        match self {
            Self::NearestNeighbor => 0,
            Self::Linear | Self::Cosine => 1,
            Self::Cubic | Self::BSpline => 2,
        }
    }

    fn exact_on_vertex(self) -> bool {
        self != Self::BSpline
    }

    fn sample_count(self) -> i32 {
        self.before() + 1 + self.after()
    }
}

/// One axis of an upscale function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UpscaleAxis {
    /// Interpolation mode.
    pub mode: UpscaleMode,
    /// Blocks per cell.
    pub cell: i32,
}

// How one axis of an output volume maps onto input cells.
#[derive(Debug, Clone, Copy)]
struct AxisPlan {
    mode: UpscaleMode,
    exact: bool,
    sample_count: i32,
    sample_min: i32,
    sample_step: i32,
    out_count: i32,
    min_out: i32,
    cell: i32,
}

impl AxisPlan {
    fn exactly_aligned(min: i32, size: i32, step: i32) -> Self {
        Self {
            mode: UpscaleMode::NearestNeighbor,
            exact: true,
            sample_count: size,
            sample_min: min,
            sample_step: step,
            out_count: size,
            min_out: 0,
            cell: 1,
        }
    }
}

impl UpscaleAxis {
    fn plan(&self, out_min: i32, out_size: i32, out_step: i32) -> Option<AxisPlan> {
        let cell = self.cell;
        let step = if out_size == 1 { cell } else { out_step };
        let out_max = out_min.wrapping_add((out_size - 1).wrapping_mul(step));
        let min_aligned = out_min % cell == 0;
        let max_aligned = out_max % cell == 0;
        if step % cell == 0 && min_aligned && self.mode.exact_on_vertex() {
            return Some(AxisPlan::exactly_aligned(out_min, out_size, step));
        }
        if cell % step != 0 {
            return None;
        }
        let min_cell = floor_div(out_min, cell);
        let max_cell = floor_div(out_max, cell);
        let min_sample = min_cell - self.mode.before();
        let back = i32::from(self.mode.exact_on_vertex() && max_aligned);
        let max_sample = max_cell + (self.mode.after() - back).max(0);
        let rel = min_cell.wrapping_mul(cell).wrapping_sub(out_min);
        let (min_out, cell_out) = if step != 1 && out_size != 1 {
            if rel % step != 0 {
                return None;
            }
            (rel / step, cell / step)
        } else {
            (rel, cell)
        };
        Some(AxisPlan {
            mode: self.mode,
            exact: false,
            sample_count: max_sample - min_sample + 1,
            sample_min: min_sample * cell,
            sample_step: cell,
            out_count: max_cell - min_cell + 1,
            min_out,
            cell: cell_out,
        })
    }
}

// Interpolation weights for one position inside a cell.
#[derive(Debug, Clone, Copy)]
struct Coef {
    c: [f32; 4],
    n: u8,
}

impl Coef {
    fn linear(alpha: f32) -> Self {
        Self {
            c: [1.0 - alpha, alpha, 0.0, 0.0],
            n: 2,
        }
    }

    fn cubic(c1: f32, c2: f32, c3: f32, c4: f32) -> Self {
        Self {
            c: [c1, c2, c3, c4],
            n: 4,
        }
    }

    fn compute(mode: UpscaleMode, a: f32) -> Self {
        let cube = |x: f32| x * x * x;
        let square = |x: f32| x * x;
        match mode {
            UpscaleMode::NearestNeighbor => Self {
                c: [1.0, 0.0, 0.0, 0.0],
                n: 1,
            },
            UpscaleMode::Linear => Self::linear(a),
            UpscaleMode::Cosine => {
                let eased = -(mth_cos((std::f32::consts::PI * a) as f64) - 1.0) / 2.0;
                Self::linear(eased)
            }
            UpscaleMode::Cubic => Self::cubic(
                -0.5 * cube(a) + square(a) - 0.5 * a,
                1.5 * cube(a) - 2.5 * square(a) + 1.0,
                -1.5 * cube(a) + 2.0 * square(a) + 0.5 * a,
                0.5 * cube(a) - 0.5 * square(a),
            ),
            UpscaleMode::BSpline => Self::cubic(
                cube(1.0 - a) / 6.0,
                (3.0 * cube(a) - 6.0 * square(a) + 4.0) / 6.0,
                (-3.0 * cube(a) + 3.0 * square(a) + 3.0 * a + 1.0) / 6.0,
                cube(a) / 6.0,
            ),
        }
    }

    fn table(cell: i32, mode: UpscaleMode) -> Vec<Coef> {
        (0..cell)
            .map(|i| Self::compute(mode, i as f32 / cell as f32))
            .collect()
    }

    fn apply(&self, s: &[f32], start: usize, stride: usize) -> f32 {
        let c = &self.c;
        match self.n {
            1 => s[start],
            2 => c[0] * s[start] + c[1] * s[start + stride],
            _ => {
                c[0] * s[start]
                    + c[1] * s[start + stride]
                    + c[2] * s[start + 2 * stride]
                    + c[3] * s[start + 3 * stride]
            }
        }
    }
}

// Interpolates sample cells for one set of modes and cell sizes.
#[derive(Debug)]
struct Upscaler {
    modes: [UpscaleMode; 3],
    cells: [i32; 3],
    count_x: usize,
    count_y: usize,
    count_z: usize,
    stride_x: usize,
    stride_z: usize,
    inv_y: f32,
    inv_z: f32,
    coef_x: Vec<Coef>,
    coef_y: Vec<Coef>,
    coef_z: Vec<Coef>,
}

const MAX_SAMPLES: usize = 64;

impl Upscaler {
    fn new(modes: [UpscaleMode; 3], cells: [i32; 3]) -> Self {
        let count_x = modes[0].sample_count() as usize;
        let count_y = modes[1].sample_count() as usize;
        let count_z = modes[2].sample_count() as usize;
        Self {
            modes,
            cells,
            count_x,
            count_y,
            count_z,
            stride_x: count_z * count_y,
            stride_z: count_y,
            inv_y: 1.0 / cells[1] as f32,
            inv_z: 1.0 / cells[2] as f32,
            coef_x: Coef::table(cells[0], modes[0]),
            coef_y: Coef::table(cells[1], modes[1]),
            coef_z: Coef::table(cells[2], modes[2]),
        }
    }

    fn matches(&self, x: &AxisPlan, y: &AxisPlan, z: &AxisPlan) -> bool {
        self.modes == [x.mode, y.mode, z.mode] && self.cells == [x.cell, y.cell, z.cell]
    }

    fn value(&self, xin: i32, yin: i32, zin: i32, buf: &[f32]) -> f32 {
        let mut sx = [0.0f32; 16];
        let cx = &self.coef_x[xin as usize];
        for (i, v) in sx.iter_mut().enumerate().take(self.stride_x) {
            *v = cx.apply(buf, i, self.stride_x);
        }
        let mut sz = [0.0f32; 4];
        let cz = &self.coef_z[zin as usize];
        for (i, v) in sz.iter_mut().enumerate().take(self.stride_z) {
            *v = cz.apply(&sx, i, self.stride_z);
        }
        self.coef_y[yin as usize].apply(&sz, 0, 1)
    }

    fn upscale(
        &self,
        [x, y, z]: [&AxisPlan; 3],
        out: &mut [f32],
        ov: &DensityVolume,
        cells: &[f32],
        cv: &DensityVolume,
    ) {
        let mut samples = [0.0f32; MAX_SAMPLES];
        let [cell_x, cell_y, cell_z] = self.cells;
        for cz in 0..z.out_count {
            let out_z = z.min_out + cz * cell_z;
            for cx in 0..x.out_count {
                let out_x = x.min_out + cx * cell_x;
                for ox in 0..self.count_x {
                    let sx = (cx + ox as i32).min(cv.size_x - 1);
                    for oz in 0..self.count_z {
                        let sz = (cz + oz as i32).min(cv.size_z - 1);
                        for oy in 0..self.count_y {
                            let sy = (oy as i32).min(cv.size_y - 1);
                            samples[ox * self.stride_x + oy + oz * self.stride_z] =
                                cells[cv.index(sx, sy, sz)];
                        }
                    }
                }
                self.fill_cell(out, ov, out_x, y.min_out, out_z, &samples);
                for cy in 1..y.out_count {
                    let out_y = y.min_out + cy * cell_y;
                    let last = self.count_y - 1;
                    let new_y = (cy + last as i32).min(cv.size_y - 1);
                    for ox in 0..self.count_x {
                        let sx = (cx + ox as i32).min(cv.size_x - 1);
                        for oz in 0..self.count_z {
                            let sz = (cz + oz as i32).min(cv.size_z - 1);
                            let col = ox * self.stride_x + oz * self.stride_z;
                            for oy in 1..self.count_y {
                                samples[col + oy - 1] = samples[col + oy];
                            }
                            samples[col + last] = cells[cv.index(sx, new_y, sz)];
                        }
                    }
                    self.fill_cell(out, ov, out_x, out_y, out_z, &samples);
                }
            }
        }
    }

    fn fill_cell(
        &self,
        out: &mut [f32],
        ov: &DensityVolume,
        cox: i32,
        coy: i32,
        coz: i32,
        samples: &[f32],
    ) {
        let [cell_x, cell_y, cell_z] = self.cells;
        let range = |cell: i32, o: i32, size: i32| {
            if cell == 1 {
                (0, 0)
            } else {
                (0.max(-o), cell.min(size - o) - 1)
            }
        };
        let (x0, x1) = range(cell_x, cox, ov.size_x);
        let (y0, y1) = range(cell_y, coy, ov.size_y);
        let (z0, z1) = range(cell_z, coz, ov.size_z);
        if x1 < x0 || y1 < y0 || z1 < z0 {
            return;
        }
        let mut index = ov.index(cox + x0, coy + y0, coz + z0);
        let mut sx = [0.0f32; 16];
        for x in x0..=x1 {
            let cx = &self.coef_x[x as usize];
            for (i, v) in sx.iter_mut().enumerate().take(self.stride_x) {
                *v = cx.apply(samples, i, self.stride_x);
            }
            self.fill_zy(out, &sx, (z0, z1), (y0, y1), index, ov.stride_z());
            index += ov.stride_x();
        }
    }

    fn fill_zy(
        &self,
        out: &mut [f32],
        samples: &[f32],
        (z0, z1): (i32, i32),
        ys: (i32, i32),
        mut index: usize,
        stride_z: usize,
    ) {
        let mut sz = [0.0f32; 4];
        if self.modes[2] == UpscaleMode::Linear && self.modes[1] == UpscaleMode::NearestNeighbor {
            let v0 = samples[0];
            let step = (samples[1] - v0) * self.inv_z;
            for z in z0..=z1 {
                sz[0] = v0 + step * z as f32;
                self.fill_y(out, &sz, ys, index);
                index += stride_z;
            }
        } else {
            for z in z0..=z1 {
                let cz = &self.coef_z[z as usize];
                for (i, v) in sz.iter_mut().enumerate().take(self.stride_z) {
                    *v = cz.apply(samples, i, self.stride_z);
                }
                self.fill_y(out, &sz, ys, index);
                index += stride_z;
            }
        }
    }

    fn fill_y(&self, out: &mut [f32], samples: &[f32], (y0, y1): (i32, i32), index: usize) {
        let dst = &mut out[index..index + (y1 - y0 + 1) as usize];
        match self.modes[1] {
            UpscaleMode::NearestNeighbor => dst.fill(samples[0]),
            UpscaleMode::Linear => {
                let v0 = samples[0];
                let step = (samples[1] - v0) * self.inv_y;
                for (o, y) in dst.iter_mut().zip(y0..) {
                    *o = v0 + step * y as f32;
                }
            }
            _ => {
                for (o, y) in dst.iter_mut().zip(y0..) {
                    *o = self.coef_y[y as usize].apply(samples, 0, 1);
                }
            }
        }
    }
}

/// Upscale sampler for any mix of modes.
pub(crate) struct UpscaleSampler {
    input: SamplerRef,
    axes: [UpscaleAxis; 3],
    point: Upscaler,
}

impl UpscaleSampler {
    pub fn new(input: SamplerRef, axes: [UpscaleAxis; 3]) -> Self {
        let point = Upscaler::new(
            [axes[0].mode, axes[1].mode, axes[2].mode],
            [axes[0].cell, axes[1].cell, axes[2].cell],
        );
        Self { input, axes, point }
    }

    fn plans(&self, v: &DensityVolume) -> Option<[AxisPlan; 3]> {
        Some([
            self.axes[0].plan(v.min_x, v.size_x, v.step_x)?,
            self.axes[1].plan(v.min_y, v.size_y, v.step_y)?,
            self.axes[2].plan(v.min_z, v.size_z, v.step_z)?,
        ])
    }

    fn sample_planned(
        &self,
        ctx: &mut SamplerContext,
        out: &mut [f32],
        v: &DensityVolume,
        [x, y, z]: [AxisPlan; 3],
    ) {
        if x.exact && y.exact && z.exact {
            self.input.sample_volume(ctx, out, v);
            return;
        }
        let cv = DensityVolume::new(
            x.sample_count,
            y.sample_count,
            z.sample_count,
            x.sample_min,
            y.sample_min,
            z.sample_min,
            x.sample_step,
            y.sample_step,
            z.sample_step,
        );
        let mut cells = ctx.acquire(cv.size());
        self.input.sample_volume(ctx, &mut cells, &cv);
        if self.point.matches(&x, &y, &z) {
            self.point.upscale([&x, &y, &z], out, v, &cells, &cv);
        } else {
            let up = Upscaler::new([x.mode, y.mode, z.mode], [x.cell, y.cell, z.cell]);
            up.upscale([&x, &y, &z], out, v, &cells, &cv);
        }
        ctx.release(cells);
    }
}

impl Sampler for UpscaleSampler {
    fn sample_volume(&self, ctx: &mut SamplerContext, out: &mut [f32], v: &DensityVolume) {
        if let Some(plans) = self.plans(v) {
            self.sample_planned(ctx, out, v, plans);
            return;
        }
        let bv = DensityVolume::unit(
            (v.size_x - 1) * v.step_x + 1,
            (v.size_y - 1) * v.step_y + 1,
            (v.size_z - 1) * v.step_z + 1,
            v.min_x,
            v.min_y,
            v.min_z,
        );
        let plans = self
            .plans(&bv)
            .expect("block volumes always have an upscale plan");
        let mut blocks = ctx.acquire(bv.size());
        self.sample_planned(ctx, &mut blocks, &bv, plans);
        for x in 0..v.size_x {
            for z in 0..v.size_z {
                for y in 0..v.size_y {
                    out[v.index(x, y, z)] =
                        blocks[bv.index(x * v.step_x, y * v.step_y, z * v.step_z)];
                }
            }
        }
        ctx.release(blocks);
    }

    fn sample_value(&self, ctx: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let [ax, ay, az] = self.axes;
        let xin = floor_mod(x, ax.cell);
        let yin = floor_mod(y, ay.cell);
        let zin = floor_mod(z, az.cell);
        if xin == 0
            && ax.mode.exact_on_vertex()
            && yin == 0
            && ay.mode.exact_on_vertex()
            && zin == 0
            && az.mode.exact_on_vertex()
        {
            return self.input.sample_value(ctx, x, y, z);
        }
        let vol = DensityVolume::new(
            ax.mode.sample_count(),
            ay.mode.sample_count(),
            az.mode.sample_count(),
            x - xin - ax.mode.before() * ax.cell,
            y - yin - ay.mode.before() * ay.cell,
            z - zin - az.mode.before() * az.cell,
            ax.cell,
            ay.cell,
            az.cell,
        );
        let mut buf = ctx.acquire(vol.size());
        self.input.sample_volume(ctx, &mut buf, &vol);
        let r = self.point.value(xin, yin, zin, &buf);
        ctx.release(buf);
        r
    }
}

/// Upscale sampler that repeats the value of each cell corner.
pub(crate) struct NearestSampler {
    pub input: SamplerRef,
    pub cells: [i32; 3],
}

impl NearestSampler {
    fn cell_volume(&self, v: &DensityVolume) -> DensityVolume {
        let [cx, cy, cz] = self.cells;
        let (min_x, min_y, min_z) = (
            floor_div(v.min_x, cx),
            floor_div(v.min_y, cy),
            floor_div(v.min_z, cz),
        );
        let (max_x, max_y, max_z) = (
            floor_div(v.max_block_x(), cx),
            floor_div(v.max_block_y(), cy),
            floor_div(v.max_block_z(), cz),
        );
        DensityVolume::new(
            max_x - min_x + 1,
            max_y - min_y + 1,
            max_z - min_z + 1,
            min_x * cx,
            min_y * cy,
            min_z * cz,
            cx,
            cy,
            cz,
        )
    }
}

impl Sampler for NearestSampler {
    fn sample_volume(&self, ctx: &mut SamplerContext, out: &mut [f32], v: &DensityVolume) {
        let [cx, cy, cz] = self.cells;
        if v.fits_on_grid(cx, cy, cz) {
            self.input.sample_volume(ctx, out, v);
            return;
        }
        let cv = self.cell_volume(v);
        let mut cells = ctx.acquire(cv.size());
        self.input.sample_volume(ctx, &mut cells, &cv);
        let first_x = floor_mod(v.min_x, cx);
        let first_y = floor_mod(v.min_y, cy);
        let first_z = floor_mod(v.min_z, cz);
        let mut index = 0;
        let mut cell_x = 0;
        let mut x_in = first_x;
        for _ in 0..v.size_x {
            let mut cell_z = 0;
            let mut z_in = first_z;
            for _ in 0..v.size_z {
                let mut y_in = first_y;
                let mut cell_index = cv.index(cell_x, 0, cell_z);
                let mut value = cells[cell_index];
                for _ in 0..v.size_y {
                    if y_in >= cy {
                        let step = y_in / cy;
                        cell_index += step as usize;
                        y_in -= step * cy;
                        value = cells[cell_index];
                    }
                    out[index] = value;
                    index += 1;
                    y_in += v.step_y;
                }
                z_in += v.step_z;
                if z_in >= cz {
                    let step = z_in / cz;
                    cell_z += step;
                    z_in -= step * cz;
                }
            }
            x_in += v.step_x;
            if x_in >= cx {
                let step = x_in / cx;
                cell_x += step;
                x_in -= step * cx;
            }
        }
        ctx.release(cells);
    }

    fn sample_value(&self, ctx: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let [cx, cy, cz] = self.cells;
        self.input.sample_value(
            ctx,
            floor_div(x, cx) * cx,
            floor_div(y, cy) * cy,
            floor_div(z, cz) * cz,
        )
    }
}

/// Builds the sampler of an upscale function.
pub(crate) fn upscale_sampler(input: SamplerRef, axes: [UpscaleAxis; 3]) -> SamplerRef {
    if axes.iter().all(|a| a.mode == UpscaleMode::NearestNeighbor) {
        std::sync::Arc::new(NearestSampler {
            input,
            cells: [axes[0].cell, axes[1].cell, axes[2].cell],
        })
    } else {
        std::sync::Arc::new(UpscaleSampler::new(input, axes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_align_with_cells() {
        let axis = UpscaleAxis {
            mode: UpscaleMode::Linear,
            cell: 4,
        };
        let p = axis.plan(0, 16, 1).unwrap();
        assert!(!p.exact);
        assert_eq!(
            (p.sample_count, p.sample_min, p.out_count, p.min_out, p.cell),
            (5, 0, 4, 0, 4)
        );
        let p = axis.plan(0, 4, 4).unwrap();
        assert!(p.exact);
        assert!(axis.plan(1, 4, 3).is_none());
    }

    #[test]
    fn linear_coefficients_sum_to_one() {
        for c in Coef::table(8, UpscaleMode::Linear) {
            assert_eq!(c.c[0] + c.c[1], 1.0);
        }
    }
}
