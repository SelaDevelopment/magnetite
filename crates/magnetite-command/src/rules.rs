use magnetite_nbt::{Compound, Tag};

/// Kind and limits of a game rule value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// True or false.
    Bool,
    /// Whole number with limits.
    Int {
        /// Smallest value.
        min: i32,
        /// Largest value.
        max: i32,
    },
}

/// A game rule value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    /// Boolean rule.
    Bool(bool),
    /// Integer rule.
    Int(i32),
}

impl Value {
    /// Vanilla text form.
    pub fn text(self) -> String {
        match self {
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
        }
    }

    /// Value of the command result.
    pub fn result(self) -> i32 {
        match self {
            Value::Bool(b) => i32::from(b),
            Value::Int(i) => i,
        }
    }
}

/// Static description of one game rule.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    /// Short id without namespace.
    pub id: &'static str,
    /// Category key.
    pub category: &'static str,
    /// Kind of value.
    pub kind: Kind,
    /// Default value.
    pub default: Value,
}

const fn b(id: &'static str, category: &'static str, d: bool) -> Rule {
    Rule {
        id,
        category,
        kind: Kind::Bool,
        default: Value::Bool(d),
    }
}

const fn i(id: &'static str, category: &'static str, d: i32, min: i32, max: i32) -> Rule {
    Rule {
        id,
        category,
        kind: Kind::Int { min, max },
        default: Value::Int(d),
    }
}

const MAX: i32 = i32::MAX;

/// Every 26.3 game rule in registry order.
pub const RULES: &[Rule] = &[
    b("advance_time", "updates", true),
    b("advance_weather", "updates", true),
    b("allow_entering_nether_using_portals", "misc", true),
    b("block_drops", "drops", true),
    b("block_explosion_drop_decay", "drops", true),
    b("command_blocks_work", "misc", true),
    b("command_block_output", "chat", true),
    b("drowning_damage", "player", true),
    b("elytra_movement_check", "player", true),
    b("ender_pearls_vanish_on_death", "player", true),
    b("entity_drops", "drops", true),
    b("fall_damage", "player", true),
    b("fire_damage", "player", true),
    i("fire_spread_radius_around_player", "updates", 128, -1, MAX),
    b("forgive_dead_players", "mobs", true),
    b("freeze_damage", "player", true),
    b("global_sound_events", "misc", true),
    b("immediate_respawn", "player", false),
    b("keep_inventory", "player", false),
    b("lava_source_conversion", "updates", false),
    b("limited_crafting", "player", false),
    b("locator_bar", "player", true),
    b("log_admin_commands", "chat", true),
    i("max_block_modifications", "misc", 32768, 1, MAX),
    i("max_command_forks", "misc", 65536, 0, MAX),
    i("max_command_sequence_length", "misc", 65536, 0, MAX),
    i("max_entity_cramming", "mobs", 24, 0, MAX),
    i("max_minecart_speed", "misc", 8, 1, 1000),
    i("max_snow_accumulation_height", "updates", 1, 0, 8),
    b("mob_drops", "drops", true),
    b("mob_explosion_drop_decay", "drops", true),
    b("mob_griefing", "mobs", true),
    b("natural_health_regeneration", "player", true),
    b("player_movement_check", "player", true),
    i("players_nether_portal_creative_delay", "player", 0, 0, MAX),
    i("players_nether_portal_default_delay", "player", 80, 0, MAX),
    i("players_sleeping_percentage", "player", 100, 0, MAX),
    b("projectiles_can_break_blocks", "drops", true),
    b("pvp", "player", true),
    b("raids", "mobs", true),
    i("random_tick_speed", "updates", 3, 0, MAX),
    b("reduced_debug_info", "misc", false),
    i("respawn_radius", "player", 10, 0, MAX),
    b("send_command_feedback", "chat", true),
    b("show_advancement_messages", "chat", true),
    b("show_death_messages", "chat", true),
    b("spawner_blocks_work", "misc", true),
    b("spawn_mobs", "spawning", true),
    b("spawn_monsters", "spawning", true),
    b("spawn_patrols", "spawning", true),
    b("spawn_phantoms", "spawning", true),
    b("spawn_wandering_traders", "spawning", true),
    b("spawn_wardens", "spawning", true),
    b("spectators_generate_chunks", "player", true),
    b("spread_vines", "updates", true),
    b("tnt_explodes", "misc", true),
    b("tnt_explosion_drop_decay", "drops", false),
    b("universal_anger", "mobs", false),
    b("water_source_conversion", "updates", true),
];

/// Index of a rule by short id.
pub fn index_of(id: &str) -> Option<usize> {
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    RULES.iter().position(|r| r.id == id)
}

/// Rule ids for the typed accessors.
pub mod id {
    macro_rules! ids {
        ($($name:ident = $i:expr),* $(,)?) => { $(
            /// Index into the rule table.
            pub const $name: usize = $i;
        )* };
    }
    ids! {
        ADVANCE_TIME = 0, ADVANCE_WEATHER = 1, ALLOW_ENTERING_NETHER_USING_PORTALS = 2,
        BLOCK_DROPS = 3, BLOCK_EXPLOSION_DROP_DECAY = 4, COMMAND_BLOCKS_WORK = 5,
        COMMAND_BLOCK_OUTPUT = 6, DROWNING_DAMAGE = 7, ELYTRA_MOVEMENT_CHECK = 8,
        ENDER_PEARLS_VANISH_ON_DEATH = 9, ENTITY_DROPS = 10, FALL_DAMAGE = 11, FIRE_DAMAGE = 12,
        FIRE_SPREAD_RADIUS_AROUND_PLAYER = 13, FORGIVE_DEAD_PLAYERS = 14, FREEZE_DAMAGE = 15,
        GLOBAL_SOUND_EVENTS = 16, IMMEDIATE_RESPAWN = 17, KEEP_INVENTORY = 18,
        LAVA_SOURCE_CONVERSION = 19, LIMITED_CRAFTING = 20, LOCATOR_BAR = 21,
        LOG_ADMIN_COMMANDS = 22, MAX_BLOCK_MODIFICATIONS = 23, MAX_COMMAND_FORKS = 24,
        MAX_COMMAND_SEQUENCE_LENGTH = 25, MAX_ENTITY_CRAMMING = 26, MAX_MINECART_SPEED = 27,
        MAX_SNOW_ACCUMULATION_HEIGHT = 28, MOB_DROPS = 29, MOB_EXPLOSION_DROP_DECAY = 30,
        MOB_GRIEFING = 31, NATURAL_HEALTH_REGENERATION = 32, PLAYER_MOVEMENT_CHECK = 33,
        PLAYERS_NETHER_PORTAL_CREATIVE_DELAY = 34, PLAYERS_NETHER_PORTAL_DEFAULT_DELAY = 35,
        PLAYERS_SLEEPING_PERCENTAGE = 36, PROJECTILES_CAN_BREAK_BLOCKS = 37, PVP = 38,
        RAIDS = 39, RANDOM_TICK_SPEED = 40, REDUCED_DEBUG_INFO = 41, RESPAWN_RADIUS = 42,
        SEND_COMMAND_FEEDBACK = 43, SHOW_ADVANCEMENT_MESSAGES = 44, SHOW_DEATH_MESSAGES = 45,
        SPAWNER_BLOCKS_WORK = 46, SPAWN_MOBS = 47, SPAWN_MONSTERS = 48, SPAWN_PATROLS = 49,
        SPAWN_PHANTOMS = 50, SPAWN_WANDERING_TRADERS = 51, SPAWN_WARDENS = 52,
        SPECTATORS_GENERATE_CHUNKS = 53, SPREAD_VINES = 54, TNT_EXPLODES = 55,
        TNT_EXPLOSION_DROP_DECAY = 56, UNIVERSAL_ANGER = 57, WATER_SOURCE_CONVERSION = 58,
    }
}

/// The game rule values of a world.
#[derive(Debug, Clone, PartialEq)]
pub struct GameRules {
    values: Vec<Value>,
    /// Indexes of rules changed since the last take.
    pub changes: Vec<usize>,
}

impl Default for GameRules {
    fn default() -> Self {
        Self {
            values: RULES.iter().map(|r| r.default).collect(),
            changes: Vec::new(),
        }
    }
}

impl GameRules {
    /// Value of a rule by index.
    pub fn get(&self, rule: usize) -> Value {
        self.values[rule]
    }

    /// Boolean value of a rule, false for integer rules.
    pub fn bool(&self, rule: usize) -> bool {
        matches!(self.values[rule], Value::Bool(true))
    }

    /// Integer value of a rule, zero for boolean rules.
    pub fn int(&self, rule: usize) -> i32 {
        match self.values[rule] {
            Value::Int(v) => v,
            Value::Bool(_) => 0,
        }
    }

    /// Value by short or namespaced id.
    pub fn by_name(&self, name: &str) -> Option<Value> {
        index_of(name).map(|i| self.values[i])
    }

    /// Sets a value and records the change, false when the kind or range is wrong.
    pub fn set(&mut self, rule: usize, v: Value) -> bool {
        let ok = match (RULES[rule].kind, v) {
            (Kind::Bool, Value::Bool(_)) => true,
            (Kind::Int { min, max }, Value::Int(x)) => (min..=max).contains(&x),
            _ => false,
        };
        if ok && self.values[rule] != v {
            self.values[rule] = v;
            self.changes.push(rule);
        }
        ok
    }

    /// Parses a text value for a rule.
    pub fn parse(rule: usize, s: &str) -> Option<Value> {
        match RULES[rule].kind {
            Kind::Bool => match s {
                "true" => Some(Value::Bool(true)),
                "false" => Some(Value::Bool(false)),
                _ => None,
            },
            Kind::Int { min, max } => s
                .parse::<i32>()
                .ok()
                .filter(|v| (min..=max).contains(v))
                .map(Value::Int),
        }
    }

    /// Values as namespaced id and text, the form the client packet uses.
    pub fn all_text(&self) -> Vec<(String, String)> {
        RULES
            .iter()
            .zip(&self.values)
            .map(|(r, v)| (format!("minecraft:{}", r.id), v.text()))
            .collect()
    }

    /// Saved form with namespaced keys.
    pub fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        for (r, v) in RULES.iter().zip(&self.values) {
            c.insert(
                format!("minecraft:{}", r.id),
                match v {
                    Value::Bool(b) => Tag::Byte(i8::from(*b)),
                    Value::Int(i) => Tag::Int(*i),
                },
            );
        }
        c
    }

    /// Loads values from the saved form, ignoring unknown or invalid entries.
    pub fn load_nbt(&mut self, c: &Compound) {
        for (k, t) in c {
            let Some(i) = index_of(k) else {
                continue;
            };
            let v = match (RULES[i].kind, t) {
                (Kind::Bool, t) => t.as_i64().map(|v| Value::Bool(v != 0)),
                (Kind::Int { .. }, t) => t.as_i64().map(|v| Value::Int(v as i32)),
            };
            if let Some(v) = v {
                self.set(i, v);
            }
        }
        self.changes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_match_table() {
        assert_eq!(RULES[id::KEEP_INVENTORY].id, "keep_inventory");
        assert_eq!(RULES[id::RANDOM_TICK_SPEED].id, "random_tick_speed");
        assert_eq!(
            RULES[id::WATER_SOURCE_CONVERSION].id,
            "water_source_conversion"
        );
        assert_eq!(RULES[id::PVP].id, "pvp");
        assert_eq!(RULES[id::SEND_COMMAND_FEEDBACK].id, "send_command_feedback");
        assert_eq!(RULES.len(), id::WATER_SOURCE_CONVERSION + 1);
    }

    #[test]
    fn set_checks_range_and_roundtrips() {
        let mut g = GameRules::default();
        assert!(g.set(id::KEEP_INVENTORY, Value::Bool(true)));
        assert!(g.bool(id::KEEP_INVENTORY));
        assert!(!g.set(id::RANDOM_TICK_SPEED, Value::Int(-1)));
        assert!(!g.set(id::RANDOM_TICK_SPEED, Value::Bool(true)));
        let saved = g.to_nbt();
        let mut h = GameRules::default();
        h.load_nbt(&saved);
        assert!(h.bool(id::KEEP_INVENTORY));
        assert_eq!(h.int(id::RANDOM_TICK_SPEED), 3);
    }
}
