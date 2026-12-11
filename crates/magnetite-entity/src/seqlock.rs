#[cfg(loom)]
use loom::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};
#[cfg(not(loom))]
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};

/// Plain copy of an entity's public state.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PubState {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub on_ground: bool,
    pub chunk_x: i32,
    pub chunk_z: i32,
    /// Velocity X.
    pub vx: f64,
    /// Velocity Y.
    pub vy: f64,
    /// Velocity Z.
    pub vz: f64,
    /// Entity type registry id.
    pub kind: u32,
    /// False once dead or dying.
    pub alive: bool,
}

const WORDS: usize = 10;

/// Sequence locked public state. One writer, many readers, readers never block.
#[derive(Default)]
pub struct EntityPub {
    seq: AtomicU32,
    words: [AtomicU64; WORDS],
}

impl EntityPub {
    /// Publishes new state. Only the owning thread may call this.
    pub fn publish(&self, s: &PubState) {
        let seq = self.seq.load(Ordering::Relaxed);
        self.seq.store(seq.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        let w = &self.words;
        w[0].store(s.x.to_bits(), Ordering::Relaxed);
        w[1].store(s.y.to_bits(), Ordering::Relaxed);
        w[2].store(s.z.to_bits(), Ordering::Relaxed);
        w[3].store(
            (s.yaw.to_bits() as u64) << 32 | s.pitch.to_bits() as u64,
            Ordering::Relaxed,
        );
        w[4].store(
            (s.head_yaw.to_bits() as u64) << 32 | s.on_ground as u64,
            Ordering::Relaxed,
        );
        w[5].store(
            (s.chunk_x as u32 as u64) << 32 | s.chunk_z as u32 as u64,
            Ordering::Relaxed,
        );
        w[6].store(s.vx.to_bits(), Ordering::Relaxed);
        w[7].store(s.vy.to_bits(), Ordering::Relaxed);
        w[8].store(s.vz.to_bits(), Ordering::Relaxed);
        w[9].store((s.kind as u64) << 32 | s.alive as u64, Ordering::Relaxed);
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }

    /// Reads a consistent copy.
    pub fn read(&self) -> PubState {
        loop {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let w: [u64; WORDS] = std::array::from_fn(|i| self.words[i].load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == s1 {
                return PubState {
                    x: f64::from_bits(w[0]),
                    y: f64::from_bits(w[1]),
                    z: f64::from_bits(w[2]),
                    yaw: f32::from_bits((w[3] >> 32) as u32),
                    pitch: f32::from_bits(w[3] as u32),
                    head_yaw: f32::from_bits((w[4] >> 32) as u32),
                    on_ground: w[4] & 1 == 1,
                    chunk_x: (w[5] >> 32) as u32 as i32,
                    chunk_z: w[5] as u32 as i32,
                    vx: f64::from_bits(w[6]),
                    vy: f64::from_bits(w[7]),
                    vz: f64::from_bits(w[8]),
                    kind: (w[9] >> 32) as u32,
                    alive: w[9] & 1 == 1,
                };
            }
        }
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn roundtrip() {
        let p = EntityPub::default();
        let s = PubState {
            x: 1.5,
            y: -60.0,
            z: 3.25,
            yaw: 90.0,
            pitch: -10.0,
            head_yaw: 45.0,
            on_ground: true,
            chunk_x: -1,
            chunk_z: 7,
            vx: 0.25,
            vy: -0.08,
            vz: 0.0,
            kind: 30,
            alive: true,
        };
        p.publish(&s);
        assert_eq!(p.read(), s);
    }

    #[test]
    fn readers_see_whole_writes() {
        let p = Arc::new(EntityPub::default());
        let w = p.clone();
        let writer = std::thread::spawn(move || {
            for i in 0..200_000 {
                let v = i as f64;
                w.publish(&PubState {
                    x: v,
                    y: v,
                    z: v,
                    chunk_x: i,
                    chunk_z: i,
                    ..Default::default()
                });
            }
        });
        for _ in 0..200_000 {
            let s = p.read();
            assert!(
                s.x == s.y && s.y == s.z && s.chunk_x == s.chunk_z,
                "torn read {s:?}"
            );
        }
        writer.join().unwrap();
    }
}

#[cfg(all(test, loom))]
mod loom_tests {
    use super::*;
    use loom::sync::Arc;

    #[test]
    fn no_torn_reads() {
        loom::model(|| {
            let p = Arc::new(EntityPub::default());
            let w = p.clone();
            let t = loom::thread::spawn(move || {
                w.publish(&PubState {
                    x: 1.0,
                    y: 1.0,
                    ..Default::default()
                });
            });
            let s = p.read();
            assert_eq!(s.x, s.y);
            t.join().unwrap();
        });
    }
}
