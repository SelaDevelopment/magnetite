// Asks plugins about the deaths of players and mobs.

use crate::plugin_events::{fire, hit_source, item, mob_facts, parse_item};
use crate::survival::NextLife;
use magnetite_entity::{DamageSource, DeathCry, HurtFacts, Passing};
use magnetite_jvm::events::{self as ev, Verdict};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;

/// The death of a player. Listeners may change all of it.
pub(crate) struct PlayerEnd {
    /// What every dying body leaves.
    pub body: Passing,
    pub keep_inventory: bool,
    /// Whether the message shows at all.
    pub show: bool,
    pub drop_exp: bool,
    /// None for a death without a message.
    pub message: Option<Component>,
    /// Text of the death screen in place of the message.
    pub screen: Option<Component>,
    /// Experience after the respawn when a listener had a say.
    pub after: Option<NextLife>,
    /// Inventory slots that stay full.
    pub kept: Vec<usize>,
    /// More items for the emptied inventory.
    pub extra: Vec<ItemStack>,
}

// What a dying body leaves.
fn put_passing(w: &mut WireWriter, p: &Passing) {
    w.double(p.revive).int(i32::from(p.cry.wanted));
    w.str(p.cry.sound.as_deref().unwrap_or_default());
    w.int(p.cry.source);
    w.double(f64::from(p.cry.volume));
    w.double(f64::from(p.cry.pitch));
    w.int(p.xp).int(p.drops.len() as i32);
    for stack in &p.drops {
        item(w, stack);
    }
}

fn read_items(r: &mut WireReader) -> Option<Vec<ItemStack>> {
    let mut out = Vec::new();
    for _ in 0..r.int()?.clamp(0, 4096) {
        let stack = parse_item(r.bytes()?);
        if !stack.is_empty() {
            out.push(stack);
        }
    }
    Some(out)
}

// What listeners made of a death.
fn read_passing(r: &mut WireReader, saved: bool) -> Option<Passing> {
    let revive = r.double()?;
    let wanted = r.int()? != 0;
    let sound = Some(r.str()?.to_owned()).filter(|s| !s.is_empty());
    let cry = DeathCry {
        wanted,
        sound,
        source: r.int()?,
        volume: r.double()? as f32,
        pitch: r.double()? as f32,
    };
    Some(Passing {
        xp: r.int()?.max(0),
        drops: read_items(r)?,
        cry,
        revive,
        saved,
    })
}

fn read_text(r: &mut WireReader) -> Option<Option<Component>> {
    let text = r.str()?;
    Some((!text.is_empty()).then(|| Component::from_json_str(text)))
}

fn read_end(v: &Verdict) -> Option<PlayerEnd> {
    let mut r = v.reader();
    let body = read_passing(&mut r, v.cancelled())?;
    let message = read_text(&mut r)?;
    let screen = read_text(&mut r)?;
    let after = NextLife {
        keep: v.has(4),
        points: r.int()?,
        level: r.int()?,
        total: r.int()?,
    };
    let mut kept = Vec::new();
    for _ in 0..r.int()?.clamp(0, 64) {
        kept.push(r.int()? as usize);
    }
    Some(PlayerEnd {
        body,
        keep_inventory: v.has(2),
        show: v.has(8),
        drop_exp: v.has(16),
        message,
        screen,
        after: Some(after),
        kept,
        extra: read_items(&mut r)?,
    })
}

/// Fires the death event of a player.
pub(crate) fn player(id: i32, src: &DamageSource, end: PlayerEnd) -> PlayerEnd {
    let text = end.message.as_ref();
    let answer = fire(ev::PLAYER_DEATH, |w| {
        w.int(id);
        hit_source(w, src);
        put_passing(w, &end.body);
        w.str(&text.map_or_else(String::new, |t| t.to_json().to_string()));
        w.int(i32::from(end.keep_inventory))
            .int(i32::from(end.show));
    });
    answer.and_then(|v| read_end(&v)).unwrap_or(end)
}

/// Fires the death event of a mob or a stand.
pub(crate) fn mob(f: &HurtFacts, src: &DamageSource, end: &mut Passing) {
    let answer = fire(ev::ENTITY_DEATH, |w| {
        mob_facts(w, f);
        hit_source(w, src);
        put_passing(w, end);
    });
    let read = |v: Verdict| read_passing(&mut v.reader(), v.cancelled());
    if let Some(now) = answer.and_then(read) {
        *end = now;
    }
}

#[cfg(test)]
#[path = "death_tests.rs"]
mod tests;
