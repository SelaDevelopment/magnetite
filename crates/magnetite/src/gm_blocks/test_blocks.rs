// Test blocks and test instance blocks, editing, saving and placing without the GameTest runner.

use super::jigsaw::identifier;
use super::{
    be_data, can_use_game_master_blocks, live, put_be_data, resend, set_state, structure, tell, tr,
};
use crate::game::Game;
use magnetite_block::Pos;
use magnetite_block::blocks::TEST_MODES;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{
    SetTestBlock, TestInstanceBlockAction, TestInstanceBlockStatus, TestInstanceData, VarVec3i,
};
use magnetite_text::{Component, NamedColor};
use magnetite_worldgen::structure::Rotation;
use magnetite_worldgen::structure::template::Template;
use serde_json::Value;

const TEST: &str = "minecraft:test_block";
const INSTANCE: &str = "minecraft:test_instance_block";

/// Applies a test block packet like handleSetTestBlock.
pub(super) fn set(game: &mut Game, player: i32, body: &[u8]) {
    let Ok(p) = SetTestBlock::decode(&mut &body[..]) else {
        return;
    };
    // Unknown mode ids read as the first mode, like TestBlockMode BY_ID.
    let mode = usize::try_from(p.mode)
        .ok()
        .and_then(|i| TEST_MODES.get(i))
        .copied()
        .unwrap_or(TEST_MODES[0]);
    if !can_use_game_master_blocks(game, player) {
        return;
    }
    let pos = [p.pos.x, p.pos.y, p.pos.z];
    let Some(mut data) = be_data(game, pos, TEST) else {
        return;
    };
    data.insert("mode".into(), Tag::String(mode.into()));
    data.insert("message".into(), Tag::String(p.message.clone()));
    put_be_data(game, pos, TEST, data, true);
    set_state(game, pos, TEST, "mode", mode);
}

/// A powered log block writes its message to the server log, like TestBlockEntity log.
pub(super) fn log(game: &mut Game, pos: Pos) {
    let Some(data) = be_data(game, pos, TEST) else {
        return;
    };
    let text = |k: &str| data.get(k).and_then(Tag::as_str).unwrap_or("").to_owned();
    let message = text("message");
    if !message.trim().is_empty() {
        tracing::info!(
            "Test {} (at BlockPos{{x={}, y={}, z={}}}): {}",
            text("mode"),
            pos[0],
            pos[1],
            pos[2],
            message
        );
    }
}

/// A test instance from the test_instance registry of the data packs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TestDef {
    /// Function or block based.
    pub kind: String,
    /// Test function of a function test.
    pub function: Option<String>,
    /// Environment name, unregistered for one written inline.
    pub environment: String,
    /// Structure template.
    pub structure: String,
    /// Dimension the test runs in.
    pub dimension: String,
    /// Rotation of the structure.
    pub rotation: Rotation,
    /// The structure is open to the sky.
    pub sky_access: bool,
    /// Blocks of space around the structure.
    pub padding: i32,
}

impl TestDef {
    /// Reads a test instance like the registry codec, none when it is missing or broken.
    pub fn parse(v: &Value) -> Option<TestDef> {
        let id = |k: &str| v.get(k).and_then(Value::as_str).and_then(identifier);
        let environment = match v.get("environment")? {
            Value::String(s) => identifier(s)?,
            Value::Object(_) => "[unregistered]".to_owned(),
            _ => return None,
        };
        Some(TestDef {
            kind: id("type")?,
            function: id("function"),
            environment,
            structure: id("structure")?,
            dimension: id("dimension").unwrap_or_else(|| "minecraft:overworld".into()),
            rotation: v
                .get("rotation")
                .and_then(Value::as_str)
                .and_then(Rotation::from_name)
                .unwrap_or(Rotation::None),
            sky_access: v
                .get("sky_access")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            padding: v
                .get("padding")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .clamp(0, 128) as i32,
        })
    }

    /// The test instance of a name from the data packs.
    pub fn load(name: &str) -> Option<TestDef> {
        let key = name.strip_prefix("minecraft:").unwrap_or(name);
        Self::parse(&magnetite_data::files::data_json(&format!(
            "test_instance/{key}.json"
        ))?)
    }

    fn row(key: &str, value: Component) -> Component {
        tr(key, vec![value.color(NamedColor::Blue)]).append(Component::text("\n"))
    }

    /// Text that describes the test, like GameTestInstance describe.
    pub fn describe(&self) -> Component {
        let type_key = if self.kind == "minecraft:block_based" {
            "test_instance.type.block_based"
        } else {
            "test_instance.type.function"
        };
        let mut out = Self::row("test_instance.description.type", tr(type_key, Vec::new()));
        if self.kind == "minecraft:function" {
            out = out.append(Self::row(
                "test_instance.description.function",
                Component::text(self.function.clone().unwrap_or_default()),
            ));
        }
        let info = Self::row(
            "test_instance.description.structure",
            Component::text(self.structure.clone()),
        )
        .append(Self::row(
            "test_instance.description.batch",
            Component::text(self.environment.clone()),
        ))
        .append(Self::row(
            "test_instance.description.dimension",
            Component::text(self.dimension.clone()),
        ));
        out.append(info)
    }
}

/// The data of a test instance block, like TestInstanceBlockEntity Data.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Instance {
    pub test: Option<String>,
    pub size: [i32; 3],
    pub rotation: Rotation,
    pub ignore_entities: bool,
    pub status: i32,
    pub error: Option<Tag>,
}

const STATUSES: [&str; 3] = ["cleared", "running", "finished"];

// Largest test size on each axis this server takes from a client.
const MAX_SIZE: i32 = 512;

fn rotation_name(r: Rotation) -> &'static str {
    match r {
        Rotation::None => "none",
        Rotation::Cw90 => "clockwise_90",
        Rotation::Cw180 => "180",
        Rotation::Ccw90 => "counterclockwise_90",
    }
}

impl Instance {
    /// Data of a packet, none when the test name is not an identifier.
    pub fn of_packet(d: &TestInstanceData) -> Option<Instance> {
        let test = match &d.test {
            Some(t) => Some(identifier(t)?),
            None => None,
        };
        // Sizes stay in a range whose boxes fit an int, vanilla takes any value.
        let size = |v: i32| v.clamp(0, MAX_SIZE);
        Some(Instance {
            test,
            size: [size(d.size.x), size(d.size.y), size(d.size.z)],
            rotation: super::structure::rotation_of_id(d.rotation),
            ignore_entities: d.ignore_entities,
            status: if (0..3).contains(&d.status) {
                d.status
            } else {
                0
            },
            error: d.error_message.as_ref().map(Component::to_nbt),
        })
    }

    /// Reads the data compound of the block entity.
    pub fn read(c: &Compound) -> Instance {
        let d = c.get("data").and_then(Tag::as_compound);
        let get = |k: &str| d.and_then(|d| d.get(k));
        let size = match get("size") {
            Some(Tag::IntArray(a)) if a.len() == 3 => {
                [a[0], a[1], a[2]].map(|v| v.clamp(0, MAX_SIZE))
            }
            _ => [0, 0, 0],
        };
        Instance {
            test: get("test").and_then(Tag::as_str).and_then(identifier),
            size,
            rotation: get("rotation")
                .and_then(Tag::as_str)
                .and_then(Rotation::from_name)
                .unwrap_or(Rotation::None),
            ignore_entities: get("ignore_entities")
                .and_then(Tag::as_i64)
                .is_some_and(|v| v != 0),
            status: get("status")
                .and_then(Tag::as_str)
                .and_then(|s| STATUSES.iter().position(|x| *x == s))
                .unwrap_or(0) as i32,
            error: get("error_message").cloned(),
        }
    }

    /// Writes the data compound like the Data codec.
    pub fn write(&self, c: &mut Compound) {
        let mut d = Compound::new();
        if let Some(t) = &self.test {
            d.insert("test".into(), Tag::String(t.clone()));
        }
        d.insert("size".into(), Tag::IntArray(self.size.to_vec()));
        d.insert(
            "rotation".into(),
            Tag::String(rotation_name(self.rotation).into()),
        );
        d.insert(
            "ignore_entities".into(),
            Tag::Byte(self.ignore_entities as i8),
        );
        d.insert(
            "status".into(),
            Tag::String(STATUSES[self.status.clamp(0, 2) as usize].into()),
        );
        if let Some(e) = &self.error {
            d.insert("error_message".into(), e.clone());
        }
        c.insert("data".into(), Tag::Compound(d));
    }

    fn def(&self) -> Option<TestDef> {
        self.test.as_deref().and_then(TestDef::load)
    }

    /// Rotation of the test turned by the rotation of the block, like getRotation.
    pub fn rotation(&self, def: Option<&TestDef>) -> Rotation {
        def.map_or(Rotation::None, |d| d.rotation)
            .then(self.rotation)
    }

    /// Corner of the structure, like getStructurePos.
    pub fn structure_pos(&self, at: Pos, def: Option<&TestDef>) -> Pos {
        let p = def.map_or(0, |d| d.padding);
        [at[0] + p, at[1] + p + 1, at[2] + p + 1]
    }

    /// Size after the rotation, like getTransformedSize.
    pub fn transformed_size(&self, def: Option<&TestDef>) -> [i32; 3] {
        match self.rotation(def) {
            Rotation::Cw90 | Rotation::Ccw90 => [self.size[2], self.size[1], self.size[0]],
            _ => self.size,
        }
    }

    /// Structure box as lowest and highest block, like getStructureBoundingBox.
    pub fn structure_box(&self, at: Pos, def: Option<&TestDef>) -> (Pos, Pos) {
        let a = self.structure_pos(at, def);
        let s = self.transformed_size(def);
        let b = [a[0] + s[0] - 1, a[1] + s[1] - 1, a[2] + s[2] - 1];
        (
            [0, 1, 2].map(|i| a[i].min(b[i])),
            [0, 1, 2].map(|i| a[i].max(b[i])),
        )
    }

    /// Corner the rotated template starts at, like getStartCorner.
    pub fn start_corner(&self, at: Pos, def: Option<&TestDef>) -> Pos {
        let nw = self.structure_pos(at, def);
        let s = self.size;
        match self.rotation(def) {
            Rotation::None => nw,
            Rotation::Cw90 => [nw[0] + s[2] - 1, nw[1], nw[2]],
            Rotation::Cw180 => [nw[0] + s[0] - 1, nw[1], nw[2] + s[2] - 1],
            Rotation::Ccw90 => [nw[0], nw[1], nw[2] + s[0] - 1],
        }
    }

    /// Positions of the barrier shell around the structure, like processStructureBoundary.
    pub fn boundary(&self, at: Pos, def: Option<&TestDef>) -> Vec<Pos> {
        let (lo, hi) = self.structure_box(at, def);
        let ceiling = !def.is_some_and(|d| d.sky_access);
        let low = [lo[0] - 1, lo[1] - 1, lo[2] - 1];
        let high = [hi[0] + 1, hi[1] + 1, hi[2] + 1];
        let mut out = Vec::new();
        for x in low[0]..=high[0] {
            for z in low[2]..=high[2] {
                if x == low[0] || x == high[0] || z == low[2] || z == high[2] {
                    out.extend((low[1]..=high[1]).map(|y| [x, y, z]));
                } else {
                    out.push([x, low[1], z]);
                    if ceiling {
                        out.push([x, high[1], z]);
                    }
                }
            }
        }
        out
    }

    fn name(&self) -> Component {
        match &self.test {
            Some(t) => Component::text(t.clone()),
            None => tr("test_instance_block.invalid_test", Vec::new()),
        }
    }
}

fn red(c: Component) -> Component {
    c.color(NamedColor::Red)
}

fn coords(pos: Pos) -> Vec<Component> {
    pos.iter().map(|v| Component::text(v.to_string())).collect()
}

fn store(game: &mut Game, pos: Pos, inst: &Instance, errors: bool) {
    let Some(mut data) = be_data(game, pos, INSTANCE) else {
        return;
    };
    inst.write(&mut data);
    if !errors {
        data.shift_remove("errors");
    }
    put_be_data(game, pos, INSTANCE, data, true);
}

/// Applies a test instance block packet like handleTestInstanceBlockAction.
pub(super) fn action(game: &mut Game, player: i32, body: &[u8]) {
    let Ok(p) = TestInstanceBlockAction::decode(&mut &body[..]) else {
        return;
    };
    let pos = [p.pos.x, p.pos.y, p.pos.z];
    if !can_use_game_master_blocks(game, player) || be_data(game, pos, INSTANCE).is_none() {
        return;
    }
    let Some(inst) = Instance::of_packet(&p.data) else {
        return;
    };
    // Unknown action ids read as init, like Action BY_ID.
    let action = if (0..=6).contains(&p.action) {
        p.action
    } else {
        0
    };
    if action <= 1 {
        let def = inst.def();
        let status = match &def {
            Some(d) => d.describe(),
            None => red(tr("test_instance.description.no_test", Vec::new())),
        };
        let size = if action == 1 {
            def.and_then(|d| Template::load(&d.structure))
                .map(|t| VarVec3i {
                    x: t.size.0,
                    y: t.size.1,
                    z: t.size.2,
                })
        } else {
            None
        };
        if let Some(v) = game.views.get(&player) {
            v.link.send(&TestInstanceBlockStatus { status, size });
        }
        return;
    }
    store(game, pos, &inst, true);
    match action {
        3 => reset(game, pos, player),
        4 => {
            save(game, pos, player);
        }
        5 => export(game, pos, player),
        6 => run(game, pos, player),
        _ => {}
    }
    resend(game, pos);
}

fn read(game: &Game, pos: Pos) -> Option<Instance> {
    be_data(game, pos, INSTANCE).map(|d| Instance::read(&d))
}

/// Takes away the barriers, places the structure again and clears the status, like resetTest.
fn reset(game: &mut Game, pos: Pos, player: i32) {
    let Some(mut inst) = read(game, pos) else {
        return;
    };
    remove_barriers(game, pos, &inst);
    store(game, pos, &inst, false);
    if place_structure(game, pos, &inst) {
        tell(
            game,
            player,
            tr("test_instance_block.reset_success", vec![inst.name()]).color(NamedColor::Green),
        );
    }
    inst.status = 0;
    inst.error = None;
    if read(game, pos).is_some() {
        store(game, pos, &inst, false);
    }
}

/// Clears barriers from the shell around the structure, like removeBarriers.
pub(crate) fn remove_barriers(game: &mut Game, pos: Pos, inst: &Instance) {
    let def = inst.def();
    let shell = inst.boundary(pos, def.as_ref());
    game.with_level(|level| {
        for p in shell {
            if magnetite_block::state::name(magnetite_block::Level::block(level, p))
                == "minecraft:barrier"
            {
                magnetite_block::set_block(level, p, 0, magnetite_block::flags::ALL);
            }
        }
    });
}

/// Places the test structure like placeStructure, false without a test or template.
pub(crate) fn place_structure(game: &mut Game, pos: Pos, inst: &Instance) -> bool {
    let Some(def) = inst.def() else {
        return false;
    };
    let Some(t) = Template::load(&def.structure) else {
        return false;
    };
    let (lo, hi) = inst.structure_box(pos, Some(&def));
    // Like forceLoadChunks, the chunks of the structure stay loaded for good.
    for cx in (lo[0] >> 4)..=(hi[0] >> 4) {
        for cz in (lo[2] >> 4)..=(hi[2] >> 4) {
            game.dims.cur.forced.insert([cx, cz]);
            game.ensure_chunk(magnetite_world::ChunkPos::new(cx, cz));
        }
    }
    game.world.cmd.forceloaded = game.dims.cur.forced.clone();
    game.world.cmd.dirty = true;
    let pad = def.padding;
    clear_space(
        game,
        [lo[0] - pad, lo[1] - pad, lo[2] - pad],
        [hi[0] + pad, hi[1] + pad, hi[2] + pad],
    );
    let placement = live::Placement {
        mirror: magnetite_worldgen::structure::Mirror::None,
        rotation: inst.rotation(Some(&def)),
        ignore_entities: inst.ignore_entities,
        known_shape: true,
        integrity: None,
        seed: magnetite_entity::entity_rng().next_long(),
        flags: 818,
    };
    live::place(game, &t, inst.start_corner(pos, Some(&def)), &placement);
    true
}

/// Empties a box for a test, like StructureUtils clearSpaceForStructure and removeEntities.
fn clear_space(game: &mut Game, lo: Pos, hi: Pos) {
    let ground = lo[1] - 1;
    let stone = magnetite_block::state::default_of("minecraft:stone");
    game.with_level(|level| {
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let p = [x, y, z];
                    let s = if y < ground { stone } else { 0 };
                    magnetite_block::set_block(level, p, s, 818);
                    magnetite_block::update_neighbors_at(
                        level,
                        p,
                        magnetite_block::state::block_id(s),
                    );
                }
            }
        }
    });
    // Pending block ticks in the box go too.
    for cx in (lo[0] >> 4)..=(hi[0] >> 4) {
        for cz in (lo[2] >> 4)..=(hi[2] >> 4) {
            if let Some(cell) = game.chunks.get_mut(&magnetite_world::ChunkPos::new(cx, cz)) {
                let inside = |p: &Pos| (0..3).all(|i| p[i] >= lo[i] && p[i] <= hi[i]);
                cell.inner_mut().block_ticks.retain(|t| !inside(&t.pos));
            }
        }
    }
    let min = lo.map(f64::from);
    let max = hi.map(|v| f64::from(v + 1));
    let found = game.with_level(|level| magnetite_block::Level::entities_in_box(level, min, max));
    for r in found {
        if game.ent(r.id).is_some_and(|e| !e.is_player()) {
            game.remove_entity(r.id);
        }
    }
}

/// Saves the structure of a test, like saveTest, and gives the template name.
fn save(game: &mut Game, pos: Pos, player: i32) -> Option<String> {
    let inst = read(game, pos)?;
    let def = inst.def();
    let name = match &def {
        Some(d) => Some(d.structure.clone()),
        None => inst.test.clone(),
    };
    let Some(name) = name else {
        tell(
            game,
            player,
            red(tr("test_instance_block.error.unable_to_save", coords(pos))),
        );
        return None;
    };
    structure::save_area(
        game,
        &name,
        inst.structure_pos(pos, def.as_ref()),
        inst.size,
        !inst.ignore_entities,
        "",
        true,
        &["minecraft:air"],
    );
    Some(name)
}

/// Saves the test, then exports it, which is off outside the test tools like exportTest.
fn export(game: &mut Game, pos: Pos, player: i32) {
    if save(game, pos, player).is_some() {
        tell(
            game,
            player,
            red(Component::text("Test structure exporting is disabled")),
        );
    }
}

/// Prepares a test run like runTest, the GameTest runner itself is not part of this server.
fn run(game: &mut Game, pos: Pos, player: i32) {
    let Some(inst) = read(game, pos) else {
        return;
    };
    let Some(test) = inst.test.clone().filter(|_| inst.def().is_some()) else {
        tell(
            game,
            player,
            red(tr("test_instance_block.error.no_test", coords(pos))),
        );
        return;
    };
    if !place_structure(game, pos, &inst) {
        tell(
            game,
            player,
            red(tr(
                "test_instance_block.error.no_test_structure",
                coords(pos),
            )),
        );
        return;
    }
    if let Some(mut data) = be_data(game, pos, INSTANCE) {
        data.shift_remove("errors");
        put_be_data(game, pos, INSTANCE, data, true);
    }
    tell(
        game,
        player,
        tr("test_instance_block.starting", vec![Component::text(test)]),
    );
    tell(
        game,
        player,
        red(Component::text(
            "Game tests cannot run here, this server has no GameTest runner",
        )),
    );
}
