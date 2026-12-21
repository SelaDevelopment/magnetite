// The falling block entity.

use crate::Gone;
use crate::entity::{Body, Effect, Entity, Level};
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::physics::{BlockView, cell_boxes};
use crate::ray::{clip_shape, walk_cells};
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entities;
use magnetite_data::entity_data::falling_block_entity::DATA_START_POS;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{BlockPos, MetaValue};
use std::convert::Infallible;

/// State of a falling block entity.
#[derive(Debug, Clone)]
pub struct FallingData {
    /// The block it becomes.
    pub state: u32,
    /// Ticks fallen.
    pub time: i32,
    /// Drops an item when it breaks.
    pub drop_item: bool,
    /// Never places and never drops.
    pub cancel_drop: bool,
    /// Hurts entities it lands on.
    pub hurt_entities: bool,
    /// Damage per block fallen.
    pub damage_per_distance: f32,
    /// Largest damage.
    pub damage_max: i32,
    /// Block entity data to restore.
    pub block_data: Option<Compound>,
    /// True for concrete powder that hardens in water.
    pub concrete: bool,
    /// Breaks after falling too long.
    pub auto_expire: bool,
}

/// What a falling block did this tick.
#[derive(Debug, Clone, PartialEq)]
pub enum FallStep {
    /// Still falling or already removed.
    Falling,
    /// Touched the ground at a block position.
    Landed {
        /// Block position of the entity.
        pos: [i32; 3],
        /// Concrete powder inside water.
        stuck_in_water: bool,
        /// Distance fallen when it landed.
        fall_distance: f64,
    },
    /// Fell out of the world or lived too long.
    Expired {
        /// Drops its item.
        drop: bool,
    },
}

fn falling_type() -> &'static entities::EntityTypeInfo {
    static T: std::sync::OnceLock<&'static entities::EntityTypeInfo> = std::sync::OnceLock::new();
    T.get_or_init(|| entities::by_name("minecraft:falling_block").expect("falling block type"))
}

fn is_concrete(state: u32) -> bool {
    blocks::block_of_state(state).is_some_and(|b| b.name.ends_with("_concrete_powder"))
}

fn is_anvil(state: u32) -> bool {
    blocks::block_of_state(state).is_some_and(|b| {
        matches!(
            b.name,
            "minecraft:anvil" | "minecraft:chipped_anvil" | "minecraft:damaged_anvil"
        )
    })
}

/// Block state from its saved form.
pub fn state_from_tag(tag: &Tag) -> Option<u32> {
    match tag {
        Tag::String(s) => blocks::default_state(s),
        Tag::Compound(c) => state_from_nbt(c),
        _ => None,
    }
}

/// Saved form of a block state.
pub fn state_tag(state: u32) -> Tag {
    let Some(b) = blocks::block_of_state(state) else {
        return Tag::from("minecraft:air");
    };
    if state == b.default_state || b.properties.is_empty() {
        return Tag::from(b.name);
    }
    let mut props = Compound::new();
    for (k, _) in b.properties {
        if let Some(v) = prop_of(state, k) {
            props.insert((*k).to_owned(), Tag::String(v.to_owned()));
        }
    }
    let mut st = Compound::new();
    st.insert("id".into(), Tag::from(b.name));
    st.insert("properties".into(), Tag::Compound(props));
    Tag::Compound(st)
}

/// Block state from a compound with an id and properties.
pub fn state_from_nbt(tag: &Compound) -> Option<u32> {
    let name = tag.get("id").or_else(|| tag.get("Name"))?.as_str()?;
    let info = blocks::by_name(name)?;
    let mut values: Vec<(String, String)> = Vec::new();
    let props = tag.get("properties").or_else(|| tag.get("Properties"));
    if let Some(Tag::Compound(props)) = props {
        for (k, v) in props {
            if let Some(s) = v.as_str() {
                values.push((k.clone(), s.to_owned()));
            }
        }
    }
    let refs: Vec<(&str, &str)> = values
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    info.state_with(&refs)
}

/// New falling block for a state at a position.
pub fn new_falling(id: i32, pos: Vec3, state: u32, rng: Rng) -> Entity<Infallible> {
    let data = FallingData {
        state,
        time: 0,
        drop_item: true,
        cancel_drop: false,
        hurt_entities: is_anvil(state),
        damage_per_distance: 0.0,
        damage_max: 40,
        block_data: None,
        concrete: is_concrete(state),
        auto_expire: true,
    };
    let mut e = Entity::new(falling_type(), id, pos, rng, Body::Falling(Box::new(data)));
    e.spawn_data = state as i32;
    e.meta.init(
        DATA_START_POS.index,
        MetaValue::BlockPos(BlockPos {
            x: mth::floor(pos.x),
            y: mth::floor(pos.y),
            z: mth::floor(pos.z),
        }),
    );
    e
}

fn float_of(t: &Tag) -> Option<f32> {
    t.as_f64().map(|v| v as f32)
}

/// Falling block from saved data.
pub fn from_nbt(id: i32, pos: Vec3, tag: &Compound, rng: Rng) -> Option<Entity<Infallible>> {
    let state = match tag.get("BlockState") {
        Some(t) => state_from_tag(t)?,
        None => blocks::default_state("minecraft:sand")?,
    };
    let mut e = new_falling(id, pos, state, rng);
    let Body::Falling(f) = &mut e.body else {
        return None;
    };
    let int = |k: &str| tag.get(k).and_then(Tag::as_i64);
    f.time = int("Time").unwrap_or(0) as i32;
    f.drop_item = int("DropItem").is_none_or(|v| v != 0);
    f.cancel_drop = int("CancelDrop").is_some_and(|v| v != 0);
    f.auto_expire = int("Paper.AutoExpire").is_none_or(|v| v != 0);
    f.hurt_entities = int("HurtEntities").map_or(is_anvil(state), |v| v != 0);
    f.damage_per_distance = tag.get("FallHurtAmount").and_then(float_of).unwrap_or(0.0);
    f.damage_max = int("FallHurtMax").unwrap_or(40) as i32;
    if let Some(Tag::Compound(c)) = tag.get("TileEntityData") {
        f.block_data = Some(c.clone());
    }
    Some(e)
}

impl FallingData {
    /// Writes the saved fields.
    pub fn save(&self, tag: &mut Compound) {
        tag.insert("BlockState".into(), state_tag(self.state));
        tag.insert("Time".into(), Tag::Int(self.time));
        tag.insert("DropItem".into(), Tag::Byte(self.drop_item as i8));
        tag.insert("HurtEntities".into(), Tag::Byte(self.hurt_entities as i8));
        tag.insert(
            "FallHurtAmount".into(),
            Tag::Float(self.damage_per_distance),
        );
        tag.insert("FallHurtMax".into(), Tag::Int(self.damage_max));
        tag.insert("CancelDrop".into(), Tag::Byte(self.cancel_drop as i8));
        if !self.auto_expire {
            tag.insert("Paper.AutoExpire".into(), Tag::from(false));
        }
        if let Some(d) = &self.block_data {
            tag.insert("TileEntityData".into(), Tag::Compound(d.clone()));
        }
    }
}

// Property value of a state by name.
fn prop_of(state: u32, key: &str) -> Option<&'static str> {
    let b = blocks::block_of_state(state)?;
    let mut idx = state - b.first_state;
    for (pname, vals) in b.properties.iter().rev() {
        let n = vals.len() as u32;
        if *pname == key {
            return Some(vals[(idx % n) as usize]);
        }
        idx /= n;
    }
    None
}

impl<P> Entity<P> {
    /// Falling block data.
    pub fn falling(&self) -> Option<&FallingData> {
        match &self.body {
            Body::Falling(f) => Some(f),
            _ => None,
        }
    }

    // The first block or still water on the way of this tick when it holds water.
    fn met_water(&self, view: &impl BlockView) -> Option<[i32; 3]> {
        let (from, to) = (self.old_pos, self.pos);
        let shaper = self.shaper();
        let met = walk_cells(from, to, |cell| {
            let [x, y, z] = cell;
            let state = view.block(x, y, z);
            let still = blocks::fluid_property(state, "source") == Some(1);
            let surface = still.then(|| {
                let same = blocks::fluid(view.block(x, y + 1, z)) == blocks::fluid(state);
                let top = if same {
                    1.0
                } else {
                    f64::from(blocks::fluid_own_height(state))
                };
                let base = Vec3::from_array(cell.map(f64::from));
                Aabb::new(base, base + Vec3::new(1.0, top, 1.0))
            });
            let shape = cell_boxes(view, cell, &shaper).chain(surface);
            clip_shape(from, to, shape).map(|_| cell)
        })?;
        let water = blocks::fluid(view.block(met[0], met[1], met[2])) == Fluid::Water;
        water.then_some(met)
    }

    /// One tick of a falling block.
    pub fn tick_falling(&mut self, level: &impl Level, fx: &mut Vec<Effect>) -> FallStep {
        self.age += 1;
        let Body::Falling(f) = &mut self.body else {
            return FallStep::Falling;
        };
        if blocks::is_air_state(f.state) {
            self.remove(Gone::Despawn, fx);
            return FallStep::Falling;
        }
        f.time += 1;
        let (time, concrete) = (f.time, f.concrete);
        self.apply_gravity();
        let (_, landed) = self.move_self(level, self.vel, 0.0, false);
        let landed = self.count_landing(landed, level.tick());
        self.touch_events(level, landed, fx);
        let pos = [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        ];
        let mut pos = pos;
        let mut stuck =
            concrete && blocks::fluid(level.block(pos[0], pos[1], pos[2])) == Fluid::Water;
        if concrete
            && self.vel.length_sqr() > 1.0
            && let Some(cell) = self.met_water(level)
        {
            pos = cell;
            stuck = true;
        }
        let step = if !self.on_ground && !stuck {
            let (min_y, max_y) = magnetite_data::dims::y_range(self.dim);
            let outside = pos[1] <= min_y || pos[1] > max_y;
            let expires = self.falling().is_none_or(|f| f.auto_expire);
            if expires && (time > 100 && outside || time > 600) {
                let drop = self.falling().is_some_and(|f| f.drop_item);
                FallStep::Expired { drop }
            } else {
                FallStep::Falling
            }
        } else {
            self.vel = self.vel.multiply(0.7, -0.5, 0.7);
            FallStep::Landed {
                pos,
                stuck_in_water: stuck,
                fall_distance: landed,
            }
        };
        self.vel = self.vel * 0.98;
        self.needs_sync |= self.horizontal_collision || self.vertical_collision;
        step
    }
}
