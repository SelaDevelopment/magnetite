// Bees entering hives, honey and bees leaving again, stored in the hive block entity.

use crate::game::Game;
use magnetite_nbt::{Compound, Tag};
use magnetite_world::{ChunkPos, local_key};

const MAX_BEES: usize = 3;

/// Bees a hive takes, a plugin may change the number.
pub(crate) fn most_bees(be: &magnetite_world::BlockEntity) -> usize {
    be.data
        .get("Bukkit.MaxEntities")
        .and_then(Tag::as_i64)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n > 0)
        .unwrap_or(MAX_BEES)
}

/// True when a lit campfire within five blocks below smokes a hive.
pub(crate) fn smoked(pos: [i32; 3], block: impl Fn([i32; 3]) -> u32) -> bool {
    let lit = |s: u32| {
        magnetite_block::state::name(s).ends_with("campfire")
            && magnetite_block::state::flag(s, "lit")
    };
    for d in 1..=5 {
        let s = block([pos[0], pos[1] - d, pos[2]]);
        if lit(s) {
            return true;
        }
        // Anything in the four pixel wide middle column stops the smoke one block later.
        let blocked = magnetite_data::blocks::collision_boxes(s)
            .iter()
            .any(|b| b[0] < 0.625 && b[3] > 0.375 && b[2] < 0.625 && b[5] > 0.375);
        if blocked {
            return lit(block([pos[0], pos[1] - d - 1, pos[2]]));
        }
    }
    false
}

pub(crate) fn bees_of(be: &magnetite_world::BlockEntity) -> Vec<Tag> {
    match be.data.get("bees") {
        Some(Tag::List(l)) => l.clone(),
        _ => Vec::new(),
    }
}

impl Game {
    /// A bee flew into a hive, it joins the bees list of the block entity.
    pub(crate) fn hive_enter(&mut self, pos: [i32; 3], nectar: bool, data: Compound) {
        let key = local_key(pos[0], pos[1], pos[2]);
        let stored = self
            .chunks
            .get_mut(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
            .and_then(|c| {
                let chunk = c.inner_mut();
                let be = chunk.block_entities.get_mut(&key)?;
                let mut list = bees_of(be);
                if list.len() >= most_bees(be) {
                    return None;
                }
                let mut entry = Compound::new();
                entry.insert("entity_data".into(), Tag::Compound(data.clone()));
                entry.insert("ticks_in_hive".into(), Tag::Int(0));
                entry.insert(
                    "min_ticks_in_hive".into(),
                    Tag::Int(if nectar { 2400 } else { 600 }),
                );
                list.push(Tag::Compound(entry));
                be.data.insert("bees".into(), Tag::List(list));
                chunk.unsaved = true;
                Some(())
            })
            .is_some();
        if stored {
            self.spawners.hives.entry(pos).or_insert(0);
        } else {
            self.release_bee(pos, &data);
        }
    }

    // Puts a bee next to the hive in a free neighbour block.
    fn release_bee(&mut self, pos: [i32; 3], data: &Compound) -> Option<i32> {
        let free = [
            [0, 1, 0],
            [1, 0, 0],
            [-1, 0, 0],
            [0, 0, 1],
            [0, 0, -1],
            [0, -1, 0],
        ]
        .into_iter()
        .map(|d| [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]])
        .find(|&p| magnetite_data::blocks::is_air_state(self.bs(p)));
        let p = free?;
        let mut tag = data.clone();
        tag.insert(
            "Pos".into(),
            Tag::List(vec![
                Tag::Double(p[0] as f64 + 0.5),
                Tag::Double(p[1] as f64),
                Tag::Double(p[2] as f64 + 0.5),
            ]),
        );
        let id = self.entities.reserve_id();
        let e = magnetite_entity::nbt::entity_from_tag(&tag, id)?;
        Some(self.add_entity(magnetite_entity::spawned(e)))
    }

    // Empties the bee list of a hive and returns the saved bees.
    fn take_bees(&mut self, pos: [i32; 3]) -> Vec<Compound> {
        let key = local_key(pos[0], pos[1], pos[2]);
        let mut out: Vec<Compound> = Vec::new();
        if let Some(c) = self
            .chunks
            .get_mut(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
        {
            let chunk = c.inner_mut();
            if let Some(be) = chunk.block_entities.get_mut(&key) {
                for t in bees_of(be) {
                    if let Tag::Compound(c) = t
                        && let Some(Tag::Compound(d)) = c.get("entity_data")
                    {
                        out.push(d.clone());
                    }
                }
                if !out.is_empty() {
                    be.data.insert("bees".into(), Tag::List(Vec::new()));
                    chunk.unsaved = true;
                }
            }
        }
        out
    }

    /// Lets every bee out at any time for a plugin and returns their ids.
    pub(crate) fn empty_hive(&mut self, pos: [i32; 3]) -> Vec<i32> {
        let mut out = Vec::new();
        for bee in self.take_bees(pos) {
            match self.release_bee(pos, &bee) {
                Some(id) => out.push(id),
                // A bee without free air around the hive stays in it.
                None => {
                    let nectar = bee.get("HasNectar").and_then(Tag::as_i64) == Some(1);
                    self.hive_enter(pos, nectar, bee);
                }
            }
        }
        out
    }

    // The target event of a bee a player angered at its hive. None when cancelled.
    fn bee_target(&mut self, bee: i32, player: i32) -> Option<Option<i32>> {
        use magnetite_entity::entity_events::{Who, listening_target, reason, target_who};
        if !listening_target() {
            return Some(Some(player));
        }
        let me = Who::of(self.entities.get(bee)?);
        let next = Who::of(self.entities.get(player)?);
        match target_who(me, Some(next), reason::CLOSEST_PLAYER)? {
            Some(id) if id != player && self.entities.get(id).is_none() => None,
            now => Some(now),
        }
    }

    fn set_honey(&mut self, pos: [i32; 3], level: i32) {
        let s = magnetite_block::state::with_int(self.bs(pos), "honey_level", level);
        self.with_level(|l| {
            magnetite_block::set_block(l, pos, s, magnetite_block::flags::ALL);
        });
    }
}

impl Game {
    /// Lets every bee out of a hive whose honey was taken.
    pub(crate) fn release_hive(&mut self, pos: [i32; 3], player: Option<i32>) {
        let info = self.world_info();
        // Bees stay in at night and in rain, and when the front of the hive is blocked.
        if info.sky_darken >= 4 || info.raining {
            return;
        }
        let state = self.bs(pos);
        let front = magnetite_block::state::prop(state, "facing")
            .and_then(magnetite_block::Dir::from_name)
            .map(|d| magnetite_block::offset(pos, d));
        if front.is_some_and(|f| !magnetite_data::blocks::collision_boxes(self.bs(f)).is_empty()) {
            return;
        }
        let out = self.take_bees(pos);
        let smoked = smoked(pos, |p| self.bs(p));
        let at = player.and_then(|p| self.ent(p).map(|e| e.pos));
        for d in out {
            let Some(id) = self.release_bee(pos, &d) else {
                continue;
            };
            if smoked {
                continue;
            }
            if let (Some(p), Some(ppos)) = (player, at)
                && let Some(bee) = self.entities.get_mut(id)
                && bee.pos.distance_sqr(ppos) <= 16.0
                && bee.mob().is_some()
            {
                // The angry bee asks the target event about the player.
                let now = self.bee_target(id, p);
                if let Some(m) = self.entities.get_mut(id).and_then(|b| b.mob_mut())
                    && let Some(now) = now
                {
                    m.x.target = now;
                }
            }
        }
    }
}

/// Counts down the bees in known hives, finds hives that came with bees from worldgen.
pub(crate) fn tick(game: &mut Game) {
    if game.tick.is_multiple_of(600) {
        let mut found = Vec::new();
        for cell in game.chunks.values() {
            // Safe because this runs on the tick thread outside the stages.
            let chunk = unsafe { cell.get() };
            for (key, be) in &chunk.block_entities {
                if be.kind == "minecraft:beehive" && !bees_of(be).is_empty() {
                    found.push(chunk.key_pos(*key));
                }
            }
        }
        for p in found {
            game.spawners.hives.entry(p).or_insert(0);
        }
    }
    if !game.tick.is_multiple_of(20) || game.spawners.hives.is_empty() {
        return;
    }
    let day = game.world_info().sky_darken < 4 && !game.world_info().raining;
    let hives: Vec<[i32; 3]> = game.spawners.hives.keys().copied().collect();
    for pos in hives {
        let state = game.bs(pos);
        let honey = magnetite_block::state::int(state, "honey_level");
        game.spawners.hives.insert(pos, honey);
        let key = local_key(pos[0], pos[1], pos[2]);
        let mut out: Vec<Compound> = Vec::new();
        let mut left = 0;
        if let Some(c) = game
            .chunks
            .get_mut(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
        {
            let chunk = c.inner_mut();
            if let Some(be) = chunk.block_entities.get_mut(&key) {
                let mut keep = Vec::new();
                for t in bees_of(be) {
                    let Tag::Compound(mut c) = t else {
                        continue;
                    };
                    let ticks = c.get("ticks_in_hive").and_then(Tag::as_i64).unwrap_or(0) + 20;
                    let min = c
                        .get("min_ticks_in_hive")
                        .and_then(Tag::as_i64)
                        .unwrap_or(600);
                    if day && ticks >= min {
                        if let Some(Tag::Compound(d)) = c.get("entity_data") {
                            out.push(d.clone());
                        }
                    } else {
                        c.insert("ticks_in_hive".into(), Tag::Int(ticks as i32));
                        keep.push(Tag::Compound(c));
                    }
                }
                left = keep.len();
                // The bees that stay carry the time they spent so far.
                if left > 0 || !out.is_empty() {
                    be.data.insert("bees".into(), Tag::List(keep));
                }
                chunk.unsaved |= !out.is_empty();
            }
        }
        let released = out.len();
        for mut d in out {
            let nectar = d.get("HasNectar").and_then(Tag::as_i64) == Some(1);
            d.insert("HasNectar".into(), Tag::Byte(0));
            game.release_bee(pos, &d);
            if nectar && honey < 5 {
                game.set_honey(pos, honey + 1);
            }
        }
        if left == 0 && released == 0 {
            game.spawners.hives.remove(&pos);
        }
    }
}
