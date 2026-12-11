// Villager professions and trade offers built from the vanilla trade data.

use crate::entity::Entity;
use crate::math::Rng;
use magnetite_data::files::{data_json, list};
use magnetite_data::registries::{ITEM, VILLAGER_PROFESSION, VILLAGER_TYPE};
use magnetite_protocol::types::{ItemCost, ItemStack, MerchantOffer, MetaValue, VillagerData};
use serde_json::Value;

/// Ticks between two fadings of gossip, a day.
const GOSSIP_DECAY_TICKS: i64 = 24000;
/// Ticks before a villager chats again.
const GOSSIP_COOLDOWN: i64 = 1200;

/// Experience needed to reach each villager level.
const LEVEL_XP: [i32; 5] = [0, 10, 70, 150, 250];

/// Trading state of a villager or wandering trader.
#[derive(Debug, Clone, Default)]
pub struct Trading {
    /// Profession name without the namespace.
    pub profession: String,
    /// Level from one to five.
    pub level: i32,
    /// Experience from trades.
    pub xp: i32,
    /// Offers so far.
    pub offers: Vec<MerchantOffer>,
    /// What the villager heard about players.
    pub gossips: Gossips,
    /// Game time of the last chat with another villager.
    pub last_gossip: i64,
    /// Game time gossip last faded, zero before the first tick.
    pub last_decay: i64,
    /// Ticks until a wandering trader leaves, zero to stay.
    pub despawn_delay: i32,
    /// Block a wandering trader walks to.
    pub wander_target: Option<[i32; 3]>,
    /// Player with the trading screen open, like vanilla tradingPlayer.
    pub trading_player: Option<i32>,
    /// Block and radius a wandering trader stays near, like the mob home restriction.
    pub home: Option<([i32; 3], i32)>,
    /// Ticks left of the drink a wandering trader holds, zero when it drinks nothing.
    pub using: i32,
}

/// Kinds of gossip with weight and maximum, like vanilla GossipType.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GossipType {
    /// Major negative, from killing villagers.
    MajorNegative,
    /// Minor negative, from hurting villagers.
    MinorNegative,
    /// Minor positive, from curing.
    MinorPositive,
    /// Major positive, from curing.
    MajorPositive,
    Trading,
}

impl GossipType {
    const ALL: [GossipType; 5] = [
        GossipType::MajorNegative,
        GossipType::MinorNegative,
        GossipType::MinorPositive,
        GossipType::MajorPositive,
        GossipType::Trading,
    ];

    /// Saved name.
    pub fn id(self) -> &'static str {
        match self {
            GossipType::MajorNegative => "major_negative",
            GossipType::MinorNegative => "minor_negative",
            GossipType::MinorPositive => "minor_positive",
            GossipType::MajorPositive => "major_positive",
            GossipType::Trading => "trading",
        }
    }

    fn weight(self) -> i32 {
        match self {
            GossipType::MajorNegative => -5,
            GossipType::MinorNegative => -1,
            GossipType::MajorPositive => 5,
            GossipType::MinorPositive | GossipType::Trading => 1,
        }
    }

    fn decay_per_day(self) -> i32 {
        match self {
            GossipType::MajorNegative => 10,
            GossipType::MinorNegative => 20,
            GossipType::MinorPositive => 1,
            GossipType::MajorPositive => 0,
            GossipType::Trading => 2,
        }
    }

    fn decay_per_transfer(self) -> i32 {
        match self {
            GossipType::MajorNegative => 10,
            GossipType::MinorNegative => 20,
            GossipType::MinorPositive => 5,
            GossipType::MajorPositive | GossipType::Trading => 20,
        }
    }

    fn max(self) -> i32 {
        match self {
            GossipType::MajorNegative => 100,
            GossipType::MinorNegative => 200,
            GossipType::MajorPositive => 20,
            GossipType::MinorPositive | GossipType::Trading => 25,
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.id() == id)
    }
}

/// Gossip values per player and type, like vanilla GossipContainer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gossips {
    /// Target, type and value, values below two are dropped.
    pub entries: Vec<(uuid::Uuid, GossipType, i32)>,
}

impl Gossips {
    /// Adds gossip about a player, capped at the type maximum like vanilla add.
    pub fn add(&mut self, target: uuid::Uuid, kind: GossipType, amount: i32) {
        match self
            .entries
            .iter_mut()
            .find(|e| e.0 == target && e.1 == kind)
        {
            Some(e) => {
                let sum = e.2 + amount;
                e.2 = if sum > kind.max() {
                    kind.max().max(e.2)
                } else {
                    sum
                };
                e.2 = e.2.min(kind.max());
            }
            None => self.entries.push((target, kind, amount.min(kind.max()))),
        }
        self.entries.retain(|e| e.2 >= 2);
    }

    /// Gossip fades by a day of decay, like vanilla decay.
    pub fn decay(&mut self) {
        for e in &mut self.entries {
            e.2 -= e.1.decay_per_day();
        }
        self.entries.retain(|e| e.2 >= 2);
    }

    /// Picks up to a number of gossips from another villager, like vanilla transferFrom.
    pub fn transfer_from(&mut self, source: &Gossips, rng: &mut Rng, count: usize) {
        if source.entries.is_empty() {
            return;
        }
        let mut ends = Vec::with_capacity(source.entries.len());
        let mut total = 0;
        for e in &source.entries {
            total += (e.2 * e.1.weight()).abs();
            ends.push(total - 1);
        }
        if total <= 0 {
            return;
        }
        let mut picked: Vec<usize> = Vec::new();
        for _ in 0..count {
            let choice = rng.next_int(total);
            let i = ends.partition_point(|&end| end < choice);
            if !picked.contains(&i) {
                picked.push(i);
            }
        }
        for i in picked {
            let (target, kind, value) = source.entries[i];
            let decayed = value - kind.decay_per_transfer();
            if decayed < 2 {
                continue;
            }
            match self
                .entries
                .iter_mut()
                .find(|e| e.0 == target && e.1 == kind)
            {
                Some(e) => e.2 = e.2.max(decayed),
                None => self.entries.push((target, kind, decayed)),
            }
        }
    }

    /// Weighted sum of all gossip about a player, like vanilla getReputation.
    pub fn reputation(&self, target: uuid::Uuid) -> i32 {
        self.entries
            .iter()
            .filter(|e| e.0 == target)
            .map(|e| e.2 * e.1.weight())
            .sum()
    }

    /// Saved list in the vanilla format.
    pub fn to_nbt(&self) -> magnetite_nbt::Tag {
        use magnetite_nbt::{Compound, Tag};
        Tag::List(
            self.entries
                .iter()
                .map(|(t, k, v)| {
                    let mut c = Compound::new();
                    let (hi, lo) = t.as_u64_pair();
                    c.insert(
                        "Target".into(),
                        Tag::IntArray(vec![
                            (hi >> 32) as i32,
                            hi as i32,
                            (lo >> 32) as i32,
                            lo as i32,
                        ]),
                    );
                    c.insert("Type".into(), Tag::from(k.id()));
                    c.insert("Value".into(), Tag::Int(*v));
                    Tag::Compound(c)
                })
                .collect(),
        )
    }

    /// Reads the saved list.
    pub fn from_nbt(tag: &magnetite_nbt::Tag) -> Self {
        use magnetite_nbt::Tag;
        let mut out = Self::default();
        let Tag::List(list) = tag else {
            return out;
        };
        for c in list.iter().filter_map(Tag::as_compound) {
            let target = match c.get("Target") {
                Some(Tag::IntArray(a)) if a.len() == 4 => {
                    let hi = (a[0] as u32 as u64) << 32 | a[1] as u32 as u64;
                    let lo = (a[2] as u32 as u64) << 32 | a[3] as u32 as u64;
                    uuid::Uuid::from_u64_pair(hi, lo)
                }
                _ => continue,
            };
            let kind = c
                .get("Type")
                .and_then(Tag::as_str)
                .and_then(GossipType::from_id);
            let value = c.get("Value").and_then(Tag::as_i64).unwrap_or(0) as i32;
            if let Some(kind) = kind
                && value > 0
            {
                out.entries.push((target, kind, value));
            }
        }
        out
    }
}

/// Offers for one player with reputation and hero discounts, like vanilla updateSpecialPrices.
pub fn special_prices(
    offers: &[MerchantOffer],
    reputation: i32,
    hero: Option<i32>,
) -> Vec<MerchantOffer> {
    let mut out = offers.to_vec();
    for o in &mut out {
        if reputation != 0 {
            o.special_price_diff -= (reputation as f32 * o.price_multiplier).floor() as i32;
        }
        if let Some(amp) = hero {
            let discount = 0.3 + 0.0625 * amp as f64;
            let amount = (discount * o.cost_a.count as f64).floor() as i32;
            o.special_price_diff -= amount.max(1);
        }
    }
    out
}

/// Synched villager data for a profession and level, plains type like new villagers.
pub fn villager_meta(profession: &str, level: i32) -> MetaValue {
    MetaValue::VillagerData(VillagerData {
        kind: VILLAGER_TYPE.id("plains").unwrap_or(2) as i32,
        profession: VILLAGER_PROFESSION.id(profession).unwrap_or(0) as i32,
        level,
    })
}

/// Professions that have trade data.
pub fn professions() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in list("trade_set/") {
        let name = p["trade_set/".len()..].split('/').next().unwrap_or("");
        if name != "wandering_trader" && !out.iter().any(|o| o == name) {
            out.push(name.to_owned());
        }
    }
    out
}

fn strip(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn stack_of(v: &Value) -> Option<(i32, i32)> {
    let item = ITEM.id(v["id"].as_str()?)? as i32;
    Some((item, v["count"].as_i64().unwrap_or(1) as i32))
}

fn cost(v: &Value) -> Option<ItemCost> {
    if v.get("components").is_some() {
        return None;
    }
    let (item, count) = stack_of(v)?;
    Some(ItemCost {
        item,
        count,
        components: Vec::new(),
    })
}

// Trade ids named by a trade set, resolving the tag form.
fn trade_ids(set: &Value) -> Vec<String> {
    match &set["trades"] {
        Value::String(s) => match s.strip_prefix('#') {
            Some(tag) => data_json(&format!("tags/villager_trade/{}.json", strip(tag)))
                .and_then(|j| j["values"].as_array().cloned())
                .unwrap_or_default()
                .iter()
                .filter_map(|v| v.as_str().map(|s| strip(s).to_owned()))
                .collect(),
            None => vec![strip(s).to_owned()],
        },
        Value::Array(a) => a
            .iter()
            .filter_map(|v| v.as_str().map(|s| strip(s).to_owned()))
            .collect(),
        _ => Vec::new(),
    }
}

fn offer_of(id: &str) -> Option<MerchantOffer> {
    let t = data_json(&format!("villager_trade/{id}.json"))?;
    if t.get("given_item_modifiers").is_some() || t["gives"].get("components").is_some() {
        return None;
    }
    let cost_a = cost(&t["wants"])?;
    let (item, count) = stack_of(&t["gives"])?;
    let mut result = ItemStack::new(item, count);
    // Exploration maps are found when a player takes the result.
    let mods = t
        .get("given_item_modifier")
        .or(t.get("given_item_modifiers"));
    let list: Vec<&Value> = match mods {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v) => vec![v],
        None => Vec::new(),
    };
    for m in list {
        if m["type"].as_str() == Some("minecraft:exploration_map") {
            crate::explore::mark(&mut result, m);
        }
    }
    Some(MerchantOffer {
        cost_a,
        result,
        cost_b: t.get("additional_wants").and_then(cost),
        out_of_stock: false,
        uses: 0,
        max_uses: t["max_uses"].as_i64().unwrap_or(12) as i32,
        xp: t["xp"].as_i64().unwrap_or(1) as i32,
        special_price_diff: 0,
        price_multiplier: t["reputation_discount"].as_f64().unwrap_or(0.05) as f32,
        demand: 0,
    })
}

/// Offers a profession adds at a level, picked like vanilla trade sets.
pub fn level_offers(profession: &str, level: i32, rng: &mut Rng) -> Vec<MerchantOffer> {
    let Some(set) = data_json(&format!("trade_set/{profession}/level_{level}.json")) else {
        return Vec::new();
    };
    let mut ids = trade_ids(&set);
    let amount = set["amount"].as_i64().unwrap_or(2).max(1) as usize;
    // Shuffle then take the first offers that parse.
    for i in (1..ids.len()).rev() {
        let j = rng.next_int(i as i32 + 1) as usize;
        ids.swap(i, j);
    }
    ids.iter()
        .filter_map(|id| offer_of(id))
        .take(amount)
        .collect()
}

impl<P> Entity<P> {
    /// Sets up a new villager without a profession and its brain, or a wandering trader.
    pub(crate) fn init_villager(&mut self, trader: bool) {
        let prof = if trader { "wandering_trader" } else { "none" };
        let level = 1;
        if !trader {
            self.meta.init(
                magnetite_data::entity_data::villager::DATA_VILLAGER_DATA.index,
                MetaValue::VillagerData(VillagerData {
                    kind: VILLAGER_TYPE.id("plains").unwrap_or(2) as i32,
                    profession: VILLAGER_PROFESSION.id(prof).unwrap_or(0) as i32,
                    level,
                }),
            );
            let brain = super::brain::VillagerBrain::new(&mut self.rng);
            self.m().x.villager = Some(Box::new(brain));
        }
        self.m().x.trading = Some(Box::new(Trading {
            profession: prof.to_owned(),
            level,
            ..Default::default()
        }));
    }

    /// Offers, level and experience to show a player, built on first use.
    pub fn trade_offers(&mut self) -> Option<(Vec<MerchantOffer>, i32, i32)> {
        let (prof, empty, level) = {
            let t = self.mob()?.x.trading.as_ref()?;
            (t.profession.clone(), t.offers.is_empty(), t.level)
        };
        if empty {
            // Missing offers come from the current level, like vanilla updateTrades.
            let mut rng = Rng::new(self.rng.next_long() as u64);
            let offers = self.acquired(level_offers(&prof, level.max(1), &mut rng));
            self.m().x.trading.as_mut()?.offers = offers;
        }
        let t = self.mob()?.x.trading.as_ref()?;
        Some((t.offers.clone(), t.level, t.xp))
    }

    /// The drink, trade check and departure of a wandering trader, like vanilla maybeDespawn.
    pub(crate) fn tick_trader(
        &mut self,
        level: &impl crate::entity::Level,
        fx: &mut Vec<crate::entity::Effect>,
    ) {
        self.check_trading_player(level);
        self.tick_drink(fx);
        let trading = self.trading_player().is_some();
        let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) else {
            return;
        };
        // A trader stays while a player trades with it.
        if t.despawn_delay > 0 && !trading {
            t.despawn_delay -= 1;
            if t.despawn_delay == 0 {
                self.remove(fx);
            }
        }
    }

    /// Sets how long a wandering trader stays and where it walks.
    pub fn set_trader_plan(&mut self, despawn_delay: i32, wander_target: Option<[i32; 3]>) {
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) {
            t.despawn_delay = despawn_delay;
            t.wander_target = wander_target;
        }
    }

    /// Keeps a wandering trader near a block, like vanilla setHomeTo.
    pub fn set_trader_home(&mut self, home: Option<([i32; 3], i32)>) {
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) {
            t.home = home;
        }
    }

    /// The player trading with this merchant.
    pub fn trading_player(&self) -> Option<i32> {
        self.mob()?.x.trading.as_deref()?.trading_player
    }

    /// The ambient sound of a merchant while it trades, like the isTrading getAmbientSound.
    pub(crate) fn trade_ambient(&self) -> Option<&'static str> {
        self.trading_player()?;
        Some(match self.mob()?.x.name {
            "wandering_trader" => "minecraft:entity.wandering_trader.trade",
            _ => "minecraft:entity.villager.trade",
        })
    }

    /// Starts or ends trading with a player, like vanilla setTradingPlayer.
    pub fn set_trading_player(&mut self, player: Option<i32>) {
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) {
            t.trading_player = player;
        }
    }

    // Forgets a player whose trading screen closed, and a villager without offers stops trading.
    pub(crate) fn check_trading_player(&mut self, level: &impl crate::entity::Level) {
        let id = self.id;
        let villager = self.villager_brain().is_some();
        let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) else {
            return;
        };
        if let Some(p) = t.trading_player
            && (level.merchant_of(p) != Some(id) || villager && t.offers.is_empty())
        {
            t.trading_player = None;
        }
    }

    /// Gossip fading once a day and the head shake counting down, like vanilla Villager tick.
    pub(crate) fn tick_villager(&mut self, level: &impl crate::entity::Level) {
        self.check_trading_player(level);
        let now = level.game_time();
        let unhappy = magnetite_data::entity_data::abstract_villager::DATA_UNHAPPY_COUNTER.index;
        if let Some(MetaValue::Int(n)) = self.meta.get(unhappy).cloned()
            && n > 0
        {
            self.meta.set(unhappy, MetaValue::Int(n - 1));
        }
        let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) else {
            return;
        };
        if t.profession == "wandering_trader" {
            return;
        }
        if t.last_decay == 0 {
            t.last_decay = now;
        } else if now >= t.last_decay + GOSSIP_DECAY_TICKS {
            t.gossips.decay();
            t.last_decay = now;
        }
    }

    /// Two villagers chat and the first learns gossip. True when they chatted.
    pub fn gossip_with(&mut self, other: &mut Self, now: i64) -> bool {
        let fresh = |t: &Trading| now < t.last_gossip || now >= t.last_gossip + GOSSIP_COOLDOWN;
        let mut rng = Rng::new(self.rng.next_long() as u64);
        let (Some(a), Some(b)) = (
            self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()),
            other.mob_mut().and_then(|m| m.x.trading.as_deref_mut()),
        ) else {
            return false;
        };
        if !fresh(a) || !fresh(b) {
            return false;
        }
        a.gossips.transfer_from(&b.gossips, &mut rng, 10);
        a.last_gossip = now;
        b.last_gossip = now;
        true
    }

    // Offers the acquire trade event lets in, like Paper addOffersFromItemListings.
    fn acquired(&self, offers: Vec<MerchantOffer>) -> Vec<MerchantOffer> {
        if offers.is_empty() || !crate::life_events::listening_trade() {
            return offers;
        }
        let me = crate::entity_events::Who::of(self);
        offers
            .iter()
            .filter_map(|o| crate::life_events::acquire_trade(me, o))
            .collect()
    }

    /// Offers for one player with the discounts from gossip and hero of the village.
    pub fn trade_offers_for(
        &mut self,
        player: uuid::Uuid,
        hero: Option<i32>,
    ) -> Option<(Vec<MerchantOffer>, i32, i32)> {
        let (offers, level, xp) = self.trade_offers()?;
        let rep = self.mob()?.x.trading.as_ref()?.gossips.reputation(player);
        Some((special_prices(&offers, rep, hero), level, xp))
    }

    /// Records a finished trade, levels the villager up and adds offers.
    pub fn apply_trade(&mut self, offer: usize, xp: i32) {
        let mut rng = Rng::new(self.rng.next_long() as u64);
        let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_mut()) else {
            return;
        };
        if let Some(o) = t.offers.get_mut(offer) {
            o.uses += 1;
            o.out_of_stock = o.uses >= o.max_uses;
        }
        t.xp += xp;
        let mut level = t.level;
        let mut gained = Vec::new();
        while level < 5 && t.xp >= LEVEL_XP[level as usize] {
            level += 1;
            gained.extend(level_offers(&t.profession, level, &mut rng));
        }
        let changed = level != t.level;
        t.level = level;
        let prof = t.profession.clone();
        let gained = self.acquired(gained);
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_mut()) {
            t.offers.extend(gained);
        }
        if changed && prof != "wandering_trader" {
            let index = magnetite_data::entity_data::villager::DATA_VILLAGER_DATA.index;
            // The villager keeps its type, a loaded desert villager stays one.
            let kind = match self.meta.get(index) {
                Some(MetaValue::VillagerData(d)) => d.kind,
                _ => VILLAGER_TYPE.id("plains").unwrap_or(2) as i32,
            };
            self.meta.set(
                index,
                MetaValue::VillagerData(VillagerData {
                    kind,
                    profession: VILLAGER_PROFESSION.id(&prof).unwrap_or(0) as i32,
                    level,
                }),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gossip_spreads_weaker_and_fades() {
        let p = uuid::Uuid::from_u64_pair(7, 9);
        let mut a = Gossips::default();
        a.add(p, GossipType::MajorPositive, 20);
        a.add(p, GossipType::MinorPositive, 25);
        let mut b = Gossips::default();
        b.transfer_from(&a, &mut Rng::new(1), 10);
        // Major positive loses twenty when passed on, so only the minor kind arrives.
        assert_eq!(b.entries, vec![(p, GossipType::MinorPositive, 20)]);
        a.decay();
        assert_eq!(a.reputation(p), 20 * 5 + 24);
        for _ in 0..30 {
            b.decay();
        }
        assert!(b.entries.is_empty());
    }

    #[test]
    fn farmers_offer_emerald_trades() {
        let mut rng = Rng::new(3);
        let offers = level_offers("farmer", 1, &mut rng);
        assert!(!offers.is_empty() && offers.len() <= 2, "{offers:?}");
        assert!(offers.iter().all(|o| o.max_uses > 0));
        assert!(professions().iter().any(|p| p == "farmer"));
    }
}
