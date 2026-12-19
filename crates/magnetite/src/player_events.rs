// Fires the player action events of ids 37 and 65 to 99 into the Java bridge.

use crate::game::{Game, GameEntity};
use crate::plugin_events::{fire, item, listening, menu_code, own_items, parse_item};
use magnetite_entity::Vec3;
use magnetite_inventory::Menu;
use magnetite_jvm::events as ev;
use magnetite_jvm::wire::WireWriter;
use magnetite_protocol::packets::play::SetEntityMotion;
use magnetite_protocol::types::{ItemStack, LpVec3};
use magnetite_text::Component;

/// How much farther than its reach a client may click an entity.
const LENIENCY: f64 = 3.0;

/// Kicks a player for a packet that breaks the rules.
pub(crate) fn kick_for(p: &crate::game::GameEntity, reason: Component, cause: &str) {
    if let Some(s) = p.player() {
        crate::logins::kick(p.id, &s.link, reason, cause);
    }
}

/// Kicks a player for something its client would never do.
pub(crate) fn kick_illegal(p: &crate::game::GameEntity, reason: &str) {
    kick_for(p, Component::text(reason), "ILLEGAL_ACTION");
}

/// Kicks a player whose move or vehicle move has no real numbers.
pub(crate) fn kick_invalid(p: &crate::game::GameEntity, what: &str, cause: &str) {
    let key = format!("multiplayer.disconnect.{what}");
    kick_for(p, Component::translate(key, vec![]), cause);
}

/// True when a player reaches an entity it clicked. A click on itself kicks it.
pub(crate) fn may_click(
    shared: &crate::game::Shared<'_>,
    p: &crate::game::GameEntity,
    target: i32,
) -> bool {
    if target == p.id {
        if !crate::survival::is_spectator(p) {
            let reason = Component::text("Cannot interact with self!");
            kick_for(p, reason, "SELF_INTERACTION");
        }
        return false;
    }
    let reach = crate::combat::click_reach(p).1 + LENIENCY;
    let eye = p.pos + Vec3::new(0.0, p.eye_height(), 0.0);
    let body = || shared.entities.published(target).map(|s| s.read().bbox());
    shared
        .dragons
        .part(target)
        .or_else(body)
        .is_none_or(|b| b.distance_sqr(eye) < reach * reach)
}

/// A player used an entity with a hand at a hit position. True when cancelled.
pub(crate) fn interact_entity(id: i32, target: i32, hand: u8, at: [f64; 3]) -> bool {
    fire(ev::INTERACT_ENTITY, |w| {
        w.int(id).int(target).int(i32::from(hand));
        for c in at {
            w.double(c);
        }
    })
    .is_some_and(|v| v.cancelled())
}

/// A player clicked an entity only its client has. Attacks have no hit position.
pub(crate) fn use_unknown(id: i32, target: i32, hand: u8, at: Option<[f64; 3]>) {
    fire(ev::USE_UNKNOWN_ENTITY, |w| {
        w.int(id).int(target).int(i32::from(hand));
        w.int(i32::from(at.is_some()));
        for c in at.unwrap_or_default() {
            w.double(c);
        }
    });
}

/// Ticks a client has to say that it shows its world.
pub(crate) const LOADING_TICKS: u8 = 60;

/// The client shows its world.
pub(crate) fn client_loaded(e: &mut crate::game::GameEntity, timeout: bool) {
    let id = e.id;
    if let Some(p) = e.player_mut()
        && p.loading > 0
    {
        p.loading = 0;
        fire(ev::CLIENT_LOADED, |w| {
            w.int(id).int(i32::from(timeout));
        });
    }
}

/// Whether the player is dead or asleep and does nothing.
pub(crate) fn still(e: &crate::game::GameEntity) -> bool {
    !e.is_alive() || e.player().is_some_and(|p| p.survival.sleeping.is_some())
}

/// Whether the player is alive and the client shows its world.
pub(crate) fn ready(e: &crate::game::GameEntity) -> bool {
    e.is_alive() && e.player().is_some_and(|p| p.loading == 0)
}

/// Counts the wait for a client down by one tick.
pub(crate) fn loading_tick(e: &mut crate::game::GameEntity) {
    match e.player_mut() {
        Some(p) if p.loading > 1 => p.loading -= 1,
        Some(p) if p.loading == 1 => client_loaded(e, true),
        _ => {}
    }
}

/// A player about to swap an item with an armor stand slot. True when cancelled.
pub(crate) fn armor_stand(
    id: i32,
    stand: i32,
    held: &ItemStack,
    worn: &ItemStack,
    slot: usize,
    hand: u8,
) -> bool {
    fire(ev::ARMOR_STAND_MANIPULATE, |w| {
        w.int(id).int(stand);
        item(w, held);
        item(w, worn);
        w.int(slot as i32).int(i32::from(hand));
    })
    .is_some_and(|v| v.cancelled())
}

/// Experience an orb is about to give a player. Returns the amount to give.
pub(crate) fn exp_change(id: i32, orb: i32, amount: i32) -> i32 {
    fire(ev::EXP_CHANGE, |w| {
        w.int(id).int(orb).int(amount);
    })
    .and_then(|v| v.reader().int())
    .unwrap_or(amount)
}

/// The level of a player changed since the last tick.
pub(crate) fn level_change(id: i32, old: i32, new: i32) {
    fire(ev::LEVEL_CHANGE, |w| {
        w.int(id).int(old).int(new);
    });
}

/// A player about to pick up an experience orb with its value. True when cancelled.
pub(crate) fn pickup_exp(id: i32, orb: i32, at: [f64; 3], value: i32) -> bool {
    fire(ev::PICKUP_EXP, |w| {
        w.int(id).int(orb);
        for c in at {
            w.double(c);
        }
        w.int(value);
    })
    .is_some_and(|v| v.cancelled())
}

/// Reason of an orb pickup cooldown.
pub(crate) const COOLDOWN_ORB: i32 = 0;

/// The orb pickup cooldown about to be set. Returns the cooldown to use.
pub(crate) fn exp_cooldown(id: i32, cooldown: i32, reason: i32) -> i32 {
    fire(ev::EXP_COOLDOWN, |w| {
        w.int(id).int(cooldown).int(reason);
    })
    .and_then(|v| v.reader().int())
    .unwrap_or(cooldown)
}

/// A player about to start or stop flying. True when cancelled.
pub(crate) fn toggle_flight(id: i32, flying: bool) -> bool {
    fire(ev::TOGGLE_FLIGHT, |w| {
        w.int(id).int(i32::from(flying));
    })
    .is_some_and(|v| v.cancelled())
}

/// A player about to start or stop gliding. True when cancelled.
pub(crate) fn glide_change(id: i32, on: bool) -> bool {
    pose_event(id, 0, i32::from(on))
}

/// A player about to start or stop swimming. True when cancelled.
pub(crate) fn swim_change(id: i32, on: bool) -> bool {
    pose_event(id, 1, i32::from(on))
}

/// A player takes another pose.
pub(crate) fn pose_change(id: i32, pose: i32) {
    pose_event(id, 2, pose);
}

fn pose_event(id: i32, what: i32, value: i32) -> bool {
    fire(ev::POSE, |w| {
        w.int(id).int(what).int(value);
    })
    .is_some_and(|v| v.cancelled())
}

/// A player about to swing the main or the off hand arm. True when cancelled.
pub(crate) fn animation(id: i32, off_hand: bool) -> bool {
    fire(ev::ANIMATION, |w| {
        w.int(id).int(i32::from(off_hand));
    })
    .is_some_and(|v| v.cancelled())
}

/// True when a plugin listens to mending.
pub(crate) fn mend_listening() -> bool {
    listening(ev::ITEM_MEND)
}

/// An orb about to mend an item of a player. None when cancelled.
pub(crate) fn item_mend(
    id: i32,
    stack: &ItemStack,
    slot: usize,
    orb: (i32, [f64; 3]),
    repair: i32,
    consumed: i32,
) -> Option<i32> {
    let Some(v) = fire(ev::ITEM_MEND, |w| {
        w.int(id);
        item(w, stack);
        w.int(slot as i32).int(orb.0);
        for c in orb.1 {
            w.double(c);
        }
        w.int(repair).int(consumed);
    }) else {
        return Some(repair);
    };
    if v.cancelled() {
        return None;
    }
    Some(v.reader().int().unwrap_or(repair))
}

/// A criterion a player just earned. True when a plugin takes it back.
pub(crate) fn advancement_grant(id: i32, key: &str, criterion: &str) -> bool {
    fire(ev::ADVANCEMENT_GRANT, |w| {
        w.int(id).str(key).str(criterion);
    })
    .is_some_and(|v| v.cancelled())
}

/// A criterion about to be revoked. True when a plugin keeps it.
pub(crate) fn advancement_revoke(id: i32, key: &str, criterion: &str, undone: bool) -> bool {
    fire(ev::ADVANCEMENT_REVOKE, |w| {
        w.int(id).str(key).str(criterion).int(i32::from(undone));
    })
    .is_some_and(|v| v.cancelled())
}

/// A finished advancement with its announcement. None when nobody listens.
pub(crate) fn advancement(
    id: i32,
    key: &str,
    message: Option<&magnetite_text::Component>,
) -> Option<Option<magnetite_text::Component>> {
    let v = fire(ev::ADVANCEMENT_DONE, |w| {
        w.int(id).str(key);
        w.str(&message.map_or_else(String::new, |m| m.to_json().to_string()));
    })?;
    let mut r = v.reader();
    let text = r.str()?;
    Some((!text.is_empty()).then(|| magnetite_text::Component::from_json_str(text)))
}

// Distance and time stats Paper leaves out of the increment event as too frequent.
fn spammy(name: &str) -> bool {
    let path = name.strip_prefix("minecraft:").unwrap_or(name);
    path.ends_with("_one_cm")
        || matches!(
            path,
            "play_time"
                | "time_since_death"
                | "sneak_time"
                | "total_world_time"
                | "time_since_rest"
        )
}

/// True when a plugin listens to statistics.
pub(crate) fn statistic_listening() -> bool {
    listening(ev::STATISTIC)
}

/// A statistic about to go up. True when cancelled. Custom stats Paper skips never fire.
pub(crate) fn statistic(id: i32, kind: i32, key: &str, old: i32, new: i32) -> bool {
    if kind == 8 && spammy(key) {
        return false;
    }
    fire(ev::STATISTIC, |w| {
        w.int(id).int(kind).str(key).int(old).int(new);
    })
    .is_some_and(|v| v.cancelled())
}

/// A book as a book edit event sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BookVerdict {
    pub signing: bool,
    pub title: String,
    pub author: String,
    pub pages: Vec<String>,
}

/// True when a plugin listens to book edits.
pub(crate) fn edit_book_listening() -> bool {
    listening(ev::EDIT_BOOK)
}

/// A player about to edit or sign a book. None when cancelled.
pub(crate) fn edit_book(
    id: i32,
    slot: i32,
    old: &[String],
    new: BookVerdict,
) -> Option<BookVerdict> {
    let pages = |w: &mut WireWriter, list: &[String]| {
        w.int(list.len() as i32);
        for p in list {
            w.str(p);
        }
    };
    let v = fire(ev::EDIT_BOOK, |w| {
        w.int(id).int(slot).int(i32::from(new.signing));
        pages(w, old);
        pages(w, &new.pages);
        w.str(&new.title).str(&new.author);
    });
    let Some(v) = v else {
        return Some(new);
    };
    if v.cancelled() {
        return None;
    }
    let mut r = v.reader();
    let (Some(title), Some(author), Some(n)) = (r.str(), r.str(), r.int()) else {
        return Some(new);
    };
    let (title, author) = (title.to_owned(), author.to_owned());
    let mut out = Vec::new();
    for _ in 0..n.clamp(0, 100) {
        match r.str() {
            Some(p) => out.push(p.to_owned()),
            None => break,
        }
    }
    Some(BookVerdict {
        signing: v.has(2),
        title,
        author,
        pages: out,
    })
}

/// A velocity about to be sent to a player. None when cancelled.
pub(crate) fn velocity(id: i32, v: [f64; 3]) -> Option<[f64; 3]> {
    let Some(verdict) = fire(ev::VELOCITY, |w| {
        w.int(id);
        for c in v {
            w.double(c);
        }
    }) else {
        return Some(v);
    };
    if verdict.cancelled() {
        return None;
    }
    if !verdict.has(2) {
        return Some(v);
    }
    let mut r = verdict.reader();
    let mut out = v;
    for c in &mut out {
        *c = f64::from_bits(r.long()? as u64);
    }
    Some(out)
}

/// Whether the client of a player still has to learn its velocity.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MotionDue {
    #[default]
    No,
    Now,
    /// The client just took a push of its own.
    NextTick,
}

/// Tells the client of a pushed player its velocity when the tick ends.
pub(crate) fn motion_due(e: &mut GameEntity) {
    if let Some(st) = crate::survival::state(e)
        && st.motion == MotionDue::No
    {
        st.motion = MotionDue::Now;
    }
}

/// Lets a push the client takes itself act for one tick.
pub(crate) fn motion_waits(e: &mut GameEntity) {
    if let Some(st) = crate::survival::state(e)
        && st.motion == MotionDue::Now
    {
        st.motion = MotionDue::NextTick;
    }
}

/// Sends a player its own velocity at once and asks nobody.
pub(crate) fn tell_motion(e: &mut GameEntity) {
    if let Some(st) = crate::survival::state(e) {
        st.motion = MotionDue::No;
    }
    let [x, y, z] = e.vel.to_array();
    if let Some(p) = e.player() {
        p.link.send(&SetEntityMotion {
            id: e.id,
            movement: LpVec3 { x, y, z },
        });
    }
}

/// Sends the push of a melee hit at once and gives the server its old velocity back.
pub(crate) fn melee_motion(e: &mut GameEntity, old: Vec3) {
    if crate::survival::state(e).is_none_or(|s| s.motion == MotionDue::No) {
        return;
    }
    let Some(v) = velocity(e.id, old.to_array()) else {
        return;
    };
    let v = Vec3::from_array(v);
    if v != old {
        e.vel = v;
    }
    tell_motion(e);
    e.vel = old;
}

/// Sends every pushed player its velocity after the event. True when a listener heard of one.
pub(crate) fn motions(game: &mut Game) -> bool {
    let mut heard = false;
    let mut due = Vec::new();
    for &id in game.views.keys() {
        let Some(st) = game.entities.get_mut(id).and_then(crate::survival::state) else {
            continue;
        };
        match st.motion {
            MotionDue::No => {}
            MotionDue::Now => due.push(id),
            MotionDue::NextTick => st.motion = MotionDue::Now,
        }
    }
    due.sort_unstable();
    for id in due {
        let Some(old) = game.entities.get(id).map(|e| e.vel.to_array()) else {
            continue;
        };
        heard |= listening(ev::VELOCITY);
        let new = crate::world_access::plugin_code(game, || velocity(id, old));
        let Some(e) = game.entities.get_mut(id) else {
            continue;
        };
        let Some(new) = new else {
            if let Some(st) = crate::survival::state(e) {
                st.motion = MotionDue::No;
            }
            continue;
        };
        if new != old {
            e.vel = Vec3::from_array(new);
        }
        tell_motion(e);
        e.sync_velocity = true;
        let state = e.pub_state();
        if let Some(p) = game.entities.published(id) {
            p.publish(&state);
        }
    }
    heard
}

/// A recipe a player is about to discover. None when cancelled.
pub(crate) fn recipe_discover(id: i32, key: &str, notifies: bool) -> Option<bool> {
    let Some(v) = fire(ev::RECIPE_DISCOVER, |w| {
        w.int(id).str(key).int(i32::from(notifies));
    }) else {
        return Some(notifies);
    };
    if v.cancelled() {
        return None;
    }
    Some(notifies != v.has(2))
}

/// Client settings about to apply. Hands are 0 left and 1 right.
pub(crate) fn client_info(
    e: &crate::game::GameEntity,
    info: &magnetite_protocol::packets::config::ClientInformation,
) {
    use magnetite_data::entity_data::avatar::DATA_PLAYER_MAIN_HAND;
    use magnetite_protocol::types::MetaValue;
    let (hand, locale) = (info.main_hand, info.language.as_str());
    if e.player().is_some() && listening(ev::CLIENT_OPTIONS) {
        fire(ev::CLIENT_OPTIONS, |w| {
            w.int(e.id).str(locale).int(i32::from(info.view_distance));
            w.int(info.chat_visibility).int(i32::from(info.chat_colors));
            w.int(i32::from(info.skin_parts)).int(hand.rem_euclid(2));
            w.int(i32::from(info.text_filtering))
                .int(i32::from(info.allows_listing));
            w.int(info.particle_status);
        });
    }
    if !listening(ev::MAIN_HAND) && !listening(ev::LOCALE) {
        return;
    }
    let Some(p) = e.player() else {
        return;
    };
    let old_hand = match e.meta.get(DATA_PLAYER_MAIN_HAND.index) {
        Some(MetaValue::HumanoidArm(h)) => *h,
        _ => 1,
    };
    let new_hand = hand.rem_euclid(2);
    if old_hand != new_hand {
        fire(ev::MAIN_HAND, |w| {
            w.int(e.id).int(new_hand);
        });
    }
    let changed = *p.host.locale.lock() != locale;
    if changed {
        fire(ev::LOCALE, |w| {
            w.int(e.id).str(locale);
        });
    }
}

/// An enchantment as its registry key and level.
pub(crate) type Ench = (String, i32);

/// True when a plugin listens to enchanting.
pub(crate) fn enchant_listening() -> bool {
    listening(ev::ENCHANT_ITEM)
}

/// A player about to enchant with a row. None when cancelled.
pub(crate) fn enchant_item(
    (id, pos): (i32, [i32; 3]),
    menu: &Menu,
    cost: i32,
    hint: Ench,
    button: i32,
    list: Vec<Ench>,
) -> Option<(i32, Vec<Ench>)> {
    let Some(v) = fire(ev::ENCHANT_ITEM, |w| {
        w.int(id).int(pos[0]).int(pos[1]).int(pos[2]);
        own_items(w, menu);
        w.int(cost);
        w.str(&hint.0).int(hint.1).int(button);
        w.int(list.len() as i32);
        for (k, l) in &list {
            w.str(k).int(*l);
        }
    }) else {
        return Some((cost, list));
    };
    if v.cancelled() {
        return None;
    }
    let mut r = v.reader();
    let (Some(cost), Some(n)) = (r.int(), r.int()) else {
        return Some((cost, list));
    };
    let mut out = Vec::new();
    for _ in 0..n.clamp(0, 256) {
        let (Some(k), Some(l)) = (r.str(), r.int()) else {
            break;
        };
        out.push((k.to_owned(), l));
    }
    Some((cost, out))
}

/// One enchanting table offer.
pub(crate) type Offer = (String, i32, i32);

/// True when a plugin listens to the enchanting offers.
pub(crate) fn prepare_enchant_listening() -> bool {
    listening(ev::PREPARE_ENCHANT)
}

/// Enchanting table offers were computed. None when cancelled.
pub(crate) fn prepare_enchant(
    id: i32,
    pos: [i32; 3],
    menu: &Menu,
    preset_cancel: bool,
    offers: &[Offer; 3],
) -> Option<[Offer; 3]> {
    let Some(v) = fire(ev::PREPARE_ENCHANT, |w| {
        w.int(id).int(pos[0]).int(pos[1]).int(pos[2]);
        own_items(w, menu);
        w.int(menu.x.levels).int(i32::from(preset_cancel));
        for (k, l, c) in offers {
            w.str(k).int(*l).int(*c);
        }
    }) else {
        return (!preset_cancel).then(|| offers.clone());
    };
    if v.cancelled() {
        return None;
    }
    let mut r = v.reader();
    let mut out = offers.clone();
    for o in &mut out {
        let (Some(k), Some(l), Some(c)) = (r.str(), r.int(), r.int()) else {
            break;
        };
        *o = (k.to_owned(), l, c);
    }
    Some(out)
}

/// What listeners made of the result of a station.
pub(crate) struct Prepared {
    /// Another result.
    pub result: Option<ItemStack>,
    /// The cost a plugin worked out for an anvil.
    pub cost: Option<i32>,
    /// Sends the whole menu again.
    pub resend: bool,
}

/// True when a plugin listens to the results of stations.
pub(crate) fn prepare_result_listening() -> bool {
    listening(ev::PREPARE_RESULT)
}

/// Asks plugins about the result of a station.
pub(crate) fn prepare_result(id: i32, menu: &Menu) -> Option<Prepared> {
    let v = fire(ev::PREPARE_RESULT, |w| {
        w.int(id).int(menu_code(menu.kind));
        own_items(w, menu);
        w.str(menu.x.text.as_deref().unwrap_or_default());
    })?;
    let mut r = v.reader();
    let result = r.bytes().map(parse_item);
    Some(Prepared {
        result: result.filter(|_| v.has(2)),
        cost: r.int(),
        resend: v.has(4),
    })
}

/// What trade listeners decided.
#[derive(Debug, Clone)]
pub(crate) struct TradeVerdict {
    pub reward_exp: bool,
    /// True when the recipe gives the player experience.
    pub orb: bool,
    pub increase_uses: bool,
    pub result: ItemStack,
    pub max_uses: i32,
    pub xp: i32,
}

/// True when a plugin listens to trades.
pub(crate) fn trade_listening() -> bool {
    listening(ev::TRADE)
}

/// A player about to take a trade of a merchant. None when cancelled.
pub(crate) fn trade(
    id: i32,
    merchant: i32,
    offer: &magnetite_protocol::types::MerchantOffer,
    cost_a: &ItemStack,
    cost_b: &ItemStack,
) -> Option<TradeVerdict> {
    let vanilla = TradeVerdict {
        reward_exp: merchant != 0,
        orb: !offer.no_orb,
        increase_uses: true,
        result: offer.result.clone(),
        max_uses: offer.max_uses,
        xp: offer.xp,
    };
    let Some(v) = fire(ev::TRADE, |w| {
        w.int(id).int(merchant);
        item(w, &offer.result);
        item(w, cost_a);
        item(w, cost_b);
        w.int(offer.uses).int(offer.max_uses);
        w.int(i32::from(!offer.no_orb)).int(offer.xp);
        w.int(offer.price_multiplier.to_bits() as i32);
        w.int(offer.demand).int(offer.special_price_diff).int(1);
    }) else {
        return Some(vanilla);
    };
    if v.cancelled() {
        return None;
    }
    let mut r = v.reader();
    let (Some(reward), Some(increase), Some(result)) = (r.int(), r.int(), r.bytes()) else {
        return Some(vanilla);
    };
    let result = parse_item(result);
    Some(TradeVerdict {
        reward_exp: reward != 0,
        increase_uses: increase != 0,
        result,
        max_uses: r.int().unwrap_or(vanilla.max_uses),
        xp: r.int().unwrap_or(vanilla.xp),
        orb: r.int().map_or(vanilla.orb, |v| v != 0),
    })
}

/// Sends both hand slots again after a cancelled use the client may have predicted.
pub(crate) fn resync_hands(p: &crate::game::GameEntity) {
    use magnetite_protocol::packets::play::SetPlayerInventory;
    let Some(s) = p.player() else {
        return;
    };
    for slot in [s.inventory.selected, 40] {
        s.link.send(&SetPlayerInventory {
            slot: slot as i32,
            item: s.inventory.slots[slot].clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use magnetite_entity::player_hooks::ids;
    use magnetite_jvm::events as ev;

    #[test]
    fn hook_ids_match_the_bridge_ids() {
        assert_eq!(ids::BUCKET_EMPTY, ev::BUCKET_EMPTY);
        assert_eq!(ids::BUCKET_FILL, ev::BUCKET_FILL);
        assert_eq!(ids::BUCKET_ENTITY, ev::BUCKET_ENTITY);
        assert_eq!(ids::FISH, ev::FISH);
        assert_eq!(ids::ITEM_DAMAGE, ev::ITEM_DAMAGE);
        assert_eq!(ids::ITEM_BREAK, ev::ITEM_BREAK);
    }

    #[test]
    fn frequent_stats_never_fire() {
        assert!(super::spammy("minecraft:walk_one_cm"));
        assert!(super::spammy("minecraft:play_time"));
        assert!(!super::spammy("minecraft:jump"));
    }
}

#[cfg(test)]
#[path = "ready_tests.rs"]
mod ready_tests;

#[cfg(test)]
#[path = "player_rules_tests.rs"]
mod rules_tests;
