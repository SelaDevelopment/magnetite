// What blocks mean for a mob that looks for a way.

use crate::mob::control::in_block_tag;
use crate::mob::grief::prop;
use crate::physics::BlockView;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_facts::PATH_KINDS;
use magnetite_data::{block_data, light, network};
use std::cell::Cell;
use std::sync::{Arc, RwLock};

/// How a block is walked, flown or swum through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub(crate) enum PathKind {
    #[default]
    Blocked,
    Open,
    Walkable,
    WalkableDoor,
    DropDown,
    PowderSnow,
    OnTopOfPowderSnow,
    Fence,
    Lava,
    Water,
    WaterBorder,
    Rail,
    UnpassableRail,
    FireInNeighbor,
    Fire,
    DamagingInNeighbor,
    Damaging,
    DoorOpen,
    DoorWoodClosed,
    DoorIronClosed,
    Breach,
    Leaves,
    Sticky,
    AvoidInAir,
    DamageCautious,
    OnTopOfDropDown,
    BigMobsCloseToDanger,
}

use PathKind::*;

/// Cost of every kind of block. Mobs never enter a negative one.
pub(crate) type Costs = [f32; PATH_KINDS];

/// Every kind in the order of its number.
pub(super) const ALL: [PathKind; PATH_KINDS] = [
    Blocked,
    Open,
    Walkable,
    WalkableDoor,
    DropDown,
    PowderSnow,
    OnTopOfPowderSnow,
    Fence,
    Lava,
    Water,
    WaterBorder,
    Rail,
    UnpassableRail,
    FireInNeighbor,
    Fire,
    DamagingInNeighbor,
    Damaging,
    DoorOpen,
    DoorWoodClosed,
    DoorIronClosed,
    Breach,
    Leaves,
    Sticky,
    AvoidInAir,
    DamageCautious,
    OnTopOfDropDown,
    BigMobsCloseToDanger,
];

/// The kind with a number.
pub(crate) fn numbered(n: i32) -> PathKind {
    usize::try_from(n)
        .ok()
        .and_then(|i| ALL.get(i).copied())
        .unwrap_or_default()
}

// Kinds that a block tag decides in the order they are asked.
const TAGS: [(PathKind, &str); 9] = [
    (Open, "minecraft:pathfinding/open"),
    (DropDown, "minecraft:pathfinding/drop_down"),
    (PowderSnow, "minecraft:pathfinding/powder_snow"),
    (Rail, "minecraft:pathfinding/rails"),
    (Damaging, "minecraft:pathfinding/damaging"),
    (Leaves, "minecraft:pathfinding/leaves"),
    (Sticky, "minecraft:pathfinding/sticky"),
    (AvoidInAir, "minecraft:pathfinding/avoid_in_air"),
    (DamageCautious, "minecraft:pathfinding/damage_cautious"),
];

fn burns(state: u32, name: &str) -> bool {
    matches!(
        name,
        "minecraft:lava" | "minecraft:magma_block" | "minecraft:lava_cauldron"
    ) || in_block_tag(state, "minecraft:fire")
        || in_block_tag(state, "minecraft:campfires") && prop(state, "lit") == Some("true")
}

fn read(state: u32) -> PathKind {
    if let Some((kind, _)) = TAGS.iter().find(|(_, tag)| in_block_tag(state, tag)) {
        return *kind;
    }
    let Some(block) = blocks::block_of_state(state) else {
        return Blocked;
    };
    let fluid = blocks::fluid(state);
    let open = || prop(state, "open") == Some("true");
    if fluid == Fluid::Lava {
        Lava
    } else if burns(state, block.name) {
        Fire
    } else if block_data::is_a(state, "DoorBlock") {
        match (
            open(),
            in_block_tag(state, "minecraft:mob_interactable_doors"),
        ) {
            (true, _) => DoorOpen,
            (false, true) => DoorWoodClosed,
            (false, false) => DoorIronClosed,
        }
    } else if in_block_tag(state, "minecraft:fences")
        || in_block_tag(state, "minecraft:walls")
        || block_data::is_a(state, "FenceGateBlock") && !open()
    {
        Fence
    } else if !blocks::walks_through(state) {
        Blocked
    } else if fluid == Fluid::Water {
        Water
    } else {
        Open
    }
}

type Table = Arc<[PathKind]>;

/// The kind of every block state under the current tags.
pub(super) fn table() -> Table {
    static TABLE: RwLock<Option<(u64, Table)>> = RwLock::new(None);
    let now = network::tags_generation();
    let held = TABLE.read().ok().and_then(|t| t.clone());
    if let Some((_, table)) = held.filter(|(at, _)| *at == now) {
        return table;
    }
    let table: Table = (0..light::state_count() as u32).map(read).collect();
    if let Ok(mut t) = TABLE.write() {
        *t = Some((now, table.clone()));
    }
    table
}

// A block position with its kind and the search it was read in.
#[derive(Debug, Clone, Copy, Default)]
struct Seen {
    at: [i32; 3],
    search: u32,
    kind: PathKind,
}

const SLOTS: usize = 4096;

thread_local! {
    static SEEN: Cell<Vec<Seen>> = const { Cell::new(Vec::new()) };
    static SEARCH: Cell<u32> = const { Cell::new(0) };
}

/// Kinds of single blocks remembered for one search.
pub(super) struct Blocks<'a, V> {
    pub view: &'a V,
    table: Table,
    seen: Vec<Seen>,
    search: u32,
}

impl<'a, V: BlockView> Blocks<'a, V> {
    pub fn new(view: &'a V) -> Self {
        let mut seen = SEEN.take();
        let mut search = SEARCH.get().wrapping_add(1);
        if seen.len() != SLOTS || search == 0 {
            seen = vec![Seen::default(); SLOTS];
            search = 1;
        }
        SEARCH.set(search);
        Self {
            view,
            table: table(),
            seen,
            search,
        }
    }

    /// The kind of a single block.
    pub fn at(&mut self, at: [i32; 3]) -> PathKind {
        let [x, y, z] = at.map(|v| v as u32 as usize);
        let slot = (x & 15 | (z & 15) << 4 | (y & 15) << 8) & (SLOTS - 1);
        let held = self.seen[slot];
        if held.search == self.search && held.at == at {
            return held.kind;
        }
        let state = self.view.block(at[0], at[1], at[2]);
        let kind = self.table.get(state as usize).copied().unwrap_or(Blocked);
        self.seen[slot] = Seen {
            at,
            search: self.search,
            kind,
        };
        kind
    }
}

impl<V> Drop for Blocks<'_, V> {
    fn drop(&mut self) {
        SEEN.set(std::mem::take(&mut self.seen));
    }
}
