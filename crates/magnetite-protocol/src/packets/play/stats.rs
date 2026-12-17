// Statistics and game rules.

use super::rid;
use crate::samples::{Sample, add};
use crate::{Decode, DecodeResult, Encode, packet, read_len};
use magnetite_data::packets::play::{clientbound as cb, serverbound as sb};

/// One statistic value.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct StatEntry {
    /// Stat type registry id.
    #[mc(varint)]
    pub stat_type: i32,
    /// Id in the registry of that stat type.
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

/// Most game rules one packet changes.
const MAX_RULES: usize = 256;

/// One game rule a client changes.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RuleChange {
    /// Id in the game rule registry.
    #[mc(varint)]
    pub rule: i32,
    /// New value as text.
    #[mc(max = 64)]
    pub value: String,
}

/// Changes game rules from the client.
#[derive(Debug, Clone, PartialEq, Encode)]
pub struct SetGameRule {
    pub entries: Vec<RuleChange>,
}

impl Decode for SetGameRule {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let n = read_len(r, MAX_RULES)?;
        let entries = (0..n)
            .map(|_| RuleChange::decode(r))
            .collect::<Result<_, _>>()?;
        Ok(Self { entries })
    }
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
            entries: vec![RuleChange {
                rule: rid(&reg::GAME_RULE, "minecraft:pvp"),
                value: "false".into(),
            }],
        },
    );
}
