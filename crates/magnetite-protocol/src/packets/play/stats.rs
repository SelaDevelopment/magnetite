// Statistics and game rules.

use super::rid;
use crate::samples::{Sample, add};
use crate::{Decode, Encode, packet};
use magnetite_data::packets::play::{clientbound as cb, serverbound as sb};

/// One statistic value.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct StatEntry {
    /// Stat type registry id, such as custom or mined.
    #[mc(varint)]
    pub stat_type: i32,
    /// Id in the registry of that stat type, such as custom stat or block.
    #[mc(varint)]
    pub value: i32,
    #[mc(varint)]
    pub amount: i32,
}

/// Statistics of the player.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct AwardStats {
    pub stats: Vec<StatEntry>,
}
packet!(AwardStats, Play, Clientbound, cb::AWARD_STATS);

// Game rules

/// Game rule values as text.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct GameRuleValues {
    /// Rule id with value.
    pub values: Vec<(String, String)>,
}
packet!(GameRuleValues, Play, Clientbound, cb::GAME_RULE_VALUES);

/// Changes game rules from the client.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetGameRule {
    /// Rule id with new value.
    pub entries: Vec<(String, String)>,
}
packet!(SetGameRule, Play, Serverbound, sb::SET_GAME_RULE);

pub(crate) fn samples(out: &mut Vec<Sample>) {
    use magnetite_data::registries as reg;
    let _id = uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5");

    add(
        out,
        "play/award_stats",
        AwardStats {
            stats: vec![
                StatEntry {
                    stat_type: rid(&reg::STAT_TYPE, "minecraft:custom"),
                    value: rid(&reg::CUSTOM_STAT, "minecraft:jump"),
                    amount: 12,
                },
                StatEntry {
                    stat_type: rid(&reg::STAT_TYPE, "minecraft:mined"),
                    value: rid(&reg::BLOCK, "minecraft:stone"),
                    amount: 300,
                },
                StatEntry {
                    stat_type: rid(&reg::STAT_TYPE, "minecraft:killed"),
                    value: rid(&reg::ENTITY_TYPE, "minecraft:zombie"),
                    amount: 2,
                },
            ],
        },
    );
    add(
        out,
        "play/game_rule_values",
        GameRuleValues {
            values: vec![
                ("minecraft:keep_inventory".into(), "true".into()),
                ("minecraft:random_tick_speed".into(), "3".into()),
            ],
        },
    );
    add(
        out,
        "play/set_game_rule",
        SetGameRule {
            entries: vec![("minecraft:pvp".into(), "false".into())],
        },
    );
}
