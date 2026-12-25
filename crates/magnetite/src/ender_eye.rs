// Thrown eyes of ender and dolphins. Their structure search runs on a helper thread.

use crate::game::Game;
use crate::locating::{Search, Verdict, structures_named};
use crate::view::Outgoing;
use crossbeam::channel::{Receiver, Sender, unbounded};
use crossbeam::queue::SegQueue;
use magnetite_entity::gameevent::{Emission, GameEvent, Source};
use magnetite_entity::{Effect, Vec3, entity_rng, new_eye, sound_packet, spawned};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::LevelEvent;
use magnetite_protocol::types::{BlockPos, ItemStack};
use magnetite_worldgen::WorldGenerator;
use std::sync::Arc;

/// Structure tag of what an eye of ender finds.
const LOCATED: &str = "#minecraft:eye_of_ender_located";
/// Structure tag of what dolphins lead to.
const TREASURE: &str = "#minecraft:dolphin_located";
/// Answers kept by the helper.
const MEMO: usize = 64;

// Who waits for an answer.
#[derive(Debug, Clone, Copy)]
enum Asker {
    Thrower { player: i32, hand: u8 },
    Dolphin(i32),
}

struct Job {
    asker: Asker,
    dim: u8,
    search: Search,
    generator: Arc<WorldGenerator>,
}

// Answers by dimension and search.
type Memo = Vec<((u8, Search), Option<[i32; 3]>)>;

struct Found {
    asker: Asker,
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
                let t = key
                    .1
                    .run(&job.generator, |_, _, _| true)
                    .map(|(p, _)| [p[0], 0, p[2]]);
                if memo.len() >= MEMO {
                    memo.remove(0);
                }
                memo.push((key, t));
                t
            }
        };
        found.push(Found {
            asker: job.asker,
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
        self.search_for(Asker::Thrower { player, hand }, LOCATED, 100);
    }

    /// A dolphin that ate looks for treasure.
    pub(crate) fn find_treasure(&mut self, dolphin: i32) {
        self.search_for(Asker::Dolphin(dolphin), TREASURE, 50);
    }

    fn search_for(&mut self, asker: Asker, tag: &str, radius: i32) {
        let (Asker::Thrower { player: id, .. } | Asker::Dolphin(id)) = asker;
        let Some(e) = self.entities.get(id) else {
            return;
        };
        let origin = [
            e.pos.x.floor() as i32,
            e.pos.y.floor() as i32,
            e.pos.z.floor() as i32,
        ];
        // Without terrain generation there are no structures.
        let dim = self.dims.active;
        let Some(cg) = &self.chunkgen else {
            self.eyes.found.push(Found {
                asker,
                dim,
                target: None,
            });
            return;
        };
        let search = Search {
            names: structures_named(tag),
            origin,
            radius,
            unexplored: false,
        };
        let target = match search.ask() {
            Verdict::Refused => None,
            Verdict::Found(at, _) => Some([at[0], 0, at[2]]),
            Verdict::Run(search) => {
                self.eyes.send(Job {
                    asker,
                    dim,
                    search,
                    generator: cg.generator().clone(),
                });
                return;
            }
        };
        self.eyes.found.push(Found { asker, dim, target });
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
        let (player, hand) = match f.asker {
            Asker::Thrower { player, hand } => (player, hand),
            Asker::Dolphin(id) => {
                let mut fx = Vec::new();
                if let Some(e) = self.entities.get_mut(id) {
                    e.treasure_found(f.target, &mut fx);
                }
                self.apply_effects(fx);
                return;
            }
        };
        let Some(target) = f.target else {
            return;
        };
        let tick = self.tick;
        let Some(e) = self.entities.get_mut(player) else {
            return;
        };
        if !e.is_alive() || e.dim != f.dim {
            return;
        }
        let Some(slot) = hand_slot(e, hand) else {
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
        let Some(e) = self.entities.get_mut(player) else {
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
        let swing = crate::combat::swing_packet(player, hand, &held, false);
        crate::survival::send_self(e, &swing);
        fx.push(Effect::Tracking {
            id: player,
            packet: Arc::new(swing.to_bytes()),
        });
        let shot = Emission::new(GameEvent::ProjectileShoot, at.to_array());
        let shot = shot.by(Some(Source::by_id(player)));
        fx.push(Effect::GameEvent(Box::new(shot)));
        self.add_entity(spawned(eye));
        self.apply_effects(fx);
    }
}

/// Hands out the answers of finished searches.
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
