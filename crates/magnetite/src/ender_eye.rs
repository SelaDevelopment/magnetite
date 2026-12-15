// Thrown eyes of ender. The stronghold search runs on a helper thread.

use crate::game::Game;
use crate::locating::{Search, Verdict, structures_named};
use crate::view::Outgoing;
use crossbeam::channel::{Receiver, Sender, unbounded};
use crossbeam::queue::SegQueue;
use magnetite_entity::{Effect, Vec3, entity_rng, new_eye, sound_packet, spawned};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::LevelEvent;
use magnetite_protocol::types::{BlockPos, ItemStack};
use magnetite_worldgen::WorldGenerator;
use std::sync::Arc;

/// Structure tag of what an eye of ender finds.
const LOCATED: &str = "#minecraft:eye_of_ender_located";
/// Answers kept by the helper.
const MEMO: usize = 64;

struct Job {
    player: i32,
    hand: u8,
    dim: u8,
    search: Search,
    generator: &'static WorldGenerator,
}

// Answers by dimension and search.
type Memo = Vec<((u8, Search), Option<[i32; 3]>)>;

struct Found {
    player: i32,
    hand: u8,
    dim: u8,
    target: Option<[i32; 3]>,
}

/// Stronghold searches in flight and their answers.
#[derive(Default)]
pub(crate) struct EyeSearch {
    jobs: Option<Sender<Job>>,
    found: Arc<SegQueue<Found>>,
}

impl EyeSearch {
    fn send(&mut self, job: Job) {
        if self.jobs.is_none() {
            let (tx, rx) = unbounded();
            let found = self.found.clone();
            let started = std::thread::Builder::new()
                .name("eye-search".into())
                .spawn(move || search(rx, found));
            if started.is_ok() {
                self.jobs = Some(tx);
            }
        }
        if let Some(tx) = &self.jobs {
            let _ = tx.send(job);
        }
    }
}

// The helper thread ends when the game drops its sender.
fn search(rx: Receiver<Job>, found: Arc<SegQueue<Found>>) {
    let mut memo: Memo = Vec::new();
    while let Ok(job) = rx.recv() {
        let key = (job.dim, job.search);
        let target = match memo.iter().find(|m| m.0 == key) {
            Some(m) => m.1,
            None => {
                // The locate position sits at height zero.
                let t = key.1.run(job.generator).map(|(p, _)| [p[0], 0, p[2]]);
                if memo.len() >= MEMO {
                    memo.remove(0);
                }
                memo.push((key, t));
                t
            }
        };
        found.push(Found {
            player: job.player,
            hand: job.hand,
            dim: job.dim,
            target,
        });
    }
}

fn hand_slot(e: &crate::game::GameEntity, hand: u8) -> Option<usize> {
    let p = e.player()?;
    Some(if hand == 1 {
        magnetite_inventory::menu::OFFHAND
    } else {
        p.inventory.selected
    })
}

fn is_eye(stack: &ItemStack) -> bool {
    !stack.is_empty()
        && magnetite_data::item_components::info(stack.item)
            .is_some_and(|i| i.class == "EnderEyeItem")
}

impl Game {
    /// A player used an eye of ender in the air.
    pub(crate) fn eye_request(&mut self, player: i32, hand: u8) {
        let Some(e) = self.entities.get(player) else {
            return;
        };
        let origin = [
            e.pos.x.floor() as i32,
            e.pos.y.floor() as i32,
            e.pos.z.floor() as i32,
        ];
        // Without terrain generation there are no structures.
        let Some(cg) = &self.chunkgen else {
            return;
        };
        let dim = self.dims.active;
        let search = Search {
            names: structures_named(LOCATED),
            origin,
            radius: 100,
            unexplored: false,
        };
        let target = match search.ask() {
            Verdict::Refused => None,
            Verdict::Found(at, _) => Some([at[0], 0, at[2]]),
            Verdict::Run(search) => {
                self.eyes.send(Job {
                    player,
                    hand,
                    dim,
                    search,
                    generator: cg.generator(),
                });
                return;
            }
        };
        self.eyes.found.push(Found {
            player,
            hand,
            dim,
            target,
        });
    }

    /// Sends a level event that an entity asked for to players within sixty four blocks.
    pub(crate) fn entity_level_event(&mut self, event: i32, pos: [i32; 3], data: i32) {
        let packet = LevelEvent {
            kind: event,
            pos: BlockPos {
                x: pos[0],
                y: pos[1],
                z: pos[2],
            },
            data,
            global: false,
        };
        let at = Vec3::new(
            pos[0] as f64 + 0.5,
            pos[1] as f64 + 0.5,
            pos[2] as f64 + 0.5,
        );
        self.outbox
            .push(Outgoing::EventExcept(at, Arc::new(packet.to_bytes()), 0));
    }

    // Throws the eye toward the found stronghold.
    fn launch_eye(&mut self, f: &Found) {
        let Some(target) = f.target else {
            return;
        };
        let tick = self.tick;
        let Some(e) = self.entities.get_mut(f.player) else {
            return;
        };
        if !e.is_alive() || e.dim != f.dim {
            return;
        }
        let Some(slot) = hand_slot(e, f.hand) else {
            return;
        };
        let (held, creative) = match e.player() {
            Some(p) => (p.inventory.slots[slot].clone(), p.creative),
            None => return,
        };
        if !is_eye(&held) {
            return;
        }
        let height = f64::from(e.size().height);
        let feet = e.pos;
        let at = Vec3::new(feet.x, feet.y + height * 0.5, feet.z);
        let id = self.entities.reserve_id();
        let mut eye = new_eye(id, at, &held, entity_rng());
        eye.signal_eye(Vec3::new(
            target[0] as f64,
            target[1] as f64,
            target[2] as f64,
        ));
        let Some(e) = self.entities.get_mut(f.player) else {
            return;
        };
        let (dx, dz) = (feet.x - target[0] as f64, feet.z - target[2] as f64);
        let distance = (dx * dx + dz * dz).sqrt();
        crate::advancements::fire(e, "minecraft:used_ender_eye", || {
            vec![("distance", crate::advancements::Arg::Num(distance))]
        });
        let r = e.rng.next_float();
        let pitch = 0.33 + r * (0.5 - 0.33);
        let mut fx = Vec::new();
        if let Some(packet) = sound_packet(
            "minecraft:entity.ender_eye.launch",
            magnetite_entity::NEUTRAL,
            feet,
            1.0,
            pitch,
            tick as i64 ^ id as i64,
        ) {
            fx.push(Effect::Sound { pos: feet, packet });
        }
        if !creative {
            let mut left = held.clone();
            left.count -= 1;
            crate::mobs::set_slot(e, slot, left);
        }
        crate::stats::item(e, crate::stats::Kind::Used, held.item, 1);
        // The server decides this use.
        let swing = crate::combat::swing_packet(f.player, f.hand, &held, false);
        crate::survival::send_self(e, &swing);
        fx.push(Effect::Tracking {
            id: f.player,
            packet: Arc::new(swing.to_bytes()),
        });
        self.add_entity(spawned(eye));
        self.apply_effects(fx);
    }
}

/// Throws the eyes whose stronghold search finished.
pub(crate) fn tick(game: &mut Game) {
    if game.eyes.found.is_empty() {
        return;
    }
    let mut done = Vec::new();
    while let Some(f) = game.eyes.found.pop() {
        done.push(f);
    }
    let here = game.dims.active;
    for f in &done {
        if f.dim != game.dims.active && !game.enter(f.dim) {
            continue;
        }
        game.launch_eye(f);
    }
    game.enter(here);
}
