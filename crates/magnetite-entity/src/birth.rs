// Why and where entities came into the world.

use magnetite_nbt::{Compound, Tag};

// Saved key of the spawn reason.
const REASON_KEY: &str = "Paper.SpawnReason";
// Saved key that marks entities from a mob spawner.
const SPAWNER_KEY: &str = "Paper.FromMobSpawner";
// Key of the trial spawner in the data of a new mob.
const TRIAL_KEY: &str = "mm_trial_spawner";
// Saved key of the place an entity first joined at.
const ORIGIN_KEY: &str = "Paper.Origin";
// Saved key of the ticks an entity lived.
const LIVED_KEY: &str = "Spigot.ticksLived";
// Saved key of the world of that place.
const ORIGIN_WORLD_KEY: &str = "mm_origin_world";

macro_rules! reasons {
    ($($variant:ident = $name:literal),* $(,)?) => {
        /// Why an entity came into the world.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum SpawnReason {
            $(#[doc = $name] $variant,)*
            /// No known reason.
            #[default]
            Default,
        }

        impl SpawnReason {
            /// The name plugins know the reason by.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                    Self::Default => "DEFAULT",
                }
            }

            /// The reason with this name.
            pub fn by_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)*
                    "DEFAULT" => Some(Self::Default),
                    _ => None,
                }
            }
        }
    };
}

reasons! {
    Natural = "NATURAL",
    Jockey = "JOCKEY",
    ChunkGen = "CHUNK_GEN",
    Spawner = "SPAWNER",
    TrialSpawner = "TRIAL_SPAWNER",
    Egg = "EGG",
    SpawnerEgg = "SPAWNER_EGG",
    Lightning = "LIGHTNING",
    BuildSnowman = "BUILD_SNOWMAN",
    BuildIronGolem = "BUILD_IRONGOLEM",
    BuildCopperGolem = "BUILD_COPPERGOLEM",
    BuildWither = "BUILD_WITHER",
    VillageDefense = "VILLAGE_DEFENSE",
    VillageInvasion = "VILLAGE_INVASION",
    Breeding = "BREEDING",
    SlimeSplit = "SLIME_SPLIT",
    Reinforcements = "REINFORCEMENTS",
    NetherPortal = "NETHER_PORTAL",
    DispenseEgg = "DISPENSE_EGG",
    Infection = "INFECTION",
    Cured = "CURED",
    OcelotBaby = "OCELOT_BABY",
    SilverfishBlock = "SILVERFISH_BLOCK",
    Mount = "MOUNT",
    Trap = "TRAP",
    EnderPearl = "ENDER_PEARL",
    ShoulderEntity = "SHOULDER_ENTITY",
    Drowned = "DROWNED",
    Sheared = "SHEARED",
    Explosion = "EXPLOSION",
    Raid = "RAID",
    Patrol = "PATROL",
    Beehive = "BEEHIVE",
    PiglinZombified = "PIGLIN_ZOMBIFIED",
    Spell = "SPELL",
    Frozen = "FROZEN",
    Metamorphosis = "METAMORPHOSIS",
    Duplication = "DUPLICATION",
    Command = "COMMAND",
    Enchantment = "ENCHANTMENT",
    Trident = "TRIDENT",
    OminousItemSpawner = "OMINOUS_ITEM_SPAWNER",
    Bucket = "BUCKET",
    PotionEffect = "POTION_EFFECT",
    Reanimate = "REANIMATE",
    Rehydration = "REHYDRATION",
    Custom = "CUSTOM",
}

/// Writes a spawn reason into saved entity data.
pub fn spawn_reason(tag: &mut Compound, reason: SpawnReason) {
    tag.insert(REASON_KEY.into(), Tag::from(reason.name()));
}

/// Names the trial spawner in the data of a mob it is about to spawn.
pub fn trial_spawner(tag: &mut Compound, at: [i32; 3]) {
    tag.insert(TRIAL_KEY.into(), Tag::IntArray(at.to_vec()));
}

/// How an entity came into the world.
#[derive(Clone, Debug, Default)]
pub struct Birth {
    /// Why it spawned.
    pub reason: SpawnReason,
    /// Why plugins are told it spawns when it keeps an older reason.
    pub told: Option<SpawnReason>,
    /// True once plugins were asked about it.
    pub asked: bool,
    /// True when a mob spawner made it.
    pub from_spawner: bool,
    /// The trial spawner that is making it.
    pub trial: Option<[i32; 3]>,
    /// Place it first joined a world at.
    pub origin: Option<[f64; 3]>,
    /// World of that place.
    pub origin_dim: Option<u8>,
    /// Ticks it lived before it was loaded.
    pub lived: i32,
}

/// The ticks lived of a save.
pub fn lived(tag: &Compound) -> i32 {
    tag.get(LIVED_KEY).and_then(Tag::as_i64).unwrap_or(0) as i32
}

/// Writes the ticks lived into a save.
pub fn save_lived(tag: &mut Compound, ticks: i32) {
    tag.insert(LIVED_KEY.into(), Tag::Int(ticks));
}

impl Birth {
    /// The reason plugins hear when it joins.
    pub fn heard(&self) -> SpawnReason {
        self.told.unwrap_or(self.reason)
    }

    /// Writes the saved fields of an entity in this world.
    pub(crate) fn save(&self, tag: &mut Compound, dim: u8) {
        if self.reason != SpawnReason::Default {
            spawn_reason(tag, self.reason);
        }
        if self.from_spawner {
            tag.insert(SPAWNER_KEY.into(), Tag::from(true));
        }
        if let Some(at) = self.origin {
            let list = at.iter().map(|&v| Tag::Double(v)).collect();
            tag.insert(ORIGIN_KEY.into(), Tag::List(list));
            if let Some(from) = self.origin_dim.filter(|&from| from != dim) {
                let key = magnetite_data::dims::key_of(from);
                tag.insert(ORIGIN_WORLD_KEY.into(), Tag::from(key));
            }
        }
    }

    /// Reads the saved fields.
    pub(crate) fn load(tag: &Compound) -> Self {
        let from_spawner = tag
            .get(SPAWNER_KEY)
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0);
        let reason = tag
            .get(REASON_KEY)
            .and_then(Tag::as_str)
            .and_then(SpawnReason::by_name);
        let origin = match tag.get(ORIGIN_KEY) {
            Some(Tag::List(l)) => match l.as_slice() {
                [Tag::Double(x), Tag::Double(y), Tag::Double(z)] => Some([*x, *y, *z]),
                _ => None,
            },
            _ => None,
        };
        Self {
            reason: reason.unwrap_or(if from_spawner {
                SpawnReason::Spawner
            } else {
                SpawnReason::Default
            }),
            told: None,
            asked: false,
            from_spawner,
            trial: match tag.get(TRIAL_KEY) {
                Some(Tag::IntArray(at)) => at.as_slice().try_into().ok(),
                _ => None,
            },
            origin,
            origin_dim: tag
                .get(ORIGIN_WORLD_KEY)
                .and_then(Tag::as_str)
                .and_then(magnetite_data::dims::id_of),
            lived: lived(tag),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_fields_come_back() {
        let birth = Birth {
            reason: SpawnReason::Breeding,
            from_spawner: true,
            origin: Some([1.5, 64.0, -3.5]),
            origin_dim: Some(magnetite_data::dims::NETHER),
            ..Birth::default()
        };
        let mut tag = Compound::new();
        birth.save(&mut tag, magnetite_data::dims::END);
        let back = Birth::load(&tag);
        assert_eq!(back.reason, SpawnReason::Breeding);
        assert!(back.from_spawner);
        assert_eq!(back.origin, birth.origin);
        assert_eq!(back.origin_dim, birth.origin_dim);
        assert!(!back.asked);
    }

    #[test]
    fn an_unknown_birth_saves_nothing() {
        let mut tag = Compound::new();
        Birth::default().save(&mut tag, 0);
        assert!(tag.is_empty());
        assert_eq!(Birth::load(&tag).reason, SpawnReason::Default);
    }
}
