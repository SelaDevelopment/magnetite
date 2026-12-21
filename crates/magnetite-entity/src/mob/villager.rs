// Villager professions and trade offers built from the vanilla trade data.

use super::trades::level_offers;
use crate::Gone;
use crate::entity::{Effect, Entity};
use crate::entity_events::{EffectCause, cause};
use crate::math::Rng;
use crate::potion::EffectSpec;
use magnetite_data::files::list;
use magnetite_data::registries::{VILLAGER_PROFESSION, VILLAGER_TYPE};
use magnetite_protocol::types::{MerchantOffer, MetaValue, VillagerData};

/// Ticks between two fadings of gossip.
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
    /// True once the offers were made.
    pub made: bool,
    /// What the villager heard about players.
    pub gossips: Gossips,
    /// Game time of the last chat with another villager.
    pub last_gossip: i64,
    /// Game time gossip last faded.
    pub last_decay: i64,
    /// Ticks until a wandering trader leaves.
    pub despawn_delay: i32,
    /// Block a wandering trader walks to.
    pub wander_target: Option<[i32; 3]>,
    /// Player with the trading screen open.
    pub trading_player: Option<i32>,
    /// Player of the last trade until the villager remembers it.
    pub last_traded: Option<i32>,
    /// Counts the offer changes a trading player is told about.
    pub changes: u32,
    /// Ticks left of the drink a wandering trader holds.
    pub using: i32,
    /// Set when a plugin keeps a trader from its potion and its milk.
    pub refuses: [bool; 2],
}

/// Kinds of gossip with weight and maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GossipType {
    /// Major negative.
    MajorNegative,
    /// Minor negative.
    MinorNegative,
    /// Minor positive.
    MinorPositive,
    /// Major positive.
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

/// Gossip values per player and type.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gossips {
    /// Target, type and value.
    pub entries: Vec<(uuid::Uuid, GossipType, i32)>,
}

impl Gossips {
    /// Adds gossip about a player.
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

    /// Gossip fades by a day of decay.
    pub fn decay(&mut self) {
        for e in &mut self.entries {
            e.2 -= e.1.decay_per_day();
        }
        self.entries.retain(|e| e.2 >= 2);
    }

    /// Picks up to a number of gossips from another villager.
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

    /// Weighted sum of all gossip about a player.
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

/// Offers for one player with reputation and hero discounts.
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
            let discount = f64::from(0.3f32 + 0.0625f32 * amp as f32);
            let amount = (discount * o.cost_a.count as f64).floor() as i32;
            o.special_price_diff -= amount.max(1);
        }
    }
    out
}

/// Synched villager data for a profession and level.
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

impl<P> Entity<P> {
    /// Sets up a new villager without a profession and its brain.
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

    /// Makes the offers of the current level when they are first needed.
    pub fn make_offers(&mut self) {
        let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) else {
            return;
        };
        if std::mem::replace(&mut t.made, true) {
            return;
        }
        let (prof, level) = (t.profession.clone(), t.level.max(1));
        let mut rng = Rng::new(self.rng.next_long() as u64);
        let merchant = (&self.loot_entity(), self.pos);
        let offers = level_offers(&prof, level, merchant, &mut rng);
        let offers = self.acquired(offers);
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) {
            t.offers.extend(offers);
        }
    }

    /// Replaces the offers. None makes new ones when they are next needed.
    pub fn set_offers(&mut self, offers: Option<Vec<MerchantOffer>>) {
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) {
            t.made = offers.is_some();
            t.offers = offers.unwrap_or_default();
        }
    }

    /// Offers, level and experience to show a player.
    pub fn trade_offers(&mut self) -> Option<(Vec<MerchantOffer>, i32, i32)> {
        self.make_offers();
        let t = self.mob()?.x.trading.as_ref()?;
        Some((t.offers.clone(), t.level, t.xp))
    }

    /// The drink, trade check and departure of a wandering trader.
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
                self.remove(Gone::Despawn, fx);
            }
        }
    }

    /// Ticks a wandering trader still stays. None for others.
    pub fn trader_stay(&self) -> Option<i32> {
        let m = self.mob().filter(|m| m.x.name == "wandering_trader")?;
        Some(m.x.trading.as_deref()?.despawn_delay)
    }

    // A trader llama leaves with its trader or after a while on its own.
    pub(super) fn tick_visit(
        &mut self,
        level: &impl crate::entity::Level,
        fx: &mut Vec<crate::entity::Effect>,
    ) {
        let trader = self.leash.map(|h| level.trader_stay(h));
        let players = self
            .passengers
            .iter()
            .filter(|&&p| level.player(p).is_some());
        let stays = self.horse_tamed()
            || trader == Some(None)
            || players.count() == 1
            || self.age_locked()
            || self.m().x.persistent;
        if stays {
            return;
        }
        let own = self.horse().stay.unwrap_or(super::mount::LLAMA_STAY);
        let left = trader.flatten().unwrap_or(own) - 1;
        self.horse().stay = Some(left);
        if left <= 0 {
            self.unleash(false, fx);
            self.remove(Gone::Despawn, fx);
        }
    }

    /// Sets how long a wandering trader stays and where it walks.
    pub fn set_trader_plan(&mut self, despawn_delay: i32, wander_target: Option<[i32; 3]>) {
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) {
            t.despawn_delay = despawn_delay;
            t.wander_target = wander_target;
        }
    }

    /// The player trading with this merchant.
    pub fn trading_player(&self) -> Option<i32> {
        self.mob()?.x.trading.as_deref()?.trading_player
    }

    /// The ambient sound of a merchant while it trades.
    pub(crate) fn trade_ambient(&self) -> Option<&'static str> {
        self.trading_player()?;
        Some(match self.mob()?.x.name {
            "wandering_trader" => "minecraft:entity.wandering_trader.trade",
            _ => "minecraft:entity.villager.trade",
        })
    }

    /// Starts or ends trading with a player.
    pub fn set_trading_player(&mut self, player: Option<i32>) {
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) {
            t.trading_player = player;
        }
    }

    // Forgets a player whose trading screen closed.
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

    /// Gossip fading once a day and the head shake counting down.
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

    // Offers the acquire trade event lets in.
    fn acquired(&mut self, offers: Vec<MerchantOffer>) -> Vec<MerchantOffer> {
        if offers.is_empty() || !crate::life_events::listening_trade() {
            return offers;
        }
        // Nobody is asked about a trader that is in no world.
        if crate::loan::is_apart(self.id) {
            return offers;
        }
        let me = crate::entity_events::Who::named(crate::projectile_hooks::Named::of(self));
        crate::lend(self, || {
            offers
                .iter()
                .filter_map(|o| crate::life_events::acquire_trade(me, o))
                .collect()
        })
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

    /// Tells the player at the trading screen about new offers or prices.
    pub fn offers_changed(&mut self) {
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_mut()) {
            t.changes = t.changes.wrapping_add(1);
        }
    }

    /// Offer changes so far.
    pub fn offer_changes(&self) -> u32 {
        let t = self.mob().and_then(|m| m.x.trading.as_ref());
        t.map_or(0, |t| t.changes)
    }

    /// Counts one use of an offer.
    pub fn use_offer(&mut self, offer: usize) {
        let quiet = -self.ambient_interval();
        if let Some(m) = self.mob_mut() {
            m.ambient_sound_time = quiet;
        }
        if let Some(o) = self
            .mob_mut()
            .and_then(|m| m.x.trading.as_mut())
            .and_then(|t| t.offers.get_mut(offer))
        {
            o.uses += 1;
            o.out_of_stock = o.uses >= o.max_uses;
        }
    }

    /// A merchant says yes or no to a new trade result.
    pub fn trade_nod(&mut self, valid: bool, fx: &mut Vec<Effect>) {
        let quiet = -self.ambient_interval();
        if self
            .mob()
            .is_none_or(|m| m.ambient_sound_time <= quiet + 20)
        {
            return;
        }
        self.m().ambient_sound_time = quiet;
        let who = match self.kind.name {
            "minecraft:wandering_trader" => "wandering_trader",
            _ => "villager",
        };
        let word = if valid { "yes" } else { "no" };
        self.speak(&format!("minecraft:entity.{who}.{word}"), fx);
    }

    /// Learns from a finished trade with a player and returns the experience the player gets.
    pub fn reward_trade(&mut self, xp: i32, player: i32) -> i32 {
        let orb = 3 + self.rng.next_int(4);
        let mut rng = Rng::new(self.rng.next_long() as u64);
        let (merchant, at) = (self.loot_entity(), self.pos);
        let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_mut()) else {
            return 0;
        };
        if t.profession == "wandering_trader" {
            return orb;
        }
        t.xp += xp;
        t.last_traded = Some(player);
        let mut level = t.level;
        let mut gained = Vec::new();
        if level < 5 && t.xp >= LEVEL_XP[level as usize] {
            level += 1;
            gained.extend(level_offers(
                &t.profession,
                level,
                (&merchant, at),
                &mut rng,
            ));
        }
        let changed = level != t.level;
        t.level = level;
        let prof = t.profession.clone();
        let gained = self.acquired(gained);
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_mut()) {
            t.offers.extend(gained);
        }
        if changed {
            if let Some(heal) = EffectSpec::named("regeneration", 0, 200) {
                self.add_mob_effect_by(heal, EffectCause::of(cause::VILLAGER_TRADE));
            }
            let index = magnetite_data::entity_data::villager::DATA_VILLAGER_DATA.index;
            // The villager keeps its type.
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
        // A new level is worth a little more.
        orb + if changed { 5 } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    #[test]
    fn gossip_spreads_weaker_and_fades() {
        let p = uuid::Uuid::from_u64_pair(7, 9);
        let mut a = Gossips::default();
        a.add(p, GossipType::MajorPositive, 20);
        a.add(p, GossipType::MinorPositive, 25);
        let mut b = Gossips::default();
        b.transfer_from(&a, &mut Rng::new(1), 10);
        // Major positive loses twenty when passed on.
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
        let offers = level_offers("farmer", 1, (&Default::default(), Vec3::ZERO), &mut rng);
        assert!(!offers.is_empty() && offers.len() <= 2, "{offers:?}");
        assert!(offers.iter().all(|o| o.max_uses > 0));
        assert!(professions().iter().any(|p| p == "farmer"));
    }
}
