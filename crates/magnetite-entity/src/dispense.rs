// Data driven dispense behaviours of items.

use crate::item_info;
use crate::item_nbt::{item_to_nbt, tag_to_json};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack};
use serde_json::Value;

/// A random float source.
#[derive(Debug, Clone, PartialEq)]
pub enum FloatProvider {
    /// Always the same value.
    Constant(f32),
    /// Uniform between a minimum and an exclusive maximum.
    Uniform(f32, f32),
    /// Normal with a mean and deviation.
    ClampedNormal(f32, f32, f32, f32),
    /// Trapezoid between a minimum and maximum with a flat plateau.
    Trapezoid(f32, f32, f32),
}

/// Random numbers a float provider draws from.
pub trait Draw {
    /// Float from zero up to one.
    fn float(&mut self) -> f32;
    /// Normal with mean zero and deviation one.
    fn gaussian(&mut self) -> f64;
}

impl Draw for crate::math::Rng {
    fn float(&mut self) -> f32 {
        self.next_float()
    }

    fn gaussian(&mut self) -> f64 {
        self.next_gaussian()
    }
}

/// A gaussian by the polar method from doubles of zero up to one.
pub fn polar_gaussian(double: &mut dyn FnMut() -> f64) -> f64 {
    loop {
        let x = 2.0 * double() - 1.0;
        let y = 2.0 * double() - 1.0;
        let r = x * x + y * y;
        if r < 1.0 && r != 0.0 {
            return x * (-2.0 * r.ln() / r).sqrt();
        }
    }
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        _ => v.as_f64(),
    }
}

fn field(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(number)
}

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

impl FloatProvider {
    /// Reads a plain number or a typed provider object.
    pub fn parse(v: &Value) -> Option<FloatProvider> {
        if let Some(n) = number(v) {
            return Some(FloatProvider::Constant(n as f32));
        }
        let f = |k: &str| field(v, k).map(|n| n as f32);
        Some(match short(v.get("type")?.as_str()?) {
            "constant" => FloatProvider::Constant(f("value")?),
            "uniform" => FloatProvider::Uniform(f("min_inclusive")?, f("max_exclusive")?),
            "clamped_normal" => {
                FloatProvider::ClampedNormal(f("mean")?, f("deviation")?, f("min")?, f("max")?)
            }
            "trapezoid" => FloatProvider::Trapezoid(f("min")?, f("max")?, f("plateau")?),
            _ => return None,
        })
    }

    /// Draws a value.
    pub fn sample(&self, r: &mut dyn Draw) -> f32 {
        match *self {
            FloatProvider::Constant(c) => c,
            FloatProvider::Uniform(min, max) => r.float() * (max - min) + min,
            FloatProvider::ClampedNormal(mean, dev, min, max) => {
                (mean + r.gaussian() as f32 * dev).max(min).min(max)
            }
            FloatProvider::Trapezoid(min, max, plateau) => {
                let range = max - min;
                let start = (range - plateau) / 2.0;
                let end = range - start;
                min + r.float() * end + r.float() * start
            }
        }
    }
}

/// The sound a shot plays.
#[derive(Debug, Clone, PartialEq)]
pub struct DispenseSound {
    /// Sound event name.
    pub sound: String,
    /// Volume source.
    pub volume: FloatProvider,
    /// Pitch source.
    pub pitch: FloatProvider,
}

impl DispenseSound {
    /// The dispenser launch sound a shot plays when it names none.
    pub fn launch() -> DispenseSound {
        DispenseSound {
            sound: "minecraft:block.dispenser.launch".into(),
            volume: FloatProvider::Constant(1.0),
            pitch: FloatProvider::Constant(1.2),
        }
    }

    fn parse(v: &Value) -> Option<DispenseSound> {
        let sound = match v.get("sound")? {
            Value::String(s) => s.clone(),
            other => other.get("sound_id")?.as_str()?.to_owned(),
        };
        Some(DispenseSound {
            sound,
            volume: FloatProvider::parse(v.get("volume")?)?,
            pitch: FloatProvider::parse(v.get("pitch")?)?,
        })
    }
}

/// Settings of a projectile shot.
#[derive(Debug, Clone, PartialEq)]
pub struct Shoot {
    /// Added to the spawn point.
    pub offset: [f64; 3],
    /// How far along the facing the projectile starts.
    pub scale: f64,
    /// Spread of the shot.
    pub uncertainty: f32,
    /// Speed of the shot.
    pub power: f32,
    /// Sound of a shot.
    pub sound: Option<DispenseSound>,
}

impl Shoot {
    /// The shot of items without one.
    pub const DEFAULT: Shoot = Shoot {
        offset: [0.0, 0.1, 0.0],
        scale: 0.699999988079071,
        uncertainty: 6.0,
        power: 1.1,
        sound: None,
    };

    fn parse(v: &Value) -> Option<Shoot> {
        let o = v.get("offset")?.as_array()?;
        if o.len() != 3 {
            return None;
        }
        let offset = [number(&o[0])?, number(&o[1])?, number(&o[2])?];
        let ranged = |k: &str| {
            field(v, k)
                .map(|n| n as f32)
                .filter(|n| (0.0..=128.0).contains(n))
        };
        let sound = match v.get("sound") {
            Some(s) => Some(DispenseSound::parse(s)?),
            None => None,
        };
        Some(Shoot {
            offset,
            scale: field(v, "scale")?,
            uncertainty: ranged("uncertainty")?,
            power: ranged("power")?,
            sound,
        })
    }
}

/// One dispense behaviour of a list.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// Brushes a scute off an armadillo.
    BrushArmadillo,
    /// Charges a respawn anchor.
    ChargeRespawnAnchor,
    /// Turns dirt into mud with a water bottle.
    ConvertToMud,
    /// Drops one item.
    DropItem,
    /// Empties a filled bucket in front.
    EmptyBucket,
    /// Puts the item on a living entity in front.
    Equip,
    /// Gives a chest to a tamed donkey, mule or llama.
    EquipChest,
    /// Feeds the item to a sulfur cube.
    EquipSulfurCube,
    /// Fills a bottle from water or a full hive.
    FillBottle,
    /// Fills a bucket from the block in front.
    FillBucket,
    /// Uses bone meal on the block in front.
    GrowPlant,
    /// Lights fire, candles, campfires, tnt or a sulfur cube.
    Ignite,
    /// Puts one item into the container in front.
    InsertIntoContainer,
    /// Places an armor stand.
    PlaceArmorStand,
    /// Places the boat the item names.
    PlaceBoat,
    /// Places the minecart the item names.
    PlaceMinecart,
    /// Places the block of a block item.
    PlaceBlock,
    /// Shears a hive or an entity in front.
    Shear,
    /// Shoots the item as a projectile.
    ShootProjectile(Shoot),
    /// Finishes a golem with a carved pumpkin.
    SpawnGolemFromCarvedPumpkin,
    /// Spawns the mob the item names.
    SpawnMob,
    /// Spawns primed tnt.
    SpawnTnt,
    /// Finishes a wither with a wither skeleton skull.
    SpawnWitherFromWitherSkeletonSkull,
    /// Runs a block transformer.
    TransformBlock(Value),
}

impl Kind {
    /// Reads one behaviour object.
    pub fn parse(v: &Value) -> Option<Kind> {
        Some(match short(v.get("type")?.as_str()?) {
            "brush_armadillo" => Kind::BrushArmadillo,
            "charge_respawn_anchor" => Kind::ChargeRespawnAnchor,
            "convert_to_mud" => Kind::ConvertToMud,
            "drop_item" => Kind::DropItem,
            "empty_bucket" => Kind::EmptyBucket,
            "equip" => Kind::Equip,
            "equip_chest" => Kind::EquipChest,
            "equip_sulfur_cube" => Kind::EquipSulfurCube,
            "fill_bottle" => Kind::FillBottle,
            "fill_bucket" => Kind::FillBucket,
            "grow_plant" => Kind::GrowPlant,
            "ignite" => Kind::Ignite,
            "insert_into_container" => Kind::InsertIntoContainer,
            "place_armor_stand" => Kind::PlaceArmorStand,
            "place_boat" => Kind::PlaceBoat,
            "place_minecart" => Kind::PlaceMinecart,
            "place_block" => Kind::PlaceBlock,
            "shear" => Kind::Shear,
            "shoot_projectile" => Kind::ShootProjectile(Shoot::parse(v)?),
            "spawn_golem_from_carved_pumpkin" => Kind::SpawnGolemFromCarvedPumpkin,
            "spawn_mob" => Kind::SpawnMob,
            "spawn_tnt" => Kind::SpawnTnt,
            "spawn_wither_from_wither_skeleton_skull" => Kind::SpawnWitherFromWitherSkeletonSkull,
            "transform_block" => match v.get("transformer")? {
                t @ (Value::String(_) | Value::Array(_)) => Kind::TransformBlock(t.clone()),
                _ => return None,
            },
            _ => return None,
        })
    }
}

/// Behaviours of a list.
pub fn parse_list(v: &Value) -> Vec<Kind> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Kind::parse)
        .collect()
}

/// Data file path of a registry entry.
pub fn registry_path(dir: &str, id: &str) -> String {
    match id.split_once(':') {
        None | Some(("minecraft", _)) => format!("{dir}/{}.json", short(id)),
        Some(_) => format!("{dir}/{id}.json"),
    }
}

/// Behaviours of a dispense behavior registry entry.
pub fn registry_entry(id: &str) -> Option<Vec<Kind>> {
    let v = magnetite_data::files::data_json(&registry_path("dispense_behavior", id))?;
    Some(parse_list(&v))
}

/// Behaviours a component value names.
pub fn resolve(v: &Value) -> Vec<Kind> {
    match v {
        Value::String(id) => registry_entry(id).unwrap_or_default(),
        Value::Array(_) => parse_list(v),
        _ => Vec::new(),
    }
}

/// Behaviours of a stack from its own component or its item default.
pub fn of_stack(stack: &ItemStack) -> Vec<Kind> {
    match item_info::patched(stack, "dispense_behavior") {
        Some(ComponentValue::Nbt(t)) => resolve(&tag_to_json(t)),
        Some(_) => Vec::new(),
        None => item_info::default_component(stack, "dispense_behavior")
            .map(resolve)
            .unwrap_or_default(),
    }
}

/// The first shot of a stack.
pub fn first_shot(stack: &ItemStack) -> Shoot {
    of_stack(stack)
        .into_iter()
        .find_map(|k| match k {
            Kind::ShootProjectile(s) => Some(s),
            _ => None,
        })
        .unwrap_or(Shoot::DEFAULT)
}

/// Entity type an item flies as.
pub fn projectile_entity(stack: &ItemStack) -> Option<&'static str> {
    let name = magnetite_data::registries::ITEM.name(u32::try_from(stack.item).ok()?)?;
    Some(match short(name) {
        "arrow" | "tipped_arrow" => "minecraft:arrow",
        "spectral_arrow" => "minecraft:spectral_arrow",
        "egg" | "blue_egg" | "brown_egg" => "minecraft:egg",
        "snowball" => "minecraft:snowball",
        "ice_ball" => "minecraft:ice_ball",
        "experience_bottle" => "minecraft:experience_bottle",
        "splash_potion" => "minecraft:splash_potion",
        "lingering_potion" => "minecraft:lingering_potion",
        "fire_charge" => "minecraft:small_fireball",
        "wind_charge" => "minecraft:wind_charge",
        "firework_rocket" => "minecraft:firework_rocket",
        "trident" => "minecraft:trident",
        _ => return None,
    })
}

/// Saved data of a projectile an item became.
pub fn projectile_data(kind: &str, stack: &ItemStack, motion: [f64; 3]) -> Compound {
    let mut one = stack.clone();
    one.count = 1;
    let mut data = Compound::new();
    data.insert(
        "Motion".into(),
        Tag::List(motion.iter().map(|&d| Tag::Double(d)).collect()),
    );
    match kind {
        // Arrows from items may be picked up again and keep the item.
        "minecraft:arrow" | "minecraft:spectral_arrow" | "minecraft:trident" => {
            data.insert("pickup".into(), Tag::Byte(1));
            data.insert("item".into(), Tag::Compound(item_to_nbt(&one)));
        }
        // A shot rocket flies straight.
        "minecraft:firework_rocket" => {
            let time = crate::flight_time(&one, &mut crate::entity_rng());
            data.insert("LifeTime".into(), Tag::Int(time));
            data.insert("ShotAtAngle".into(), Tag::from(true));
            data.insert("FireworksItem".into(), Tag::Compound(item_to_nbt(&one)));
        }
        _ => {
            data.insert("Item".into(), Tag::Compound(item_to_nbt(&one)));
        }
    }
    // A shot wind charge does not speed up.
    if kind == "minecraft:wind_charge" {
        data.insert("acceleration_power".into(), Tag::Double(0.0));
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_data::registries::{DATA_COMPONENT_TYPE, ITEM};
    use magnetite_protocol::types::TypedComponent;
    use serde_json::json;

    fn stack(name: &str) -> ItemStack {
        ItemStack::new(ITEM.id(name).unwrap() as i32, 1)
    }

    fn with_component(mut s: ItemStack, t: Tag) -> ItemStack {
        let kind = DATA_COMPONENT_TYPE
            .id("minecraft:dispense_behavior")
            .unwrap() as i32;
        s.components.added.push(TypedComponent {
            kind,
            value: ComponentValue::Nbt(t),
        });
        s
    }

    struct Fixed(Vec<f32>);

    impl Draw for Fixed {
        fn float(&mut self) -> f32 {
            self.0.remove(0)
        }

        fn gaussian(&mut self) -> f64 {
            3.0
        }
    }

    #[test]
    fn item_defaults_name_registry_entries() {
        assert_eq!(
            of_stack(&stack("minecraft:stick")),
            vec![Kind::EquipSulfurCube, Kind::DropItem]
        );
        let ball = of_stack(&stack("minecraft:snowball"));
        assert_eq!(ball, vec![Kind::ShootProjectile(Shoot::DEFAULT)]);
        assert_eq!(
            of_stack(&stack("minecraft:honeycomb"))[0],
            Kind::TransformBlock(json!("minecraft:honeycomb"))
        );
        assert_eq!(
            registry_entry("minecraft:dropper"),
            Some(vec![Kind::InsertIntoContainer, Kind::DropItem])
        );
    }

    #[test]
    fn a_patched_component_wins_over_the_default() {
        let by_id = with_component(
            stack("minecraft:stick"),
            Tag::String("minecraft:tnt".into()),
        );
        assert_eq!(
            of_stack(&by_id),
            vec![Kind::EquipSulfurCube, Kind::SpawnTnt]
        );
        let mut shot = Compound::new();
        shot.insert("type".into(), Tag::String("shoot_projectile".into()));
        shot.insert(
            "offset".into(),
            Tag::List(vec![Tag::Double(0.0), Tag::Double(0.5), Tag::Double(0.0)]),
        );
        shot.insert("scale".into(), Tag::Double(2.0));
        shot.insert("power".into(), Tag::Float(3.0));
        shot.insert("uncertainty".into(), Tag::Float(0.0));
        let mut bad = Compound::new();
        bad.insert("type".into(), Tag::String("minecraft:nothing".into()));
        let inline = with_component(
            stack("minecraft:snowball"),
            Tag::List(vec![Tag::Compound(shot), Tag::Compound(bad)]),
        );
        let got = of_stack(&inline);
        assert_eq!(got.len(), 1, "the unknown type is left out");
        let Kind::ShootProjectile(s) = &got[0] else {
            panic!("{got:?}");
        };
        assert_eq!((s.offset, s.scale, s.power), ([0.0, 0.5, 0.0], 2.0, 3.0));
        assert_eq!(first_shot(&inline).power, 3.0);
        assert_eq!(first_shot(&stack("minecraft:stick")), Shoot::DEFAULT);
    }

    #[test]
    fn shots_read_their_sounds() {
        let Some(Kind::ShootProjectile(fire)) =
            registry_entry("fire_charge").and_then(|l| l.into_iter().next())
        else {
            panic!("fire charge shot");
        };
        let sound = fire.sound.expect("a sound");
        assert_eq!(sound.sound, "minecraft:entity.blaze.shoot");
        assert_eq!(sound.volume, FloatProvider::Constant(2.0));
        assert_eq!(sound.pitch, FloatProvider::Trapezoid(0.8, 1.2, 0.0));
        let Kind::ShootProjectile(wind) = &resolve(&json!("minecraft:wind_charge"))[0] else {
            panic!("wind charge shot");
        };
        let pitch = &wind.sound.as_ref().unwrap().pitch;
        assert_eq!(pitch, &FloatProvider::Uniform(0.33333334, 0.5));
        assert_eq!(DispenseSound::launch().pitch, FloatProvider::Constant(1.2));
        let out_of_range = json!([{"type": "shoot_projectile", "offset": [0, 0, 0], "scale": 1.0,
            "power": 200.0, "uncertainty": 1.0}]);
        assert!(parse_list(&out_of_range).is_empty());
    }

    #[test]
    fn providers_sample_like_vanilla() {
        let trap = FloatProvider::Trapezoid(0.8, 1.2, 0.0);
        assert!((trap.sample(&mut Fixed(vec![0.5, 0.5])) - 1.0).abs() < 1e-6);
        let uni = FloatProvider::Uniform(1.0, 3.0);
        assert!((uni.sample(&mut Fixed(vec![0.25])) - 1.5).abs() < 1e-6);
        let normal = FloatProvider::ClampedNormal(0.0, 1.0, -2.0, 2.0);
        assert_eq!(normal.sample(&mut Fixed(Vec::new())), 2.0);
        let parsed = FloatProvider::parse(&json!({"type": "minecraft:constant", "value": 4}));
        assert_eq!(parsed, Some(FloatProvider::Constant(4.0)));
        let mut d = [0.9, 0.1, 0.2, 0.3].into_iter();
        let g = polar_gaussian(&mut || d.next().unwrap_or(0.5));
        assert!(g.is_finite());
    }

    #[test]
    fn items_shoot_as_their_entities() {
        assert_eq!(
            projectile_entity(&stack("minecraft:ice_ball")),
            Some("minecraft:ice_ball")
        );
        assert_eq!(
            projectile_entity(&stack("minecraft:fire_charge")),
            Some("minecraft:small_fireball")
        );
        assert_eq!(projectile_entity(&stack("minecraft:stick")), None);
        let arrow = projectile_data(
            "minecraft:arrow",
            &stack("minecraft:arrow"),
            [1.0, 0.0, 0.0],
        );
        assert_eq!(arrow.get("pickup").and_then(Tag::as_i64), Some(1));
        assert!(arrow.contains_key("item"));
        let wind = projectile_data(
            "minecraft:wind_charge",
            &stack("minecraft:wind_charge"),
            [0.0; 3],
        );
        assert!(wind.contains_key("acceleration_power") && wind.contains_key("Item"));
    }

    #[test]
    fn every_item_that_shoots_loads_as_its_entity() {
        let mut seen = 0;
        for id in 0..ITEM.len() as i32 {
            let item = ItemStack::new(id, 3);
            let Some(kind) = projectile_entity(&item) else {
                continue;
            };
            let data = projectile_data(kind, &item, [0.5, 0.25, 0.0]);
            let at = crate::Vec3::new(0.5, 64.0, 0.5);
            let e = crate::nbt::entity_from_nbt(kind, at, &data, 1).expect(kind);
            assert_eq!(e.kind.name, kind);
            assert_eq!(e.vel.to_array(), [0.5, 0.25, 0.0], "{kind}");
            seen += 1;
        }
        assert!(seen > 8, "{seen} kinds");
    }

    #[test]
    fn shot_rockets_keep_their_item_and_fly_for_its_time() {
        let mut rocket = stack("minecraft:firework_rocket");
        rocket.count = 5;
        let kind = "minecraft:firework_rocket";
        let data = projectile_data(kind, &rocket, [1.0, 0.0, 0.0]);
        let e = crate::nbt::entity_from_nbt(kind, crate::Vec3::ZERO, &data, 1).expect(kind);
        let Some(crate::Ext::Firework(f)) = e.ext() else {
            panic!("a rocket");
        };
        assert_eq!((f.item.item, f.item.count), (rocket.item, 1));
        assert!(f.shot_at_angle);
        // A plain rocket counts as flight one.
        assert!((20..=31).contains(&f.lifetime), "{}", f.lifetime);
        let empty = crate::nbt::entity_from_nbt(kind, crate::Vec3::ZERO, &Compound::new(), 1);
        let Some(crate::Ext::Firework(f)) = empty.as_ref().and_then(|e| e.ext()) else {
            panic!("a rocket without data");
        };
        assert_eq!(
            (f.item.item, f.lifetime, f.shot_at_angle),
            (rocket.item, 0, false)
        );
    }
}
