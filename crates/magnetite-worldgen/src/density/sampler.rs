use super::DensityVolume;
use std::sync::Arc;

/// A compiled density function that can fill volumes or answer single points.
pub trait Sampler: Send + Sync {
    /// Fills a buffer with one value per sample of the volume.
    fn sample_volume(&self, ctx: &mut SamplerContext, out: &mut [f32], volume: &DensityVolume);
    /// Value at one block position.
    fn sample_value(&self, ctx: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32;
}

/// A shared compiled sampler.
pub type SamplerRef = Arc<dyn Sampler>;

/// Which user supplied sampler a context bound function reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextKey {
    /// Structure terrain adaptation.
    Beardifier,
    BlendAlpha,
    BlendOffset,
}

#[derive(Default)]
pub(crate) struct CacheCell {
    pub volume: Option<DensityVolume>,
    pub buffer: Option<Vec<f32>>,
    pub key: Option<(i32, i32, i32)>,
    pub value: f32,
}

thread_local! {
    // Scratch buffers kept per thread so big volumes are not allocated for every chunk.
    static SPARE: std::cell::RefCell<Vec<Vec<f32>>> = const { std::cell::RefCell::new(Vec::new()) };
}

const SPARE_LIMIT: usize = 24;

fn take_spare() -> Vec<Vec<f32>> {
    SPARE.with(|s| std::mem::take(&mut *s.borrow_mut()))
}

/// Frees the spare buffers of this thread.
pub(crate) fn forget_spare() {
    SPARE.with(|s| *s.borrow_mut() = Vec::new());
}

impl Drop for SamplerContext {
    fn drop(&mut self) {
        let mut pool = std::mem::take(&mut self.pool);
        if let Some(caches) = self.caches.take() {
            pool.extend(caches.into_iter().filter_map(|c| c.buffer));
        }
        pool.sort_by_key(|b| std::cmp::Reverse(b.capacity()));
        pool.truncate(SPARE_LIMIT);
        SPARE.with(|s| {
            let mut spare = s.borrow_mut();
            if spare.len() < pool.len() {
                *spare = pool;
            }
        });
    }
}

/// Mutable state used while sampling.
pub struct SamplerContext {
    user: [Option<SamplerRef>; 3],
    blender: Option<Arc<crate::blending::Blender>>,
    caches: Option<Vec<CacheCell>>,
    pool: Vec<Vec<f32>>,
}

impl SamplerContext {
    /// Context without caches.
    pub fn uncached() -> Self {
        Self {
            user: [None, None, None],
            blender: None,
            caches: None,
            pool: Vec::new(),
        }
    }

    /// Context with caches enabled.
    pub fn with_caches() -> Self {
        Self {
            user: [None, None, None],
            blender: None,
            caches: Some(Vec::new()),
            pool: take_spare(),
        }
    }

    /// Installs a user sampler.
    pub fn set_user(&mut self, key: ContextKey, sampler: SamplerRef) {
        self.user[key as usize] = Some(sampler);
    }

    pub(crate) fn user(&self, key: ContextKey) -> Option<SamplerRef> {
        self.user[key as usize].clone()
    }

    /// Installs the blender that blend density functions read.
    pub fn set_blender(&mut self, blender: Option<Arc<crate::blending::Blender>>) {
        self.blender = blender;
    }

    /// The blender of the chunk being sampled.
    pub fn blender(&self) -> Option<&Arc<crate::blending::Blender>> {
        self.blender.as_ref()
    }

    /// Takes a scratch buffer of exactly this size.
    pub fn acquire(&mut self, size: usize) -> Vec<f32> {
        let mut best: Option<usize> = None;
        for (i, b) in self.pool.iter().enumerate() {
            if b.capacity() >= size && best.is_none_or(|j| self.pool[j].capacity() > b.capacity()) {
                best = Some(i);
            }
        }
        let mut buf = match best {
            Some(i) => self.pool.swap_remove(i),
            None => Vec::with_capacity(size),
        };
        buf.resize(size, 0.0);
        buf
    }

    /// Returns a scratch buffer.
    pub fn release(&mut self, buf: Vec<f32>) {
        self.pool.push(buf);
    }

    pub(crate) fn caches_enabled(&self) -> bool {
        self.caches.is_some()
    }

    pub(crate) fn cell(&mut self, id: usize) -> &mut CacheCell {
        let caches = self.caches.as_mut().expect("caches enabled");
        while caches.len() <= id {
            caches.push(CacheCell {
                value: f32::NAN,
                ..CacheCell::default()
            });
        }
        &mut caches[id]
    }
}

/// Fills a volume by sampling every point.
pub fn sample_volume_naive(
    sampler: &dyn Sampler,
    ctx: &mut SamplerContext,
    out: &mut [f32],
    volume: &DensityVolume,
) {
    let mut index = 0;
    for x in 0..volume.size_x {
        let bx = volume.block_x(x);
        for z in 0..volume.size_z {
            let bz = volume.block_z(z);
            for y in 0..volume.size_y {
                out[index] = sampler.sample_value(ctx, bx, volume.block_y(y), bz);
                index += 1;
            }
        }
    }
}
