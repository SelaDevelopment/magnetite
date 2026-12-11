// Game side of the command Server trait that reads and writes world data as methods on Game.

use crate::game::{Game, GameEntity};
use magnetite_command::server::SlotHolder;
use magnetite_entity::{Vec3, spawned};
use magnetite_entity::{item_from_nbt, item_to_nbt};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::SetPlayerInventory;
use magnetite_protocol::types::ItemStack;
use magnetite_world::ChunkPos;

/// Player slot names that are not ranges.
const ARMOR: [(&str, usize); 4] = [("feet", 36), ("legs", 37), ("chest", 38), ("head", 39)];

impl Game {
    // Shared read of an entity while no stage runs.
    fn peek(&self, id: i32) -> Option<&GameEntity> {
        // Safe because commands run in the main window while no stage touches entities.
        unsafe { self.entities.get_shared(id) }
    }

    /// Height of a heightmap in a column, one above the topmost matching block.
    pub(crate) fn cmd_height(&self, map: &str, x: i32, z: i32) -> Option<i32> {
        let cell = self.chunks.get(&ChunkPos::new(x >> 4, z >> 4))?;
        // Safe because commands run in the main window while no stage holds chunks.
        let chunk = unsafe { cell.get() };
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let hit = |state: u32| {
            use magnetite_data::blocks::{Fluid, fluid, is_air_state, is_solid};
            let name = || magnetite_block::state::name(state);
            match map {
                "world_surface" | "world_surface_wg" => !is_air_state(state),
                "ocean_floor" | "ocean_floor_wg" => is_solid(state),
                "motion_blocking" => is_solid(state) || fluid(state) != Fluid::None,
                "motion_blocking_no_leaves" => {
                    (is_solid(state) || fluid(state) != Fluid::None) && !name().ends_with("_leaves")
                }
                _ => false,
            }
        };
        let bottom = chunk.min_y();
        for (si, s) in chunk.sections.iter().enumerate().rev() {
            if s.is_empty() {
                continue;
            }
            for y in (0..16).rev() {
                if hit(s.get(lx, y, lz)) {
                    return Some(bottom + (si * 16 + y) as i32 + 1);
                }
            }
        }
        Some(bottom)
    }

    /// Block state at a position, none when the chunk is not loaded.
    pub(crate) fn cmd_block(&self, pos: [i32; 3]) -> Option<u32> {
        let cell = self.chunks.get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))?;
        // Safe because commands run in the main window while no stage holds chunks.
        let chunk = unsafe { cell.get() };
        Some(chunk.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize))
    }

    /// Biome id at a block position.
    pub(crate) fn cmd_biome_at(&self, pos: [i32; 3]) -> Option<String> {
        crate::world_tick::biome_at(&self.chunks, pos).map(|b| b.name.clone())
    }

    /// Replaces the saved data of a non player entity, keeping its identity.
    pub(crate) fn cmd_set_entity_nbt(&mut self, id: i32, tag: &Compound) -> bool {
        let Some(e) = self.entities.get(id) else {
            return false;
        };
        if e.is_player() {
            return false;
        }
        let (kind, uuid, chunk, spawn_tick) = (e.kind.name, e.uuid, e.chunk, e.spawn_tick);
        let (vehicle, passengers, rider) = (e.vehicle, e.passengers.clone(), e.player_rider);
        let (dim, age) = (e.dim, e.age);
        let mut meta = e.meta.clone();
        let pos = magnetite_entity::nbt::entity_pos(tag).unwrap_or(e.pos);
        let mut tag = tag.clone();
        tag.shift_remove("UUID");
        let Some(mut fresh) = magnetite_entity::nbt::entity_from_nbt(kind, pos, &tag, id) else {
            return false;
        };
        crate::storage::resolve_cloud_potion(&mut fresh, &tag);
        let mut n: GameEntity = spawned(fresh);
        for v in n.meta.values() {
            meta.set(v.index, v.value.clone());
        }
        n.meta = meta;
        // A display restarts its interpolation on every load, like the forced vanilla set.
        if kind.ends_with("_display") {
            n.meta.touch(
                magnetite_data::entity_data::display::DATA_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS_ID
                    .index,
            );
        }
        n.uuid = uuid;
        n.chunk = chunk;
        n.spawn_tick = spawn_tick;
        n.vehicle = vehicle;
        n.passengers = passengers;
        n.player_rider = rider;
        n.dim = dim;
        n.age = age;
        n.needs_sync = true;
        n.sync_velocity = true;
        let Some(slot) = self.entities.get_mut(id) else {
            return false;
        };
        *slot = n;
        self.rehome(id);
        if let (Some(state), Some(p)) = (
            self.entities.get(id).map(|e| e.pub_state()),
            self.entities.published(id),
        ) {
            p.publish(&state);
        }
        true
    }

    /// Spawns an entity and loads saved data into it.
    pub(crate) fn cmd_summon_with(
        &mut self,
        kind: &str,
        pos: [f64; 3],
        nbt: &Compound,
    ) -> Option<i32> {
        if nbt.is_empty() {
            return self.summon(kind, pos);
        }
        let info = magnetite_data::entities::by_name(kind)?;
        if !info.summonable || pos.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let p = Vec3::from_array(pos);
        let mut tag = nbt.clone();
        tag.shift_remove("Pos");
        let id = self.entities.reserve_id();
        let mut e = magnetite_entity::nbt::entity_from_nbt(info.name, p, &tag, id)?;
        crate::storage::resolve_cloud_potion(&mut e, &tag);
        // Items and projectiles fire their own event when they join the world.
        if !self.summon_allowed(&e, pos)
            || (!crate::spawn_hooks::own_event(info.name)
                && crate::plugin_events::spawn(
                    info.name,
                    pos,
                    crate::plugin_events::reason::COMMAND,
                    Some(self.dims.active),
                ))
        {
            return None;
        }
        let id = self.add_entity(spawned(e));
        self.entities.get(id)?;
        self.summoned(id, info.name, pos);
        if let Some(Tag::List(l)) = tag.get("Tags") {
            let set = l
                .iter()
                .filter_map(Tag::as_str)
                .map(str::to_owned)
                .collect();
            if let Some(u) = self.entities.get(id).map(|e| e.uuid) {
                self.world.cmd.set_tags(u, set);
            }
        }
        Some(id)
    }

    /// Concrete slot names for a slot or wildcard.
    pub(crate) fn cmd_slot_names(&self, holder: &SlotHolder, spec: &str) -> Option<Vec<String>> {
        let all = self.all_slots(holder)?;
        if let Some(prefix) = spec.strip_suffix('*') {
            if !prefix.ends_with('.') {
                return None;
            }
            let list: Vec<String> = all.into_iter().filter(|n| n.starts_with(prefix)).collect();
            return (!list.is_empty()).then_some(list);
        }
        all.iter().any(|n| n == spec).then(|| vec![spec.to_owned()])
    }

    fn all_slots(&self, holder: &SlotHolder) -> Option<Vec<String>> {
        let range = |p: &'static str, n: usize| (0..n).map(move |i| format!("{p}.{i}"));
        match holder {
            SlotHolder::Entity(id) => {
                let e = self.peek(*id)?;
                e.player()?;
                let mut v: Vec<String> = range("container", 36).collect();
                v.extend(range("hotbar", 9));
                v.extend(range("inventory", 27));
                v.extend(ARMOR.iter().map(|(n, _)| format!("armor.{n}")));
                v.extend([
                    "weapon".into(),
                    "weapon.mainhand".into(),
                    "weapon.offhand".into(),
                ]);
                Some(v)
            }
            SlotHolder::Block(p) => {
                let size = self.container_size(*p)?;
                Some(range("container", size).collect())
            }
        }
    }

    fn container_size(&self, pos: [i32; 3]) -> Option<usize> {
        let cell = self.chunks.get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))?;
        // Safe because commands run in the main window while no stage holds chunks.
        let chunk = unsafe { cell.get() };
        let be = chunk
            .block_entities
            .get(&magnetite_world::local_key(pos[0], pos[1], pos[2]))?;
        Some(
            match be.kind.strip_prefix("minecraft:").unwrap_or(&be.kind) {
                "chest" | "trapped_chest" | "barrel" | "shulker_box" => 27,
                "dispenser" | "dropper" | "crafter" => 9,
                "hopper" | "brewing_stand" => 5,
                "furnace" | "smoker" | "blast_furnace" => 3,
                "chiseled_bookshelf" => 6,
                "lectern" | "decorated_pot" => 1,
                _ => return None,
            },
        )
    }

    fn player_index(&self, id: i32, slot: &str) -> Option<usize> {
        let p = self.peek(id)?.player()?;
        let num = |pre: &str, max: usize| {
            slot.strip_prefix(pre)
                .and_then(|n| n.parse::<usize>().ok())
                .filter(|n| *n < max)
        };
        if let Some(n) = num("hotbar.", 9) {
            return Some(n);
        }
        if let Some(n) = num("inventory.", 27) {
            return Some(9 + n);
        }
        if let Some(n) = num("container.", 36) {
            return Some(n);
        }
        if let Some(n) = slot.strip_prefix("armor.") {
            return ARMOR.iter().find(|(a, _)| *a == n).map(|(_, i)| *i);
        }
        match slot {
            "weapon" | "weapon.mainhand" => Some(p.inventory.selected),
            "weapon.offhand" => Some(40),
            _ => None,
        }
    }

    /// Saved form of the stack in a slot.
    pub(crate) fn cmd_get_slot(&self, holder: &SlotHolder, slot: &str) -> Option<Compound> {
        match holder {
            SlotHolder::Entity(id) => {
                let i = self.player_index(*id, slot)?;
                let s = &self.peek(*id)?.player()?.inventory.slots[i];
                Some(if s.is_empty() {
                    Compound::new()
                } else {
                    item_to_nbt(s)
                })
            }
            SlotHolder::Block(p) => {
                let n: usize = slot.strip_prefix("container.")?.parse().ok()?;
                if n >= self.container_size(*p)? {
                    return None;
                }
                let cell = self.chunks.get(&ChunkPos::new(p[0] >> 4, p[2] >> 4))?;
                // Safe because commands run in the main window while no stage holds chunks.
                let chunk = unsafe { cell.get() };
                let be = chunk
                    .block_entities
                    .get(&magnetite_world::local_key(p[0], p[1], p[2]))?;
                let found = match be.data.get("Items") {
                    Some(Tag::List(l)) => l
                        .iter()
                        .filter_map(Tag::as_compound)
                        .find(|c| c.get("Slot").and_then(Tag::as_i64) == Some(n as i64)),
                    _ => None,
                };
                Some(found.map_or_else(Compound::new, |c| {
                    let mut c = c.clone();
                    c.shift_remove("Slot");
                    c
                }))
            }
        }
    }

    /// Puts a stack into a slot.
    pub(crate) fn cmd_put_slot(
        &mut self,
        holder: &SlotHolder,
        slot: &str,
        item: Option<&Compound>,
    ) -> bool {
        let stack = match item {
            Some(c) if !c.is_empty() => match item_from_nbt(c) {
                Some(s) => s,
                None => return false,
            },
            _ => ItemStack::empty(),
        };
        match holder {
            SlotHolder::Entity(id) => {
                let Some(i) = self.player_index(*id, slot) else {
                    return false;
                };
                let Some(p) = self.entities.get_mut(*id).and_then(|e| e.player_mut()) else {
                    return false;
                };
                p.inventory.slots[i] = stack.clone();
                p.host.inventory.lock()[i] = stack.clone();
                p.link.send(&SetPlayerInventory {
                    slot: i as i32,
                    item: stack,
                });
                true
            }
            SlotHolder::Block(p) => {
                let Some(n) = slot
                    .strip_prefix("container.")
                    .and_then(|n| n.parse::<usize>().ok())
                else {
                    return false;
                };
                if self.container_size(*p).is_none_or(|s| n >= s) {
                    return false;
                }
                let Some(cell) = self.chunks.get(&ChunkPos::new(p[0] >> 4, p[2] >> 4)) else {
                    return false;
                };
                // Safe because commands run in the main window while no stage holds chunks.
                let chunk = unsafe { cell.get_mut() };
                let Some(be) = chunk
                    .block_entities
                    .get_mut(&magnetite_world::local_key(p[0], p[1], p[2]))
                else {
                    return false;
                };
                let mut list = match be.data.shift_remove("Items") {
                    Some(Tag::List(l)) => l,
                    _ => Vec::new(),
                };
                list.retain(|t| {
                    t.as_compound()
                        .and_then(|c| c.get("Slot"))
                        .and_then(Tag::as_i64)
                        != Some(n as i64)
                });
                if !stack.is_empty() {
                    let mut c = item_to_nbt(&stack);
                    c.insert("Slot".into(), Tag::Byte(n as i8));
                    list.push(Tag::Compound(c));
                }
                if !list.is_empty() {
                    be.data.insert("Items".into(), Tag::List(list));
                }
                chunk.unsaved = true;
                true
            }
        }
    }

    /// Gives a stack to a player and drops what does not fit.
    pub(crate) fn cmd_give_stack(&mut self, player: i32, item: &Compound) -> bool {
        let Some(stack) = item_from_nbt(item) else {
            return false;
        };
        let Some(e) = self.entities.get_mut(player) else {
            return false;
        };
        let pos = e.pos;
        let rest = crate::containers::give(e, stack);
        if !rest.is_empty() {
            self.drop_stack([pos.x, pos.y + 1.3, pos.z], rest);
        }
        true
    }

    /// Drops a stack as an item entity.
    pub(crate) fn drop_stack(&mut self, pos: [f64; 3], stack: ItemStack) {
        let eid = self.entities.reserve_id();
        let it = magnetite_entity::new_item(
            eid,
            Vec3::from_array(pos),
            stack,
            None,
            10,
            magnetite_entity::entity_rng(),
        );
        self.add_entity(spawned(it));
    }
}

impl Game {
    /// Mounts an entity on another one with the checks of the ride command.
    pub(crate) fn cmd_mount(&mut self, passenger: i32, vehicle: i32) -> Result<(), &'static str> {
        let (Some(p), Some(v)) = (self.peek(passenger), self.peek(vehicle)) else {
            return Err("commands.ride.mount.failure.generic");
        };
        if p.vehicle.is_some() {
            return Err("commands.ride.already_riding");
        }
        if v.is_player() {
            return Err("commands.ride.mount.failure.cant_ride_players");
        }
        let mut cur = Some(vehicle);
        while let Some(c) = cur {
            if c == passenger {
                return Err("commands.ride.mount.failure.loop");
            }
            cur = self.peek(c).and_then(|e| e.vehicle);
        }
        if p.dim != v.dim {
            return Err("commands.ride.mount.failure.wrong_dimension");
        }
        if v.passengers.len() >= v.max_passengers() {
            return Err("commands.ride.mount.failure.too_many_passengers");
        }
        crate::vehicles::apply(
            self,
            magnetite_entity::VehicleOp::Mount {
                passenger,
                vehicle,
                force: false,
            },
        );
        if self.entities.get(passenger).and_then(|e| e.vehicle) == Some(vehicle) {
            Ok(())
        } else {
            Err("commands.ride.mount.failure.generic")
        }
    }

    /// Makes an entity leave its vehicle.
    pub(crate) fn cmd_dismount(&mut self, passenger: i32) -> bool {
        if self
            .entities
            .get(passenger)
            .is_none_or(|e| e.vehicle.is_none())
        {
            return false;
        }
        crate::vehicles::apply(self, magnetite_entity::VehicleOp::Dismount { passenger });
        true
    }

    /// Plays the default arm swing for the entity and its trackers, like the swing command.
    pub(crate) fn cmd_swing(&mut self, id: i32, offhand: bool) {
        let empty = magnetite_protocol::types::ItemStack::empty();
        let packet = crate::combat::swing_packet(id, u8::from(offhand), &empty, true);
        let bytes = std::sync::Arc::new(magnetite_protocol::Packet::to_bytes(&packet));
        if let Some(v) = self.views.get(&id) {
            v.link.send(&packet);
        }
        self.outbox.push(crate::view::Outgoing::Tracking(id, bytes));
    }

    /// Starts or ends a spectator camera like ServerPlayer.setCamera, false when the target is gone.
    pub(crate) fn cmd_spectate(&mut self, player: i32, target: Option<i32>) -> bool {
        let at = match target {
            Some(t) => match self.peek(t).filter(|e| e.is_alive() && !e.removed) {
                Some(e) => Some((e.dim, [e.pos.x, e.pos.y, e.pos.z])),
                None => return false,
            },
            None => None,
        };
        let old = self
            .peek(player)
            .and_then(|e| e.player())
            .and_then(|p| p.camera);
        if old == target {
            return true;
        }
        if let Some((dim, pos)) = at {
            if dim == self.dim_of(player) {
                self.teleport_entity(player, Vec3::from_array(pos));
            } else {
                // The camera may sit in another dimension, the player follows it there.
                let rot = self.peek(player).map(|e| [e.yaw, e.pitch]);
                if !self.teleport_dimension(player, crate::dimension::name(dim), pos, rot) {
                    return false;
                }
            }
        }
        let Some(p) = self.entities.get_mut(player).and_then(|e| e.player_mut()) else {
            return false;
        };
        p.camera = target;
        p.link.send(&magnetite_protocol::packets::play::SetCamera {
            camera_id: target.unwrap_or(player),
        });
        true
    }
}

impl Game {
    /// Sets biomes of the quart cells in a region, returns how many changed.
    pub(crate) fn cmd_fill_biome(
        &mut self,
        min: [i32; 3],
        max: [i32; 3],
        biome: &str,
        filter: Option<&str>,
    ) -> Result<i32, &'static str> {
        let Some(id) = magnetite_data::biomes::id_of(biome) else {
            return Err("argument.resource.invalid_type");
        };
        let table = magnetite_worldgen::biome::BiomeTable::get();
        let wanted = |cur: u32| -> bool {
            let Some(f) = filter else { return true };
            let name = &table.info(cur).name;
            match f.strip_prefix('#') {
                Some(t) => magnetite_command::cond::in_tag("worldgen/biome", t, name),
                None => crate::cmd_host::norm_id(f) == *name,
            }
        };
        let mut touched: Vec<ChunkPos> = Vec::new();
        for cz in (min[2] >> 4)..=(max[2] >> 4) {
            for cx in (min[0] >> 4)..=(max[0] >> 4) {
                if !self.chunks.contains_key(&ChunkPos::new(cx, cz)) {
                    return Err("argument.pos.unloaded");
                }
            }
        }
        let mut count = 0;
        for qy in (min[1] >> 2)..=(max[1] >> 2) {
            for qz in (min[2] >> 2)..=(max[2] >> 2) {
                for qx in (min[0] >> 2)..=(max[0] >> 2) {
                    let (x, y, z) = (qx << 2, qy << 2, qz << 2);
                    let pos = ChunkPos::new(x >> 4, z >> 4);
                    let Some(cell) = self.chunks.get(&pos) else {
                        continue;
                    };
                    // Safe because commands run in the main window while no stage holds chunks.
                    let chunk = unsafe { cell.get_mut() };
                    let Some(si) = chunk.section_index(y) else {
                        continue;
                    };
                    let s = &mut chunk.sections[si];
                    let idx = ((((y & 15) >> 2) << 4) | (((z & 15) >> 2) << 2) | ((x & 15) >> 2))
                        as usize;
                    let cur = s.biomes.get(idx);
                    if wanted(cur) && cur != id {
                        count += 1;
                        s.biomes.set(idx, id);
                        chunk.unsaved = true;
                        chunk.clear_packet();
                        if !touched.contains(&pos) {
                            touched.push(pos);
                        }
                    }
                }
            }
        }
        if count == 0 {
            return Err("commands.fillbiome.no_changes");
        }
        let mut entries = Vec::new();
        for pos in &touched {
            let Some(cell) = self.chunks.get(pos) else {
                continue;
            };
            // Safe because commands run in the main window while no stage holds chunks.
            let chunk = unsafe { cell.get() };
            let mut buf = Vec::new();
            for s in &chunk.sections {
                s.biomes.write(&mut buf);
            }
            entries.push(magnetite_protocol::packets::play::ChunkBiomeData {
                x: pos.x,
                z: pos.z,
                buffer: magnetite_protocol::types::ByteArray(buf),
            });
        }
        let packet = magnetite_protocol::packets::play::ChunksBiomes { chunks: entries };
        for v in self.views.values() {
            v.link.send(&packet);
        }
        Ok(count)
    }
}

/// Id with the minecraft namespace added.
pub(crate) fn norm_id(s: &str) -> String {
    if s.contains(':') {
        s.to_owned()
    } else {
        format!("minecraft:{s}")
    }
}

impl Game {
    /// Finds the nearest structure, biome or point of interest, none when there is none.
    pub(crate) fn cmd_locate(
        &self,
        kind: &str,
        id: &str,
        origin: [i32; 3],
    ) -> Option<([i32; 3], String)> {
        match kind {
            "structure" => self.locate_structure(id, origin),
            "biome" => self.locate_biome(id, origin),
            _ => self.locate_poi(id, origin),
        }
    }

    fn locate_structure(&self, id: &str, origin: [i32; 3]) -> Option<([i32; 3], String)> {
        let cg = self.chunkgen.as_ref()?;
        locate_structure_in(cg.generator(), id, origin)
    }

    fn locate_biome(&self, id: &str, origin: [i32; 3]) -> Option<([i32; 3], String)> {
        let cg = self.chunkgen.as_ref()?;
        let g = cg.generator();
        let ok = |name: &str| match id.strip_prefix('#') {
            Some(t) => magnetite_command::cond::in_tag("worldgen/biome", t, name),
            None => name == id,
        };
        let ys = [origin[1], 64, 0];
        for ring in 0..=200i32 {
            let r = ring * 32;
            let mut dx = -r;
            while dx <= r {
                let edge_x = dx == -r || dx == r;
                let mut dz = -r;
                while dz <= r {
                    let (x, z) = (origin[0] + dx, origin[2] + dz);
                    for y in ys {
                        let b = g.biome_at(x >> 2, y >> 2, z >> 2);
                        if ok(&b.name) {
                            return Some(([x, y, z], b.name.to_string()));
                        }
                    }
                    dz += if edge_x { 32 } else { (2 * r).max(32) };
                }
                dx += 32;
            }
        }
        None
    }

    // The closest point of interest of a type or tag within 256 blocks, from the poi index.
    fn locate_poi(&self, id: &str, origin: [i32; 3]) -> Option<([i32; 3], String)> {
        let wanted = |t: &magnetite_data::poi::PoiType| match id.strip_prefix('#') {
            Some(tag) => magnetite_command::cond::in_tag("point_of_interest_type", tag, &t.name),
            None => t.name == norm_id(id),
        };
        let r = self.dims.cur.pois.find_closest(wanted, origin, 256)?;
        Some((r.pos, r.kind.name.clone()))
    }
}

/// An attacker with its gear and luck, for the loot of the kill it makes.
pub(crate) fn killer_gear(e: &mut GameEntity) -> magnetite_entity::loot::KillerGear {
    magnetite_entity::loot::KillerGear {
        luck: crate::survival::state(e).map_or(0.0, |s| s.attrs.value("luck") as f32),
        entity: loot_entity(e),
    }
}

// An entity as loot conditions see it, a player with its inventory gear and flight.
fn loot_entity(e: &GameEntity) -> magnetite_entity::loot::LootEntity {
    let mut out = e.loot_entity();
    if let Some(p) = e.player() {
        let inv = &p.inventory;
        out.equipment = [
            ("mainhand", inv.selected),
            ("offhand", 40),
            ("feet", 36),
            ("legs", 37),
            ("chest", 38),
            ("head", 39),
        ]
        .into_iter()
        .filter_map(|(name, i)| Some((name, inv.slots.get(i)?.clone())))
        .collect();
        out.moving.flying = p.host.flags.load(std::sync::atomic::Ordering::Relaxed)
            & crate::host::flag::FLYING
            != 0;
    }
    out
}

impl Game {
    /// Rolls a loot table for the loot command, as saved item stacks.
    pub(crate) fn cmd_loot(
        &mut self,
        table: &str,
        req: &magnetite_command::server::LootReq,
    ) -> Vec<Compound> {
        use magnetite_command::server::LootReq;
        use magnetite_entity::{LootContext, Rng, roll_loot};
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        let mut rng = Rng::new(seed);
        let short = table.strip_prefix("minecraft:").unwrap_or(table).to_owned();
        let stacks: Vec<ItemStack> = match req {
            LootReq::Plain { .. } | LootReq::Fish { .. } => {
                roll_loot(&short, &LootContext::default(), &mut rng)
            }
            LootReq::Entity { id, killer, .. } => {
                let Some(target) = self.ent(*id) else {
                    return Vec::new();
                };
                let this = loot_entity(target);
                let origin = target.pos.to_array();
                // Like the loot command, the source entity kills with magic and no luck.
                let attacker = killer.and_then(|k| self.ent(k)).map(loot_entity);
                let attack = magnetite_entity::loot::LootAttack {
                    damage: "minecraft:magic".into(),
                    source: None,
                    direct: None,
                    player: attacker.clone().filter(|a| a.kind == "minecraft:player"),
                    direct_attacker: attacker.clone(),
                    attacker,
                };
                let ctx = LootContext {
                    killed_by_player: attack.player.is_some(),
                    this: Some(&this),
                    origin: Some(origin),
                    ..Default::default()
                };
                magnetite_entity::loot::roll_kill_loot(
                    &short,
                    &ctx,
                    &magnetite_entity::loot::LootExtra::default(),
                    &attack,
                    &mut rng,
                )
            }
            LootReq::Block { pos, tool } => {
                let Some(state) = self.cmd_block(*pos) else {
                    return Vec::new();
                };
                let tool = tool.as_ref().and_then(item_from_nbt);
                let be = self
                    .chunks
                    .get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
                    .and_then(|cell| {
                        // Safe because commands run in the main window while no stage holds chunks.
                        let chunk = unsafe { cell.get() };
                        chunk
                            .block_entities
                            .get(&magnetite_world::local_key(pos[0], pos[1], pos[2]))
                            .cloned()
                    });
                let params = magnetite_block::loot::LootParams {
                    tool: tool.as_ref(),
                    entity: true,
                    explosion_radius: None,
                    be: be.as_ref(),
                };
                self.with_level(|l| magnetite_block::loot::drops_with(l, state, *pos, &params))
            }
        };
        stacks
            .iter()
            .filter(|s| !s.is_empty())
            .map(item_to_nbt)
            .collect()
    }
}

impl Game {
    /// Handles the game rule screen packets of an operator, queued as internal command lines.
    pub(crate) fn client_rules(&mut self, id: i32, line: &str) {
        use magnetite_command::rules::{GameRules, index_of};
        let Some(v) = self.views.get(&id) else { return };
        let (uuid, name) = (v.link.uuid(), v.link.profile.name.clone());
        if self.lists.lock().level(uuid) < 2 {
            tracing::warn!("Player {name} tried to use game rules without permission");
            return;
        }
        if line == "gamerules" {
            let packet = magnetite_protocol::packets::play::GameRuleValues {
                values: self.world.cmd.rules.all_text(),
            };
            if let Some(v) = self.views.get(&id) {
                v.link.send(&packet);
            }
            return;
        }
        let Some((key, raw)) = line
            .strip_prefix("setrule ")
            .and_then(|r| r.split_once(' '))
        else {
            return;
        };
        let Some(i) = index_of(key) else {
            tracing::warn!("Received request to set unknown game rule: {key}");
            return;
        };
        let Some(value) = GameRules::parse(i, raw) else {
            return;
        };
        self.world.cmd.rules.set(i, value);
        let short = key.strip_prefix("minecraft:").unwrap_or(key);
        crate::survival::rules::set_rule(short, &value.text());
        let msg = magnetite_command::lang::tr(
            "commands.gamerule.set",
            vec![
                magnetite_text::Component::text(short),
                magnetite_text::Component::text(value.text()),
            ],
        );
        let ops: Vec<i32> = self
            .views
            .iter()
            .filter(|(_, v)| self.lists.lock().level(v.link.uuid()) > 0)
            .map(|(id, _)| *id)
            .collect();
        for op in ops {
            if let Some(v) = self.views.get(&op) {
                v.link.send(&magnetite_protocol::packets::play::SystemChat {
                    message: msg.clone(),
                    overlay: false,
                });
            }
        }
    }
}

/// Queues the game rule packets of a client for the main window.
pub(crate) fn rule_packet(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>, id: i32, body: &[u8]) {
    use magnetite_data::packets::play::serverbound as sb;
    use magnetite_protocol::Decode;
    use magnetite_protocol::packets::play::{ClientCommand, ClientCommandKind, SetGameRule};
    match id {
        sb::SET_GAME_RULE => {
            if let Ok(p) = SetGameRule::decode(&mut &body[..]) {
                for (k, v) in p.entries.into_iter().take(256) {
                    ctx.shared
                        .commands
                        .push((ctx.id, format!("\u{1}setrule {k} {v}")));
                }
            }
        }
        sb::CLIENT_COMMAND => {
            if let Ok(c) = ClientCommand::decode(&mut &body[..])
                && matches!(c.action, ClientCommandKind::RequestGamerules)
            {
                ctx.shared
                    .commands
                    .push((ctx.id, "\u{1}gamerules".to_owned()));
            }
        }
        _ => {}
    }
}

impl Game {
    /// Places a feature, structure or template for the place command, errors with a language key.
    pub(crate) fn cmd_place(
        &mut self,
        op: &magnetite_command::server::PlaceOp,
    ) -> Result<(), &'static str> {
        use magnetite_command::server::PlaceOp;
        match op {
            PlaceOp::Feature { id, pos } => {
                let short = id.strip_prefix("minecraft:").unwrap_or(id);
                if magnetite_data::files::data(&format!("worldgen/feature/{short}.json")).is_none()
                {
                    return Err("commands.place.feature.invalid");
                }
                let c = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
                self.place_loaded(
                    ChunkPos::new(c.x - 1, c.z - 1),
                    ChunkPos::new(c.x + 1, c.z + 1),
                )?;
                if self.place_feature(id, *pos) {
                    Ok(())
                } else {
                    Err("commands.place.feature.failed")
                }
            }
            PlaceOp::Structure { id, pos } => self.place_structure(id, *pos),
            PlaceOp::Jigsaw {
                pool,
                target,
                depth,
                pos,
            } => self.place_jigsaw(pool, target, *depth, *pos),
            PlaceOp::Template {
                id,
                pos,
                rotation,
                mirror,
                integrity,
                seed,
            } => self.place_template_cmd(id, *pos, *rotation, *mirror, *integrity, *seed),
        }
    }

    // Vanilla PlaceCommand.checkLoaded asks for y zero, so a world without y zero never passes.
    fn place_loaded(&self, a: ChunkPos, b: ChunkPos) -> Result<(), &'static str> {
        let zero = crate::dimension::in_build_height(self.dims.active, 0);
        for x in a.x.min(b.x)..=a.x.max(b.x) {
            for z in a.z.min(b.z)..=a.z.max(b.z) {
                if !zero || !self.chunks.contains_key(&ChunkPos::new(x, z)) {
                    return Err("argument.pos.unloaded");
                }
            }
        }
        Ok(())
    }

    fn place_structure(&mut self, id: &str, pos: [i32; 3]) -> Result<(), &'static str> {
        use magnetite_worldgen::random::{Random, WorldgenRandom};
        use magnetite_worldgen::structure::StructureGenerator;
        use magnetite_worldgen::structure::level::Placed;
        let Some(cg) = self.chunkgen.as_ref() else {
            return Err("commands.place.structure.failed");
        };
        let sg = StructureGenerator::new(cg.generator());
        let Some(index) = sg.defs().structure_index(id) else {
            return Err("commands.place.structure.invalid");
        };
        let (cx, cz) = (pos[0] >> 4, pos[2] >> 4);
        // Vanilla places the structure whatever the biome is.
        let Some(start) = sg.generate_start_in(index, cx, cz, false) else {
            return Err("commands.place.structure.failed");
        };
        let (b, mut touched) = (start.bbox, Vec::new());
        self.place_loaded(
            ChunkPos::new(b.min_x >> 4, b.min_z >> 4),
            ChunkPos::new(b.max_x >> 4, b.max_z >> 4),
        )?;
        for z in (b.min_z >> 4)..=(b.max_z >> 4) {
            for x in (b.min_x >> 4)..=(b.max_x >> 4) {
                touched.push(ChunkPos::new(x, z));
            }
        }
        let mut out = Placed::default();
        let mut random = WorldgenRandom::new(Random::new(false, 0));
        for p in &touched {
            let Some(cell) = self.chunks.get(p) else {
                continue;
            };
            // Safe because commands run in the main window while no stage holds chunks.
            let chunk = unsafe { cell.get_mut() };
            sg.place_start(&start, chunk, &sg, &mut random, &mut out);
            chunk.unsaved = true;
        }
        self.finish_placed(&touched, out);
        Ok(())
    }

    // Assembles a template pool at the position and places every piece into the loaded chunks.
    fn place_jigsaw(
        &mut self,
        pool: &str,
        target: &str,
        depth: i32,
        pos: [i32; 3],
    ) -> Result<(), &'static str> {
        use magnetite_worldgen::random::{Random, WorldgenRandom};
        use magnetite_worldgen::structure::StructureGenerator;
        use magnetite_worldgen::structure::level::Placed;
        if magnetite_worldgen::structure::jigsaw::load_pool(pool).is_none() {
            return Err("commands.place.jigsaw.invalid");
        }
        let here = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
        self.place_loaded(here, here)?;
        let Some(cg) = self.chunkgen.as_ref() else {
            return Err("commands.place.jigsaw.failed");
        };
        let sg = StructureGenerator::new(cg.generator());
        let seed = magnetite_entity::entity_rng().next_long();
        let Some(start) = sg.jigsaw_at(pool, target, depth, (pos[0], pos[1], pos[2]), seed) else {
            return Err("commands.place.jigsaw.failed");
        };
        let b = start.bbox;
        let mut touched = Vec::new();
        for z in (b.min_z >> 4)..=(b.max_z >> 4) {
            for x in (b.min_x >> 4)..=(b.max_x >> 4) {
                if self.chunks.contains_key(&ChunkPos::new(x, z)) {
                    touched.push(ChunkPos::new(x, z));
                }
            }
        }
        let mut out = Placed::default();
        let mut random = WorldgenRandom::new(Random::new(false, seed));
        for p in &touched {
            let Some(cell) = self.chunks.get(p) else {
                continue;
            };
            // Safe because commands run in the main window while no stage holds chunks.
            let chunk = unsafe { cell.get_mut() };
            sg.place_start(&start, chunk, &sg, &mut random, &mut out);
            chunk.unsaved = true;
        }
        self.finish_placed(&touched, out);
        Ok(())
    }

    fn place_template_cmd(
        &mut self,
        id: &str,
        pos: [i32; 3],
        rotation: u8,
        mirror: u8,
        integrity: f32,
        seed: Option<i64>,
    ) -> Result<(), &'static str> {
        use magnetite_worldgen::random::Random;
        use magnetite_worldgen::structure::level::Placed;
        use magnetite_worldgen::structure::place::{Settings, place_template};
        use magnetite_worldgen::structure::template::Template;
        use magnetite_worldgen::structure::{Mirror, Rotation, StructureGenerator};
        let Some(t) = Template::load(id) else {
            return Err("commands.place.template.invalid");
        };
        // Vanilla checks the unrotated size from the position only.
        let far = [pos[0] + t.size.0, pos[2] + t.size.2];
        self.place_loaded(
            ChunkPos::new(pos[0] >> 4, pos[2] >> 4),
            ChunkPos::new(far[0] >> 4, far[1] >> 4),
        )?;
        let Some(cg) = self.chunkgen.as_ref() else {
            return Err("commands.place.template.invalid");
        };
        let sg = StructureGenerator::new(cg.generator());
        let rot = match rotation {
            1 => Rotation::Cw90,
            2 => Rotation::Cw180,
            3 => Rotation::Ccw90,
            _ => Rotation::None,
        };
        let mir = match mirror {
            1 => Mirror::LeftRight,
            2 => Mirror::FrontBack,
            _ => Mirror::None,
        };
        let at = (pos[0], pos[1], pos[2]);
        let b = t.bounding_box(at, rot, (0, 0, 0), mir);
        let mut touched = Vec::new();
        for z in (b.min_z >> 4)..=(b.max_z >> 4) {
            for x in (b.min_x >> 4)..=(b.max_x >> 4) {
                if self.chunks.contains_key(&ChunkPos::new(x, z)) {
                    touched.push(ChunkPos::new(x, z));
                }
            }
        }
        let mut settings = Settings {
            rotation: rot,
            mirror: mir,
            pivot: (0, 0, 0),
            processors: Vec::new(),
            waterlogging: false,
            known_shape: false,
            ignore_entities: false,
        };
        if integrity < 1.0 {
            settings.processors = magnetite_worldgen::structure::place::load_processors(
                &serde_json::json!({"processors": [
                    {"processor_type": "minecraft:block_rot", "integrity": integrity}
                ]}),
            );
        }
        let mut out = Placed::default();
        let mut random = Random::new(false, seed.unwrap_or(0));
        for p in &touched {
            let Some(cell) = self.chunks.get(p) else {
                continue;
            };
            // Safe because commands run in the main window while no stage holds chunks.
            let chunk = unsafe { cell.get_mut() };
            let chunk_box = sg.writable_box(*p);
            let mut level =
                magnetite_worldgen::structure::level::Level::new(&sg, chunk, &sg, &mut out);
            place_template(&mut level, &mut random, &t, at, at, &settings, &chunk_box);
            chunk.unsaved = true;
        }
        self.finish_placed(&touched, out);
        Ok(())
    }

    // Stores block entities and entities of a placement, then relights and resends the chunks.
    pub(crate) fn finish_placed(
        &mut self,
        touched: &[ChunkPos],
        out: magnetite_worldgen::structure::level::Placed,
    ) {
        for be in out.block_entities {
            let (x, y, z) = be.pos;
            let Some(cell) = self.chunks.get(&ChunkPos::new(x >> 4, z >> 4)) else {
                continue;
            };
            // Safe because commands run in the main window while no stage holds chunks.
            let chunk = unsafe { cell.get_mut() };
            let mut data = be.nbt.clone();
            for k in ["id", "x", "y", "z"] {
                data.shift_remove(k);
            }
            chunk.set_block_entity(x, y, z, magnetite_world::BlockEntity { kind: be.id, data });
        }
        for (p, s) in out.spill {
            self.set_block_with_light([p.0, p.1, p.2], s);
        }
        for e in out.entities {
            let nbt = e.nbt.unwrap_or_default();
            self.cmd_summon_with(
                &e.id,
                [
                    f64::from(e.pos.0) + 0.5,
                    f64::from(e.pos.1),
                    f64::from(e.pos.2) + 0.5,
                ],
                &nbt,
            );
        }
        for p in touched {
            if let Some(c) = self.chunks.get(p) {
                // Safe because commands run in the main window while no stage holds chunks.
                unsafe { c.get_mut() }.clear_packet();
            }
        }
        self.light_added(touched);
        for v in self.views.values_mut() {
            for p in touched {
                v.resend_chunk(*p);
            }
        }
    }
}

/// Nearest structure of a name or tag around a block, any thread may call it.
pub(crate) fn locate_structure_in(
    generator: &magnetite_worldgen::WorldGenerator,
    id: &str,
    origin: [i32; 3],
) -> Option<([i32; 3], String)> {
    use magnetite_worldgen::structure::StructureGenerator;
    let sg = StructureGenerator::new(generator);
    let names: Vec<String> = match id.strip_prefix('#') {
        Some(tag) => magnetite_data::files::list("worldgen/structure/")
            .iter()
            .filter_map(|p| p.strip_prefix("worldgen/structure/")?.strip_suffix(".json"))
            .map(|n| format!("minecraft:{n}"))
            .filter(|n| magnetite_command::cond::in_tag("worldgen/structure", tag, n))
            .collect(),
        None => vec![id.to_owned()],
    };
    let mut best: Option<(f64, [i32; 3], String)> = None;
    for n in names {
        if let Some((x, z)) = sg.locate(&n, (origin[0], origin[2]), 100) {
            let d = f64::from(x - origin[0]).powi(2) + f64::from(z - origin[2]).powi(2);
            if best.as_ref().is_none_or(|b| d < b.0) {
                best = Some((d, [x, origin[1], z], n));
            }
        }
    }
    best.map(|(_, p, n)| (p, n))
}

#[cfg(test)]
#[path = "loot_trial_tests.rs"]
mod loot_trial_tests;

#[cfg(test)]
#[path = "bounds_tests.rs"]
pub(crate) mod bounds_tests;
