// Loot containers that fill again after a while.

use crate::item_nbt::uuid_tag;
use crate::loot::KillerGear;
use crate::loot_fill::Holder;
use crate::plugin_hooks::{self as hooks, ids};
use magnetite_nbt::{Compound, Tag};
use std::cell::Cell;
use std::sync::OnceLock;
use uuid::Uuid;

const TABLE: &str = "LootTable";
const SEED: &str = "LootTableSeed";
const RECORD: &str = "Paper.LootableData";
const LAST_FILL: &str = "lastFill";
const NEXT_REFILL: &str = "nextRefill";
const REFILLS: &str = "numRefills";
const LOOTED: &str = "lootedPlayers";

/// How loot containers fill again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    /// Containers fill again after a while.
    pub refill: bool,
    /// Shortest wait in seconds.
    pub shortest: i64,
    /// Longest wait in seconds.
    pub longest: i64,
    /// Most fills of one container. None has no limit.
    pub most: Option<i64>,
    /// Every fill rolls new loot.
    pub new_seed: bool,
    /// A player loots a container only once.
    pub once: bool,
    /// Milliseconds until a player may loot again.
    pub again_after: Option<i64>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            refill: false,
            shortest: 12 * 60 * 60,
            longest: 48 * 60 * 60,
            most: None,
            new_seed: true,
            once: true,
            again_after: None,
        }
    }
}

static RULES: OnceLock<Rules> = OnceLock::new();

thread_local! {
    static TRIED: Cell<Option<Rules>> = const { Cell::new(None) };
}

/// Sets the rules of the server.
pub fn set_rules(rules: Rules) {
    let _ = RULES.set(rules);
}

/// Uses other rules on this thread until it gets None.
pub fn try_rules(rules: Option<Rules>) {
    TRIED.set(rules);
}

/// The rules in use.
pub fn rules() -> Rules {
    TRIED
        .get()
        .or_else(|| RULES.get().copied())
        .unwrap_or_default()
}

/// What opening a container does to its loot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// Nothing rolls.
    Nothing,
    /// The table rolls for the first time.
    First,
    /// The container fills again unless plugins refuse.
    Again {
        /// The player may not loot it yet.
        refused: bool,
    },
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn number(record: Option<&Compound>, key: &str) -> Option<i64> {
    record?.get(key)?.as_i64().filter(|v| *v != -1)
}

fn is_of(entry: &Tag, player: Uuid) -> bool {
    let id = entry.as_compound().and_then(|c| c.get("UUID"));
    id == Some(&uuid_tag(&player))
}

fn may_loot(record: Option<&Compound>, player: Uuid, rules: &Rules, now: i64) -> bool {
    let Some(Tag::List(looted)) = record.and_then(|r| r.get(LOOTED)) else {
        return true;
    };
    let Some(entry) = looted.iter().find(|e| is_of(e, player)) else {
        return true;
    };
    let at = entry.as_compound().and_then(|c| c.get("Time")?.as_i64());
    !rules.once
        || rules
            .again_after
            .is_some_and(|wait| at.unwrap_or(0) + wait < now)
}

/// Tells what opening a container with this saved data does.
pub fn due(data: &Compound, player: Option<Uuid>) -> Due {
    if data.get(TABLE).and_then(Tag::as_str).is_none() {
        return Due::Nothing;
    }
    let rules = rules();
    let record = data.get(RECORD).and_then(Tag::as_compound);
    if !rules.refill || number(record, LAST_FILL).is_none() {
        return Due::First;
    }
    let (Some(player), Some(next)) = (player, number(record, NEXT_REFILL)) else {
        return Due::Nothing;
    };
    let now = now();
    let fills = number(record, REFILLS).unwrap_or(0);
    if next > now || rules.most.is_some_and(|most| fills >= most) {
        return Due::Nothing;
    }
    Due::Again {
        refused: !may_loot(record, player, &rules, now),
    }
}

/// True while nobody rolled the loot table of this saved data.
pub fn sealed(data: &Compound) -> bool {
    due(data, None) == Due::First
}

/// True when plugins let a container fill again.
pub fn allowed(who: &KillerGear, holder: Holder<'_>, at: [f64; 3], refused: bool) -> bool {
    let answer = hooks::fire(ids::LOOT_REPLENISH, |w| {
        w.int(who.entity.id);
        match holder {
            Holder::Block(pos) => w.int(0).pos(pos),
            Holder::Entity(id, kind) => w.int(1).entity(id, kind, at),
        };
        w.int(i32::from(refused));
    });
    answer.map_or(!refused, |a| !a.cancelled())
}

/// Takes the loot table and its seed for a fill and notes the fill.
pub fn take_table(data: &mut Compound, player: Option<Uuid>) -> Option<(String, i64)> {
    let table = data.get(TABLE).and_then(Tag::as_str)?.to_owned();
    let seed = data.get(SEED).and_then(Tag::as_i64).unwrap_or(0);
    let rules = rules();
    let now = now();
    let mut record = match data.shift_remove(RECORD) {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    };
    record.insert(LAST_FILL.into(), Tag::Long(now));
    let seed = if rules.refill {
        let spread = (rules.longest - rules.shortest).max(0) + 1;
        let wait = rules.shortest + crate::entity_rng().next_long().rem_euclid(spread);
        record.insert(NEXT_REFILL.into(), Tag::Long(now + wait * 1000));
        let fills = number(Some(&record), REFILLS).unwrap_or(0) + 1;
        record.insert(REFILLS.into(), Tag::Int(fills as i32));
        if let Some(player) = player {
            note_player(&mut record, player, now);
        }
        if rules.new_seed {
            data.shift_remove(SEED);
            0
        } else {
            seed
        }
    } else {
        forget_table(data);
        seed
    };
    data.insert(RECORD.into(), Tag::Compound(record));
    Some((table, seed))
}

fn note_player(record: &mut Compound, player: Uuid, now: i64) {
    let mut looted = match record.shift_remove(LOOTED) {
        Some(Tag::List(l)) => l,
        _ => Vec::new(),
    };
    looted.retain(|e| !is_of(e, player));
    let mut entry = Compound::new();
    entry.insert("UUID".into(), uuid_tag(&player));
    entry.insert("Time".into(), Tag::Long(now));
    looted.push(Tag::Compound(entry));
    record.insert(LOOTED.into(), Tag::List(looted));
}

/// Drops the loot table of a container.
pub fn forget_table(data: &mut Compound) {
    data.shift_remove(TABLE);
    data.shift_remove(SEED);
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEVE: Uuid = Uuid::from_u128(7);
    const ALEX: Uuid = Uuid::from_u128(8);

    fn chest() -> Compound {
        let mut data = Compound::new();
        data.insert(TABLE.into(), Tag::from("a:b"));
        data.insert(SEED.into(), Tag::Long(5));
        data
    }

    fn filled(data: &Compound) -> Option<&Compound> {
        data.get(RECORD).and_then(Tag::as_compound)
    }

    #[test]
    fn loot_rolls_once_by_default() {
        let mut data = chest();
        assert!(sealed(&data));
        assert_eq!(take_table(&mut data, Some(STEVE)), Some(("a:b".into(), 5)));
        assert_eq!(due(&data, Some(STEVE)), Due::Nothing);
        assert!(number(filled(&data), LAST_FILL).is_some());
        assert!(number(filled(&data), NEXT_REFILL).is_none());
        // A table set later rolls as well.
        data.insert(TABLE.into(), Tag::from("a:c"));
        assert!(sealed(&data));
    }

    #[test]
    fn containers_fill_again_for_players() {
        let mut rules = Rules {
            refill: true,
            shortest: -5,
            longest: -5,
            ..Rules::default()
        };
        try_rules(Some(rules));
        let mut data = chest();
        assert_eq!(due(&data, None), Due::First);
        take_table(&mut data, Some(STEVE));
        assert!(!sealed(&data));
        assert_eq!(due(&data, None), Due::Nothing, "hoppers wait for a player");
        assert_eq!(due(&data, Some(ALEX)), Due::Again { refused: false });
        assert_eq!(due(&data, Some(STEVE)), Due::Again { refused: true });
        assert_eq!(take_table(&mut data, Some(ALEX)), Some(("a:b".into(), 0)));
        assert_eq!(number(filled(&data), REFILLS), Some(2));
        rules.again_after = Some(-1000);
        try_rules(Some(rules));
        assert_eq!(due(&data, Some(STEVE)), Due::Again { refused: false });
        rules.most = Some(2);
        try_rules(Some(rules));
        assert_eq!(due(&data, Some(STEVE)), Due::Nothing);
        rules.most = None;
        rules.shortest = 60;
        rules.longest = 90;
        try_rules(Some(rules));
        take_table(&mut data, None);
        assert_eq!(due(&data, Some(STEVE)), Due::Nothing, "the wait isn't over");
        try_rules(None);
    }

    #[test]
    fn plugins_decide_about_a_refill() {
        let who = KillerGear::unknown(4);
        let ask = |refused| allowed(&who, Holder::Block([1, 2, 3]), [0.0; 3], refused);
        assert!(ask(false));
        assert!(!ask(true));
        hooks::fake::listen();
        hooks::fake::answer(ids::LOOT_REPLENISH, vec![0]);
        assert!(ask(true));
        hooks::fake::answer(ids::LOOT_REPLENISH, vec![hooks::CANCELLED]);
        assert!(!ask(false));
        assert_eq!(hooks::fake::fired().len(), 2);
        hooks::fake::clear_answers();
    }
}
