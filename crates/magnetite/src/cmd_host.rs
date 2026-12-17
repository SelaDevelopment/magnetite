// Game side of the command Server trait that reads and writes world data as methods on Game.

use crate::game::{Game, GameEntity};
use crate::plugin_events::Dropped;
use magnetite_command::server::SlotHolder;
use magnetite_entity::birth::{Birth, SpawnReason};
use magnetite_entity::fresh::Fresh;
use magnetite_entity::{Body, Vec3, spawned};
use magnetite_entity::{item_from_nbt, item_to_nbt};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_world::{ChunkPos, height};

// Owner of the slots of a command holder.
fn owner_of(holder: &SlotHolder) -> magnetite_entity::slot_source::SlotOwner {
    match holder {
        SlotHolder::Entity(id) => magnetite_entity::slot_source::SlotOwner::Entity(*id),
        SlotHolder::Block(p) => magnetite_entity::slot_source::SlotOwner::Block(*p),
    }
}

// Number of a slot name that names one slot.
fn single_slot(name: &str) -> Option<i32> {
    match magnetite_entity::slot_source::slot_range(name)?.as_slice() {
        [n] => Some(*n),
        _ => None,
    }
}

/// Height of a heightmap in a column of a chunk.
pub(crate) fn column_height(chunk: &magnetite_world::Chunk, map: &str, x: i32, z: i32) -> i32 {
    let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
    let bit = match map {
        "world_surface" | "world_surface_wg" => height::SURFACE,
        "ocean_floor" | "ocean_floor_wg" => height::FLOOR,
        "motion_blocking" => height::MOTION,
        "motion_blocking_no_leaves" => height::NO_LEAVES,
        _ => 0,
    };
    let flags = magnetite_world::heightmap_flags();
    let hit = |state: u32| flags[state as usize] & bit != 0;
    let bottom = chunk.min_y();
    for (si, s) in chunk.sections.iter().enumerate().rev() {
        if s.is_empty() {
            continue;
        }
        for y in (0..16).rev() {
            if hit(s.get(lx, y, lz)) {
                return bottom + (si * 16 + y) as i32 + 1;
            }
        }
    }
    bottom
}

impl Game {
    // Shared read of an entity while no stage runs.
    fn peek(&self, id: i32) -> Option<&GameEntity> {
        // Safe because commands run in the main window while no stage touches entities.
        unsafe { self.entities.get_shared(id) }
    }

    /// Height of a heightmap in a column.
    pub(crate) fn cmd_height(&self, map: &str, x: i32, z: i32) -> Option<i32> {
        let cell = self.chunks.get(&ChunkPos::new(x >> 4, z >> 4))?;
        // Safe because commands run in the main window while no stage holds chunks.
        Some(column_height(unsafe { cell.get() }, map, x, z))
    }

    /// Block state at a position.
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

    /// Replaces the saved data of a non player entity.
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
        // A display restarts its interpolation on every load.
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
        // A turtle reads its home before it gets to its place.
        if info.name == "minecraft:turtle" && !tag.contains_key("home_pos") {
            let at = magnetite_entity::nbt::entity_pos(nbt)
                .map_or([0; 3], |p| p.to_array().map(|c| c.floor() as i32));
            tag.insert("home_pos".into(), Tag::IntArray(at.to_vec()));
        }
        tag.shift_remove("Pos");
        let id = self.entities.reserve_for(info.name);
        let mut e = magnetite_entity::nbt::entity_from_nbt(info.name, p, &tag, id)?;
        crate::storage::resolve_cloud_potion(&mut e, &tag);
        // A mob summoned with data gets only the gear its data names.
        if let Some(m) = e.mob_mut() {
            m.x.equip.done = true;
        }
        e.birth = Birth {
            reason: SpawnReason::Command,
            ..Birth::default()
        };
        let id = self.add_entity(spawned(e));
        self.entities.get(id)?;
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
        use magnetite_entity::slot_source::{slot_range, slot_range_names};
        let owner = owner_of(holder);
        match holder {
            SlotHolder::Entity(id) => {
                self.peek(*id)?;
            }
            SlotHolder::Block(p) if !self.is_container_at(*p) => return None,
            SlotHolder::Block(_) => {}
        }
        let has = |name: &str| {
            slot_range(name).is_some_and(|s| s.len() == 1 && self.slot_stack(owner, s[0]).is_some())
        };
        if let Some(prefix) = spec.strip_suffix('*') {
            if !prefix.ends_with('.') {
                return None;
            }
            let list: Vec<String> = slot_range_names()
                .into_iter()
                .filter(|n| n.starts_with(prefix) && !n.ends_with('*') && has(n))
                .collect();
            return (!list.is_empty()).then_some(list);
        }
        has(spec).then(|| vec![spec.to_owned()])
    }

    /// Saved form of the stack in a named single slot.
    pub(crate) fn cmd_get_slot(&self, holder: &SlotHolder, slot: &str) -> Option<Compound> {
        let n = single_slot(slot)?;
        self.slot_nbt(owner_of(holder), n)
    }

    /// Puts a stack into a named single slot.
    pub(crate) fn cmd_put_slot(
        &mut self,
        holder: &SlotHolder,
        slot: &str,
        item: Option<&Compound>,
    ) -> bool {
        let Some(n) = single_slot(slot) else {
            return false;
        };
        let empty = Compound::new();
        self.set_slot_nbt(owner_of(holder), n, item.unwrap_or(&empty))
    }

    /// Gives a stack to a player and drops what does not fit.
    pub(crate) fn cmd_give_stack(&mut self, player: i32, item: &Compound) -> bool {
        let (Some(stack), Some(e)) = (item_from_nbt(item), self.entities.get_mut(player)) else {
            return false;
        };
        let count = stack.count;
        // What does not fit is lost.
        crate::containers::give(e, stack).count < count
    }

    /// Gives a stack and leaves what does not fit at the feet of the player.
    pub(crate) fn hand_over(&mut self, player: i32, stack: ItemStack, command: bool) {
        let mut one = stack.clone();
        one.count = 1;
        let Some(e) = self.entities.get_mut(player) else {
            return;
        };
        let rest = crate::containers::give(e, stack);
        if rest.is_empty() {
            let pitch = ((e.rng.next_float() - e.rng.next_float()) * 0.7 + 1.0) * 2.0;
            let at = e.pos;
            if command {
                let mut shown = crate::containers::let_go(e, 0, one, false);
                if let Body::Item(d) = &mut shown.body {
                    d.only_show();
                }
                self.add_entity(spawned(shown));
            }
            let sound = "minecraft:entity.item.pickup";
            crate::mob_gear::sound_at(self, sound, 7, at, 0.2, pitch);
            return;
        }
        let mut left = crate::containers::let_go(e, 0, rest, false);
        if let Body::Item(d) = &mut left.body {
            d.pickup_delay = 0;
            d.owner = Some(e.uuid);
        }
        if command {
            self.add_entity(spawned(left));
        } else {
            self.toss(player, left);
        }
    }

    /// Adds an item a player lets go of unless a plugin keeps it.
    pub(crate) fn toss(&mut self, player: i32, mut item: Fresh) {
        if item.id <= 0 {
            item.id = self.entities.reserve_id();
        }
        match crate::plugin_events::drop_item(player, item) {
            Dropped::Falls(e) => {
                self.add_entity(spawned(*e));
            }
            Dropped::Kept(stack) => {
                if let Some(e) = self.entities.get_mut(player) {
                    crate::containers::give(e, stack);
                }
            }
            Dropped::Gone => {}
        }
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

    /// Plays the default arm swing for the entity and its trackers.
    pub(crate) fn cmd_swing(&mut self, id: i32, offhand: bool) {
        let empty = magnetite_protocol::types::ItemStack::empty();
        let packet = crate::combat::swing_packet(id, u8::from(offhand), &empty, true);
        let bytes = std::sync::Arc::new(magnetite_protocol::Packet::to_bytes(&packet));
        if let Some(v) = self.views.get(&id) {
            v.link.send(&packet);
        }
        self.outbox.push(crate::view::Outgoing::Tracking(id, bytes));
    }

    /// Starts or ends a spectator camera.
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
        if crate::deeds::spectate(player, old, target) {
            return false;
        }
        if let Some((dim, pos)) = at {
            if dim == self.dim_of(player) {
                self.teleport_entity(player, Vec3::from_array(pos));
            } else {
                // The camera may sit in another dimension.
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
    /// Sets the block biomes in a region.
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
        for cz in (min[2] >> 4)..=(max[2] >> 4) {
            for cx in (min[0] >> 4)..=(max[0] >> 4) {
                let pos = ChunkPos::new(cx, cz);
                let Some(cell) = self.chunks.get(&pos) else {
                    continue;
                };
                // Safe because commands run in the main window while no stage holds chunks.
                let chunk = unsafe { cell.get_mut() };
                let before = count;
                let (x0, x1) = (min[0].max(cx * 16), max[0].min(cx * 16 + 15));
                let (z0, z1) = (min[2].max(cz * 16), max[2].min(cz * 16 + 15));
                let (y0, y1) = (min[1].max(chunk.min_y()), max[1].min(chunk.max_y()));
                for y in y0..=y1 {
                    let Some(si) = chunk.section_index(y) else {
                        continue;
                    };
                    let s = &mut chunk.sections[si];
                    for z in z0..=z1 {
                        for x in x0..=x1 {
                            let idx = magnetite_world::biome_index(
                                (x & 15) as usize,
                                (y & 15) as usize,
                                (z & 15) as usize,
                            );
                            let cur = s.biomes.get(idx);
                            if wanted(cur) && cur != id {
                                count += 1;
                                s.biomes.set(idx, id);
                            }
                        }
                    }
                }
                if count != before {
                    chunk.unsaved = true;
                    chunk.clear_packet();
                    touched.push(pos);
                }
            }
        }
        if count == 0 {
            return Err("commands.fillbiome.no_changes");
        }
        self.biomes_changed(&touched);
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
    /// Finds the nearest structure, biome or point of interest.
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

    /// Every layer of an environment attribute at a position in the active dimension.
    pub(crate) fn cmd_environment_attribute(
        &self,
        id: &str,
        pos: [f64; 3],
    ) -> Option<magnetite_command::server::AttributeLayers> {
        use crate::environment::{attribute_index, value_per_layer};
        let attr = attribute_index(id)?;
        let dim = self.dims.active;
        let zoom = magnetite_worldgen::biome::obfuscate_seed(self.world_seed(dim));
        // The block biome of a loaded chunk and the zoomed generator biome elsewhere.
        let biome_at = |p: [i32; 3]| self.level_biome(zoom, p);
        Some(value_per_layer(dim, attr, pos, self.moment(), &biome_at).describe())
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

    // The closest point of interest of a type or tag within 256 blocks.
    fn locate_poi(&self, id: &str, origin: [i32; 3]) -> Option<([i32; 3], String)> {
        let wanted = |t: &magnetite_data::poi::PoiType| match id.strip_prefix('#') {
            Some(tag) => magnetite_command::cond::in_tag("point_of_interest_type", tag, &t.name),
            None => t.name == norm_id(id),
        };
        let r = self.dims.cur.pois.find_closest(wanted, origin, 256)?;
        Some((r.pos, r.kind.name.clone()))
    }
}

/// An entity with its gear, luck and slots.
pub(crate) fn killer_gear(e: &GameEntity) -> magnetite_entity::loot::KillerGear {
    crate::combat::gear_of(e, &crate::combat::loot_of(e))
}

impl Game {
    /// Rolls a loot table for the loot command.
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
            LootReq::Plain { by, .. } | LootReq::Fish { by, .. } => {
                let origin = match req {
                    LootReq::Fish { pos, .. } => pos.map(|v| f64::from(v) + 0.5),
                    LootReq::Plain { pos, .. } => *pos,
                    _ => [0.0; 3],
                };
                let this = by.and_then(|b| self.ent(b)).map(crate::combat::loot_of);
                let live = crate::item_slots::GameSlots(self);
                let ctx = LootContext {
                    this: this.as_ref(),
                    origin: Some(origin),
                    slots: Some(&live),
                    ..Default::default()
                };
                roll_loot(&short, &ctx, &mut rng)
            }
            LootReq::Entity { id, killer, at } => {
                let Some(target) = self.ent(*id) else {
                    return Vec::new();
                };
                let this = crate::combat::loot_of(target);
                // The source entity kills with magic and no luck.
                let attacker = killer.and_then(|k| self.ent(k)).map(crate::combat::loot_of);
                let attack = magnetite_entity::loot::LootAttack {
                    damage: "minecraft:magic".into(),
                    source: None,
                    direct: None,
                    player: attacker.clone().filter(|a| a.kind == "minecraft:player"),
                    direct_attacker: attacker.clone(),
                    attacker,
                };
                let live = crate::item_slots::GameSlots(self);
                let ctx = LootContext {
                    killed_by_player: attack.player.is_some(),
                    this: Some(&this),
                    origin: Some(*at),
                    slots: Some(&live),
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
            LootReq::Block { pos, tool, by } => {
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
                    entity: *by,
                    be: be.as_ref(),
                    ..Default::default()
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
    /// Handles the game rule screen packets of an operator.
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
            return;
        };
        let Some(value) = GameRules::parse(i, raw) else {
            return;
        };
        let Some(value) = magnetite_command::events::rule_change(Some(id), i, value) else {
            return;
        };
        self.set_rule(i, value);
        let short = key.strip_prefix("minecraft:").unwrap_or(key);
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
                let rules = &magnetite_data::registries::GAME_RULE;
                for c in p.entries {
                    let rule = u32::try_from(c.rule).ok();
                    if let Some(k) = rule.and_then(|r| rules.name(r)) {
                        let line = format!("\u{1}setrule {k} {}", c.value);
                        ctx.shared.commands.push((ctx.id, line));
                    }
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
    /// Places a feature, structure or template for the place command.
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
                // Wells.
                let _scope = crate::gm_blocks::jigsaw::generator(self)
                    .map(magnetite_worldgen::feature::GeneratorScope::enter);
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

    // Vanilla PlaceCommand.checkLoaded asks for y zero.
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
        use magnetite_worldgen::structure::events::PlacedBy;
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
            sg.place_start_told(&start, chunk, &sg, &mut random, &mut out, PlacedBy::Command);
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
            finalize_entities: false,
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

    // Stores block entities and entities of a placement.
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
            let at = [e.pos.0, e.pos.1, e.pos.2].map(|c| f64::from(c) + 0.5);
            let chunk = ChunkPos::new(e.pos.0 >> 4, e.pos.2 >> 4);
            let mut tag = e.to_nbt();
            if let Some(mut fresh) =
                magnetite_entity::nbt::entity_from_nbt(&e.id, Vec3::from_array(at), &tag, 0)
            {
                fresh.birth.reason = SpawnReason::Command;
                let Some(asked) = crate::spawn_hooks::ask(fresh, self.dims.active) else {
                    continue;
                };
                for (k, v) in magnetite_entity::nbt::entity_to_nbt(&asked).unwrap_or_default() {
                    tag.insert(k, v);
                }
            }
            self.spawn_saved_entities(vec![(chunk, vec![tag])]);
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

#[cfg(test)]
#[path = "loot_trial_tests.rs"]
mod loot_trial_tests;

#[cfg(test)]
#[path = "bounds_tests.rs"]
pub(crate) mod bounds_tests;
