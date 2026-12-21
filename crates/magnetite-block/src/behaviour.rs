use crate::level::{Dir, Level, Pos};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use std::sync::OnceLock;

/// Outcome of using an item or hand on a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseResult {
    /// Nothing happened.
    Pass,
    /// Handled with an arm swing.
    Success,
    /// Handled on the server without a swing.
    Consume,
    /// Stop trying.
    Fail,
    /// The item does nothing here.
    TryEmptyHand,
}

impl UseResult {
    /// True when the interaction was handled.
    pub fn consumes(self) -> bool {
        matches!(self, UseResult::Success | UseResult::Consume)
    }
}

/// A projectile that hit a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot<'a> {
    /// Entity type name.
    pub kind: &'a str,
    /// Network id of the projectile.
    pub id: Option<i32>,
    /// Living entity that shot it.
    pub owner: Option<(i32, u128)>,
    /// The projectile burns.
    pub burning: bool,
    /// The projectile may change blocks here.
    pub may_interact: bool,
    /// The owner is a player in adventure mode.
    pub adventure: bool,
    /// The projectile breaks fragile blocks here.
    pub may_break: bool,
    /// Blocks it flew each tick when it hit.
    pub speed: f64,
    /// Where it is.
    pub at: [f64; 3],
}

impl<'a> Shot<'a> {
    /// A projectile of a type that burns not and has no owner.
    pub fn of(kind: &'a str) -> Self {
        Self {
            kind,
            id: None,
            owner: None,
            burning: false,
            may_interact: true,
            adventure: false,
            may_break: false,
            speed: 0.0,
            at: [0.0; 3],
        }
    }

    fn who(&self) -> crate::plugin::Who<'a> {
        crate::plugin::Who {
            id: self.id.unwrap_or(-1),
            kind: self.kind,
            pos: self.at,
        }
    }

    /// Asks plugins whether it may light a block.
    pub fn lights(&self, pos: Pos) -> bool {
        use crate::plugin::cause;
        let why = match self.kind {
            "minecraft:small_fireball" | "minecraft:fireball" => cause::FIREBALL,
            "minecraft:arrow" | "minecraft:spectral_arrow" | "minecraft:trident" => cause::ARROW,
            _ => cause::FLINT_AND_STEEL,
        };
        !crate::plugin::ignite(pos, why, None, Some(self.who()))
    }

    /// True when it may break the block at a position.
    pub fn breaks(&self, pos: Pos, state: u32) -> bool {
        let rest = crate::update::fluid_remainder(state);
        self.may_interact
            && self.may_break
            && !crate::plugin::entity_change_block(self.who(), pos, rest)
    }
}

/// Work only the game can do.
#[derive(Debug, Clone, PartialEq)]
pub enum UseAction {
    /// Gives a creative player an item they do not have yet.
    Fill(ItemStack),
    /// Opens the menu of a block.
    OpenMenu {
        /// Block position.
        pos: Pos,
    },
    /// Opens the sign editor.
    EditSign {
        /// Sign position.
        pos: Pos,
        /// Front side.
        front: bool,
        /// The player just placed the sign.
        placed: bool,
    },
    /// Runs the click actions of a sign side.
    ClickSign {
        /// Sign position.
        pos: Pos,
        /// Front side.
        front: bool,
    },
    /// Starts sleeping in a bed.
    Sleep {
        /// Head position of the bed.
        pos: Pos,
    },
    /// Uses a bed somebody sleeps in.
    BedTaken {
        /// Head position of the bed.
        pos: Pos,
    },
    /// Sets the respawn point.
    SetSpawn {
        /// Block position.
        pos: Pos,
    },
    /// Gives an item to the player.
    Give(ItemStack),
    /// Shows the held item breaking.
    Broke {
        /// The item that broke.
        item: i32,
        /// The hand that held it.
        hand: u8,
    },
    /// Awards experience points.
    Experience(i32),
    /// Eats food like cake.
    Eat {
        /// Food points.
        nutrition: i32,
        /// Saturation points.
        saturation: f32,
    },
    /// Shows a translated message with its texts above the hotbar.
    Overlay(&'static str, Vec<String>),
    /// Tells the player that a build went past the top of the world.
    TooHigh(i32),
    /// Swaps a powered shelf chain with the hotbar.
    ShelfSwap {
        /// Shelf the player used.
        pos: Pos,
    },
    /// Opens the command block screen for an operator in creative.
    OpenCommandBlock {
        /// Command block position.
        pos: Pos,
    },
    /// Counts a custom statistic of the player.
    Stat(&'static str),
    /// Shows the real hands and food again after plugins refused a use.
    Resync,
}

/// What blocks ask about the player behind a click.
#[derive(Debug, Clone, Default)]
pub struct Clicker {
    /// Stack in the other hand.
    pub other: ItemStack,
    /// Not hungry enough for a meal.
    pub sated: bool,
    /// May change the blocks of game masters.
    pub master: bool,
    /// May use the debug stick.
    pub debugs: bool,
    /// Respawn point in this world.
    pub respawn: Option<Pos>,
    /// One bit per hotbar slot that holds an item.
    pub hotbar: u16,
    /// Position of the feet.
    pub feet: [f64; 3],
}

/// A player using a hand on a block.
#[derive(Debug, Clone)]
pub struct UseContext {
    /// Player entity id.
    pub player: i32,
    /// Zero for the main hand.
    pub hand: u8,
    /// Held stack.
    pub item: ItemStack,
    /// Creative mode.
    pub creative: bool,
    /// False in adventure mode.
    pub may_build: bool,
    pub sneaking: bool,
    /// Clicked face.
    pub face: Dir,
    /// Absolute hit location.
    pub hit: [f64; 3],
    /// Hit inside the block.
    pub inside: bool,
    /// Player yaw.
    pub yaw: f32,
    /// Player pitch.
    pub pitch: f32,
    /// Eye position.
    pub eye: [f64; 3],
    /// Block interaction range.
    pub reach: f64,
    /// Work for the game.
    pub actions: Vec<UseAction>,
    /// More about the player.
    pub clicker: Clicker,
}

impl UseContext {
    /// True when the held item is a block that fits into a clicked block or next to it.
    pub fn places_block(&self, level: &dyn Level, clicked: Pos) -> bool {
        let info = magnetite_data::item_components::info(self.item.item);
        if self.item.count <= 0 || info.is_none_or(|i| i.block.is_none()) {
            return false;
        }
        let fits = |pos: Pos| {
            let place = PlaceContext {
                pos,
                clicked,
                face: self.face,
                hit: self.hit,
                yaw: self.yaw,
                pitch: self.pitch,
                sneaking: self.sneaking,
                replacing_clicked: pos == clicked,
                item: self.item.clone(),
                player: Some(self.player),
                dispensed: None,
            };
            let there = level.block(pos);
            behaviour(there).can_be_replaced(there, &place)
        };
        fits(clicked) || fits(crate::level::offset(clicked, self.face))
    }
}

/// Where and how a block is being placed.
#[derive(Debug, Clone)]
pub struct PlaceContext {
    /// Position the block goes to.
    pub pos: Pos,
    /// Clicked block.
    pub clicked: Pos,
    /// Clicked face.
    pub face: Dir,
    /// Absolute hit location.
    pub hit: [f64; 3],
    /// Player yaw.
    pub yaw: f32,
    /// Player pitch.
    pub pitch: f32,
    pub sneaking: bool,
    /// The clicked block itself is replaced.
    pub replacing_clicked: bool,
    /// Held stack.
    pub item: ItemStack,
    /// Player entity id.
    pub player: Option<i32>,
    /// Facing of the dispenser that places the block.
    pub dispensed: Option<Dir>,
}

impl PlaceContext {
    /// Horizontal direction the player faces.
    pub fn horizontal_facing(&self) -> Dir {
        Dir::from_yaw(self.yaw)
    }

    /// Directions a block tries to attach to. The clicked block comes first.
    pub fn nearest_looking_directions(&self) -> [Dir; 6] {
        let mut order = self.looks();
        if !self.replacing_clicked {
            let clicked = self.face.opposite();
            let at = order.iter().position(|&d| d == clicked).unwrap_or(0);
            order[..=at].rotate_right(1);
        }
        order
    }

    // Directions ordered by how directly the player looks along them.
    fn looks(&self) -> [Dir; 6] {
        use Dir::{Down, East, North, South, Up, West};
        match self.dispensed {
            Some(Down) => return [Down, North, East, South, West, Up],
            Some(Up) => return [Down, Up, North, East, South, West],
            Some(North) => return [Down, North, East, West, Up, South],
            Some(South) => return [Down, South, East, West, Up, North],
            Some(West) => return [Down, West, South, Up, North, East],
            Some(East) => return [Down, East, South, Up, North, West],
            None => {}
        }
        let pitch = self.pitch.to_radians();
        let yaw = -self.yaw.to_radians();
        let (sp, cp) = (pitch.sin(), pitch.cos());
        let (sy, cy) = (yaw.sin(), yaw.cos());
        let east = sy > 0.0;
        let up = sp < 0.0;
        let south = cy > 0.0;
        let xd = if east { sy } else { -sy };
        let yd = if up { -sp } else { sp };
        let zd = if south { cy } else { -cy };
        let xx = xd * cp;
        let zz = zd * cp;
        let x = if east { Dir::East } else { Dir::West };
        let y = if up { Dir::Up } else { Dir::Down };
        let z = if south { Dir::South } else { Dir::North };
        let order = |a: Dir, b: Dir, c: Dir| [a, b, c, c.opposite(), b.opposite(), a.opposite()];
        if xd > zd {
            if yd > xx {
                order(y, x, z)
            } else if zz > yd {
                order(x, z, y)
            } else {
                order(x, y, z)
            }
        } else if yd > zz {
            order(y, z, x)
        } else if xx > yd {
            order(z, x, y)
        } else {
            order(z, y, x)
        }
    }

    /// The direction the player looks along most directly.
    pub fn nearest_looking_direction(&self) -> Dir {
        self.looks()[0]
    }

    /// Nearest looking vertical direction.
    pub fn nearest_looking_vertical(&self) -> Dir {
        if self.pitch < 0.0 { Dir::Up } else { Dir::Down }
    }
}

/// Vanilla block behaviour.
#[allow(unused_variables)]
pub trait Behaviour: Sync {
    /// State to place.
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(default)
    }
    /// True when the state is replaced by placing the context item into it.
    fn can_be_replaced(&self, state: u32, ctx: &PlaceContext) -> bool {
        crate::state::is_replaceable(state)
            && (ctx.item.count <= 0
                || magnetite_data::block_data::item(state)
                    != magnetite_data::registries::ITEM.name(ctx.item.item as u32))
    }
    /// The block is about to be replaced.
    fn pre_remove(&self, level: &mut dyn Level, state: u32, pos: Pos) {}
    /// New state after a neighbour changed.
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        neighbor_pos: Pos,
        neighbor: u32,
    ) -> u32 {
        state
    }
    /// A neighbour block changed.
    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        source: u32,
        moved: bool,
    ) {
    }
    /// The state was just placed.
    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, old: u32, moved: bool) {}
    /// The state was just removed.
    fn affect_neighbors_after_removal(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        moved: bool,
    ) {
    }
    /// A player is about to break the block.
    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        player: i32,
        creative: bool,
    ) {
    }
    /// Runs before a player breaks the block.
    fn player_will_destroy_tool(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        player: i32,
        prevent_drops: bool,
    ) {
        self.player_will_destroy(level, state, pos, player, prevent_drops);
    }
    /// Scheduled tick.
    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {}
    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {}
    /// True when the state receives random ticks.
    fn is_randomly_ticking(&self, state: u32) -> bool {
        false
    }
    /// True when the state may stay at the position.
    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        true
    }
    /// Using the block with an empty hand or after the item passed.
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        UseResult::Pass
    }
    /// Using an item on the block.
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        UseResult::TryEmptyHand
    }
    /// A player left clicked the block.
    fn attack(&self, level: &mut dyn Level, state: u32, pos: Pos, player: i32) {}
    /// Block event handler.
    fn triggered_event(&self, level: &mut dyn Level, state: u32, pos: Pos, b0: u8, b1: u8) -> bool {
        false
    }
    /// True when the state emits redstone power.
    fn is_signal_source(&self, state: u32) -> bool {
        false
    }
    /// Weak power towards a direction.
    fn signal(&self, level: &dyn Level, state: u32, pos: Pos, dir: Dir) -> i32 {
        0
    }
    /// Strong power towards a direction.
    fn direct_signal(&self, level: &dyn Level, state: u32, pos: Pos, dir: Dir) -> i32 {
        0
    }
    /// Comparator output.
    fn analog_output(&self, level: &dyn Level, state: u32, pos: Pos) -> Option<i32> {
        None
    }
    /// Block entity created with the block.
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        None
    }
    /// Shape updates of blocks one step away.
    fn update_indirect_neighbour_shapes(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        flags: u32,
        limit: i32,
    ) {
    }
    /// The block was placed by an item, a player or a dispenser.
    fn placed_by(&self, level: &mut dyn Level, state: u32, pos: Pos, player: Option<i32>) {}
    /// True when entities inside the block matter.
    fn is_entity_sensitive(&self, state: u32) -> bool {
        false
    }
    /// An entity overlaps the block.
    fn entity_inside(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        entity: &crate::level::EntityRef,
    ) {
    }
    /// A projectile hit a face of the block at a point.
    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        hit: [f64; 3],
        face: Dir,
        shot: &Shot<'_>,
    ) {
    }
    /// True when redstone wire connects to the block from a side.
    fn wire_connects(&self, state: u32, dir: Option<Dir>) -> bool {
        self.is_signal_source(state) && dir.is_some()
    }
}

/// Behaviour of a plain block.
pub struct Plain;

impl Behaviour for Plain {}

static PLAIN: Plain = Plain;

/// Behaviour of the block owning a state.
pub fn behaviour(state: u32) -> &'static dyn Behaviour {
    static TABLE: OnceLock<Vec<&'static dyn Behaviour>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        magnetite_data::blocks::BLOCKS
            .iter()
            .map(|b| crate::registry::lookup(b.name).unwrap_or(&PLAIN))
            .collect()
    });
    let b = crate::state::info(state);
    let i = magnetite_data::blocks::BLOCKS
        .binary_search_by_key(&b.first_state, |x| x.first_state)
        .unwrap_or(0);
    table[i]
}
