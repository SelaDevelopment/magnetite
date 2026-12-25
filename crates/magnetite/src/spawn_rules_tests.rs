// The spawn rules of each type on a hand built level.

use super::*;
use std::cell::RefCell;

/// A level of a few blocks with even light, a biome and switches for the entity reads.
struct Mock {
    blocks: RefCell<HashMap<[i32; 3], u32>>,
    sky: i32,
    block: i32,
    darken: i32,
    biome: Option<u32>,
    surface: i32,
    facts: Facts,
    player_near: bool,
    occupied: bool,
}

impl Mock {
    fn new() -> Self {
        Self {
            blocks: RefCell::new(HashMap::new()),
            sky: 0,
            block: 0,
            darken: 0,
            biome: Some(magnetite_world::biome_id("minecraft:plains")),
            surface: 100,
            facts: Facts {
                dim: 0,
                sea: 63,
                seed: 0,
                difficulty: 2,
                monsters: true,
                thundering: false,
                day_time: 0,
                border: ([0.0, 0.0], 0.0),
            },
            player_near: false,
            occupied: false,
        }
    }

    fn set(&self, p: [i32; 3], name: &str) {
        let s = blocks::default_state(name).unwrap_or_else(|| panic!("{name}"));
        self.blocks.borrow_mut().insert(p, s);
    }

    // A floor block under the spot at y 64.
    fn floor(self, name: &str) -> Self {
        self.set([0, 63, 0], name);
        self
    }

    fn lit(mut self, sky: i32, block: i32) -> Self {
        self.sky = sky;
        self.block = block;
        self
    }
}

impl SpawnLevel for Mock {
    fn state(&self, p: [i32; 3]) -> u32 {
        self.blocks.borrow().get(&p).copied().unwrap_or(0)
    }
    fn sky(&self, _p: [i32; 3]) -> i32 {
        self.sky
    }
    fn block_light(&self, _p: [i32; 3]) -> i32 {
        self.block
    }
    fn darken(&self) -> i32 {
        self.darken
    }
    fn biome(&self, _p: [i32; 3]) -> Option<u32> {
        self.biome
    }
    fn surface(&self, _x: i32, _z: i32) -> i32 {
        self.surface
    }
    fn facts(&self) -> &Facts {
        &self.facts
    }
    fn survival_player_near(&self, _at: Vec3, _range: f64) -> bool {
        self.player_near
    }
    fn occupied(&self, _b: &Aabb) -> bool {
        self.occupied
    }
    fn collides(&self, b: &Aabb) -> bool {
        let p = [
            mth::floor(b.min.x),
            mth::floor(b.min.y),
            mth::floor(b.min.z),
        ];
        !blocks::collision_boxes(self.state(p)).is_empty()
    }
    fn in_structure(&self, _p: [i32; 3], _accept: &dyn Fn(&str) -> bool) -> bool {
        false
    }
    fn inhabited(&self, _p: [i32; 3]) -> i64 {
        0
    }
}

const AT: [i32; 3] = [0, 64, 0];

fn kind(name: &str) -> &'static EntityTypeInfo {
    magnetite_data::entities::by_name(name).unwrap_or_else(|| panic!("{name}"))
}

// How often the rules of a type pass in a level over many random draws.
fn passes(l: &Mock, name: &str) -> usize {
    let k = kind(name);
    (0..400)
        .filter(|&s| rules_ok(l, k, AT, &mut Rng::xoroshiro(s)))
        .count()
}

fn always(l: &Mock, name: &str) -> bool {
    passes(l, name) == 400
}

fn never(l: &Mock, name: &str) -> bool {
    passes(l, name) == 0
}

#[test]
fn every_registered_type_has_its_placement() {
    assert_eq!(placement(kind("minecraft:zombie")), Placement::Ground);
    assert_eq!(placement(kind("minecraft:cod")), Placement::Water);
    assert_eq!(placement(kind("minecraft:drowned")), Placement::Water);
    assert_eq!(placement(kind("minecraft:axolotl")), Placement::Water);
    assert_eq!(placement(kind("minecraft:strider")), Placement::Lava);
    assert_eq!(placement(kind("minecraft:fox")), Placement::Anywhere);
    assert_eq!(placement(kind("minecraft:bat")), Placement::Ground);
    // Types SpawnPlacements leaves out have no restrictions.
    assert_eq!(
        placement(kind("minecraft:zombie_nautilus")),
        Placement::Anywhere
    );
    assert!(leaves_heightmap(kind("minecraft:ocelot")));
    assert!(leaves_heightmap(kind("minecraft:parrot")));
    assert!(!leaves_heightmap(kind("minecraft:cow")));
}

#[test]
fn monsters_need_the_dark_and_any_light_ones_do_not() {
    let dark = Mock::new().floor("stone");
    assert!(passes(&dark, "minecraft:zombie") > 0);
    // A torch lights the spot.
    let torch = Mock::new().floor("stone").lit(0, 1);
    assert!(never(&torch, "minecraft:zombie"));
    assert!(always(&torch, "minecraft:blaze"));
    assert!(always(&torch, "minecraft:zoglin"));
    // Daylight keeps them away.
    let day = Mock::new().floor("stone").lit(15, 0);
    assert!(never(&day, "minecraft:skeleton"));
    let mut night = Mock::new().floor("stone").lit(15, 0);
    night.darken = 11;
    assert!(passes(&night, "minecraft:skeleton") > 0);
    // The nether tolerates block light up to its limit.
    let mut nether = Mock::new().floor("netherrack").lit(0, 7);
    nether.facts.dim = 1;
    assert!(passes(&nether, "minecraft:skeleton") > 0);
    // Glass is no floor for any of them.
    let glass = Mock::new().floor("glass");
    assert!(never(&glass, "minecraft:zombie"));
    assert!(never(&glass, "minecraft:blaze"));
}
