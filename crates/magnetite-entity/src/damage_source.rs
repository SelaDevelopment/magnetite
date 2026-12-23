// More ways to build damage sources.

use crate::entity::DamageSource;
use crate::math::Vec3;

/// Facts about a hit that its type and its entities do not tell.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HitNote {
    /// Block that dealt the hit.
    pub block: Option<[i32; 3]>,
    /// State of that block when it is gone by now.
    pub gone: Option<u32>,
    /// Entity behind a hit whose source names none.
    pub entity: Option<i32>,
    /// Bukkit cause when the damage type alone does not tell it.
    pub cause: Option<&'static str>,
    /// Owner of the tame wolf that dealt the hit.
    pub tamer: Option<i32>,
    /// A shulker bullet dealt the hit.
    pub bullet: bool,
    /// Worn enchantments answer the hit.
    pub answered: bool,
    /// Seconds of fire that stay only when the hit lands.
    pub kindles: Option<f32>,
    /// A critical hit.
    pub crit: bool,
    /// The arrow or trident that hit was on fire.
    pub burning: bool,
    /// No raised item stops the hit.
    pub pierces: bool,
    /// The hit pushes players even without damage.
    pub pushes: bool,
    /// The part of the dragon that was hit.
    pub part: Option<u8>,
    /// Motion of the projectile that hit.
    pub flight: Option<[f64; 3]>,
    /// A large fireball that a player sent back.
    pub returned: bool,
    /// A thrown potion dealt the hit. True for clean water.
    pub potion: Option<bool>,
    /// The player behind the hit may not build.
    pub bound: bool,
}

/// Bukkit causes that a damage type alone does not tell.
pub mod hit_cause {
    pub const CONTACT: &str = "CONTACT";
    pub const DRYOUT: &str = "DRYOUT";
    pub const MELTING: &str = "MELTING";
    pub const POISON: &str = "POISON";
    pub const SWEEP: &str = "ENTITY_SWEEP_ATTACK";

    // Every cause a plugin can name.
    const ALL: &[&str] = &[
        "KILL",
        "WORLD_BORDER",
        "CONTACT",
        "ENTITY_ATTACK",
        "ENTITY_SWEEP_ATTACK",
        "PROJECTILE",
        "SUFFOCATION",
        "FALL",
        "FIRE",
        "FIRE_TICK",
        "MELTING",
        "LAVA",
        "DROWNING",
        "BLOCK_EXPLOSION",
        "ENTITY_EXPLOSION",
        "VOID",
        "LIGHTNING",
        "SUICIDE",
        "STARVATION",
        "POISON",
        "MAGIC",
        "WITHER",
        "FALLING_BLOCK",
        "THORNS",
        "DRAGON_BREATH",
        "FLY_INTO_WALL",
        "HOT_FLOOR",
        "CAMPFIRE",
        "CRAMMING",
        "DRYOUT",
        "FREEZE",
        "SONIC_BOOM",
        "CUSTOM",
    ];

    /// Finds a cause by its Bukkit name.
    pub fn named(name: &str) -> Option<&'static str> {
        ALL.iter().find(|c| **c == name).copied()
    }
}

fn kind_of(name: &str) -> i32 {
    let name = if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    magnetite_data::network::registry("minecraft:damage_type")
        .and_then(|r| r.id_of(&name))
        .map_or(0, |i| i as i32)
}

impl DamageSource {
    /// Damage type id with its namespace.
    pub fn type_name(&self) -> &'static str {
        magnetite_data::network::registry("minecraft:damage_type")
            .and_then(|r| r.entries.get(usize::try_from(self.kind).ok()?))
            .map_or("", |e| e.id.as_str())
    }

    /// A source of a damage type without an attacker.
    pub fn named(name: &str) -> Self {
        let mut s = Self {
            kind: kind_of(name),
            attacker: None,
            source_pos: None,
            by_player: false,
            bypasses_cooldown: false,
            creative: false,
            direct: None,
            note: Default::default(),
        };
        s.bypasses_cooldown = s.is("minecraft:bypasses_cooldown");
        s
    }

    /// The same source caused by an entity at a position.
    pub fn caused_by(mut self, attacker: i32, pos: Vec3, by_player: bool) -> Self {
        self.attacker = Some(attacker);
        self.source_pos = Some(pos);
        self.by_player = by_player;
        self
    }

    /// The same source pushing along the flight of a projectile.
    pub fn flying(mut self, motion: Vec3) -> Self {
        self.note.flight = Some(motion.to_array());
        self
    }

    /// Lets worn enchantments answer the hit.
    pub fn answered(mut self) -> Self {
        self.note.answered = true;
        self
    }

    /// Flat direction from a hurt entity back to where the hit came from.
    pub fn came_from(&self, hurt: Vec3) -> Option<(f64, f64)> {
        match self.note.flight {
            Some([x, _, z]) => Some((-x, -z)),
            None => self.source_pos.map(|p| (p.x - hurt.x, p.z - hurt.z)),
        }
    }

    /// The same source dealt by a block.
    pub fn by_block(mut self, pos: [i32; 3]) -> Self {
        self.note.block = Some(pos);
        self
    }

    /// The same source dealt by a block that is gone by now.
    pub fn by_gone_block(mut self, pos: [i32; 3], state: u32) -> Self {
        self.note.gone = Some(state);
        self.by_block(pos)
    }

    /// The same source with the entity plugin events name as the damager.
    pub fn shown_as(mut self, entity: i32) -> Self {
        self.note.entity = Some(entity);
        self
    }

    /// The same source with the cause plugin events report.
    pub fn with_cause(mut self, cause: &'static str) -> Self {
        self.note.cause = Some(cause);
        self
    }
}

#[cfg(test)]
#[path = "damage_source_tests.rs"]
mod tests;
