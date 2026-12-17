// Typed menu views of plugins.

use crate::host::{GameHost, HostPlayer};
use crate::plugin_events::{menu_code, parse_item, parse_menu};
use magnetite_inventory::{Kind, Menu};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::types::{ItemCost, ItemStack, MerchantOffer};
use magnetite_text::Component;

/// Menu ops of the player_menu slot that typed views use.
pub(crate) mod op {
    /// Opens the menu of a block for a view.
    pub const OPEN_BLOCK: i32 = 6;
    /// Sets one slot of the open menu.
    pub const SLOT: i32 = 7;
    /// Sets a typed field of the open menu.
    pub const FIELD: i32 = 8;
    /// Replaces the offers of the open trading menu and sends them.
    pub const OFFERS: i32 = 9;
    /// Names the view token the next menu opens for.
    pub const EXPECT: i32 = 10;
    /// Shows a menu a plugin runs.
    pub const RUN: i32 = 11;
    /// Sends the open menu to the client again.
    pub const RESEND: i32 = 12;
    /// Sets a slot of the crafting grid in the inventory.
    pub const GRID: i32 = 13;
    /// Opens the menu of a vehicle or mount.
    pub const OPEN_ENTITY: i32 = 14;
    /// Shows the open menu under another title.
    pub const TITLE: i32 = 15;
    /// Sends whatever menu is open to the client again.
    pub const REFRESH: i32 = 16;
}

/// Typed fields the field op sets.
mod field {
    pub const REPAIR_ITEM_COUNT: i32 = 1;
    pub const REPAIR_COST: i32 = 2;
    pub const MAX_REPAIR_COST: i32 = 3;
    pub const BYPASS_LEVELS: i32 = 4;
    pub const PRIMARY: i32 = 5;
    pub const SECONDARY: i32 = 6;
    pub const DATA: i32 = 7;
    pub const CRAFTER_SLOT: i32 = 8;
    pub const SEED: i32 = 9;
    pub const OFFERS: i32 = 10;
    pub const PAGE: i32 = 11;
}

/// A block menu a plugin view opens.
pub(crate) type BlockView = ([i32; 3], Option<Component>, bool, bool);

/// What stands behind an open menu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Behind {
    #[default]
    Nothing,
    /// A block that holds the items of the menu.
    Items([i32; 3]),
    /// A block with a state but without the items of the menu.
    Block([i32; 3]),
    Entity(i32),
    /// The ender chest of the player and the block it opened from.
    EnderChest([i32; 3]),
    /// A block without a state like an anvil.
    Station([i32; 3]),
}

impl Behind {
    /// Appends the mode and the place or id.
    pub(crate) fn put(self, w: &mut WireWriter) {
        let (mode, at) = match self {
            Self::Nothing => {
                w.int(0);
                return;
            }
            Self::Items(at) => (1, at),
            Self::Block(at) => (2, at),
            Self::Entity(id) => (3, [id, 0, 0]),
            Self::EnderChest(at) => (4, at),
            Self::Station(at) => (5, at),
        };
        w.int(mode).int(at[0]).int(at[1]).int(at[2]);
    }
}

/// What plugins see of the open menu of a player.
#[derive(Debug, Default)]
pub(crate) struct MenuMirror {
    window: i32,
    token: i32,
    pending: i32,
    code: i32,
    title: String,
    behind: Behind,
    merchant: i32,
    data: Vec<i32>,
    ints: Vec<i32>,
    strs: Vec<String>,
    own: Vec<ItemStack>,
    /// The menu while an event about it runs.
    live: Option<Menu>,
}

impl MenuMirror {
    /// Slots of the menu own container as plugins last saw them.
    pub(crate) fn own(&self) -> Vec<ItemStack> {
        self.own.clone()
    }

    // Takes the values of a menu.
    fn fill(&mut self, menu: &Menu) {
        (self.ints, self.strs) = typed_state(menu);
        if self.data != menu.data {
            self.data.clone_from(&menu.data);
        }
        if self.own != menu.own {
            self.own.clone_from(&menu.own);
        }
    }
}

/// Runs an event about an open menu. Plugins see the menu as it is now and their changes land in it.
pub(crate) fn live<R>(
    host: &GameHost,
    id: i32,
    menu: &mut Menu,
    ask: impl FnOnce(&Menu) -> R,
) -> R {
    let shown = |p: &HostPlayer| menu.id != 0 && p.menu.lock().window == menu.id;
    let Some(player) = host.player(id).filter(|p| shown(p)) else {
        return ask(menu);
    };
    {
        let mut m = player.menu.lock();
        m.fill(menu);
        m.live = Some(menu.clone());
    }
    let r = ask(menu);
    if let Some(now) = player.menu.lock().live.take() {
        *menu = now;
    }
    r
}

/// Lands a plugin change in the menu an event is about. False when no event about it runs.
pub(crate) fn write_live(host: &HostPlayer, op: i32, data: &[u8]) -> bool {
    if !matches!(op, op::SLOT | op::FIELD | op::RESEND) || target(host, data).is_none() {
        return false;
    }
    let mut m = host.menu.lock();
    let Some(mut menu) = m.live.take() else {
        return false;
    };
    write(&mut menu, op, data);
    m.fill(&menu);
    m.live = Some(menu);
    true
}

/// Records the open menu for plugin reads.
pub(crate) fn publish(host: &HostPlayer, menu: &Menu, behind: Behind, merchant: i32) {
    let mut m = host.menu.lock();
    if m.window != menu.id {
        m.window = menu.id;
        m.token = std::mem::take(&mut m.pending);
        m.title = menu.title.to_json().to_string();
    }
    m.code = menu_code(menu.kind);
    m.behind = behind;
    m.merchant = merchant;
    m.fill(menu);
}

/// Records that no menu is open.
pub(crate) fn closed(host: &HostPlayer) {
    let mut m = host.menu.lock();
    let pending = m.pending;
    *m = MenuMirror {
        pending,
        ..MenuMirror::default()
    };
}

// The typed values of a menu kind.
fn typed_state(menu: &Menu) -> (Vec<i32>, Vec<String>) {
    let x = &menu.x;
    match menu.kind {
        Kind::Anvil => (
            vec![
                i32::from(x.text.is_some()),
                x.repair_count,
                x.cost,
                x.max_cost.unwrap_or(40),
                i32::from(x.bypass_levels),
            ],
            vec![x.text.clone().unwrap_or_default()],
        ),
        Kind::Beacon => (vec![x.levels, x.primary, x.secondary], Vec::new()),
        Kind::Enchanting => {
            let mut ints = vec![x.seed];
            for i in 0..3 {
                ints.extend([x.clue[i], x.clue_level[i], x.costs[i]]);
            }
            let keys = x
                .clue
                .iter()
                .map(|&c| registry_key("minecraft:enchantment", c));
            (ints, keys.collect())
        }
        Kind::Lectern => (vec![x.page], Vec::new()),
        Kind::Loom => {
            let keys = x
                .patterns
                .iter()
                .map(|&p| registry_key("minecraft:banner_pattern", p));
            (vec![x.selected], keys.collect())
        }
        Kind::Stonecutter => {
            let all = &magnetite_inventory::recipes().all;
            let keys = x
                .options
                .iter()
                .filter_map(|&i| all.get(i).map(|r| r.id.clone()));
            (vec![x.selected], keys.collect())
        }
        Kind::Crafter => {
            let mask = (0..9).filter(|&i| x.disabled[i]).fold(0, |m, i| m | 1 << i);
            (vec![mask, i32::from(x.triggered)], Vec::new())
        }
        Kind::Merchant => (vec![x.trade, x.merchant_level, x.merchant_xp], Vec::new()),
        _ => (Vec::new(), Vec::new()),
    }
}

fn registry_id(registry: &str, key: &str) -> i32 {
    magnetite_data::network::registry(registry)
        .and_then(|r| r.id_of(key))
        .map_or(-1, |i| i as i32)
}

fn registry_key(registry: &str, id: i32) -> String {
    usize::try_from(id)
        .ok()
        .and_then(|i| magnetite_data::network::registry(registry)?.entries.get(i))
        .map_or_else(String::new, |e| e.id.clone())
}

/// Answers the menu view query with the open menu record of a player.
pub(crate) fn read(host: Option<&HostPlayer>, w: &mut WireWriter) -> Result<(), i32> {
    let Some(host) = host else {
        return Err(-1);
    };
    let m = host.menu.lock();
    w.int(m.window).int(m.token).int(m.code).str(&m.title);
    m.behind.put(w);
    w.int(m.merchant);
    w.int(m.data.len() as i32);
    for &d in &m.data {
        w.int(d);
    }
    w.int(m.ints.len() as i32);
    for &i in &m.ints {
        w.int(i);
    }
    w.int(m.strs.len() as i32);
    for s in &m.strs {
        w.str(s);
    }
    Ok(())
}

/// The window a view op is for.
pub(crate) fn target(host: &HostPlayer, data: &[u8]) -> Option<i32> {
    let target = WireReader::new(data).int()?;
    let m = host.menu.lock();
    let hit = m.window != 0 && (target == m.window || (target < 0 && -target == m.token));
    hit.then_some(m.window)
}

/// Reads the title op.
pub(crate) fn title(data: &[u8]) -> Option<Component> {
    let mut r = WireReader::new(data);
    r.int()?;
    r.str().map(Component::from_json_str)
}

/// Records the new title of the open menu.
pub(crate) fn retitled(host: &HostPlayer, menu: &Menu) {
    host.menu.lock().title = menu.title.to_json().to_string();
}

/// Takes the token of the view the next menu opens for.
pub(crate) fn expect(host: &HostPlayer, data: &[u8]) {
    if let Some(token) = WireReader::new(data).int() {
        host.menu.lock().pending = token;
    }
}

/// A menu a plugin runs.
pub(crate) struct RunMenu {
    pub window: i32,
    /// True when the plugin decides what happens to the items once the menu closes.
    pub keeps: bool,
    pub kind: Kind,
    pub title: Component,
    pub items: Vec<ItemStack>,
}

/// Reads the run op.
pub(crate) fn run_menu(data: &[u8]) -> Option<RunMenu> {
    let mut r = WireReader::new(data);
    let (window, keeps) = (r.int()?, r.int()? != 0);
    let (kind, title, items) = parse_menu(data.get(8..)?)?;
    Some(RunMenu {
        window,
        keeps,
        kind,
        title: Component::from_json_str(&title),
        items,
    })
}

/// Reads the block view open op.
pub(crate) fn block_view(data: &[u8]) -> Option<BlockView> {
    let mut r = WireReader::new(data);
    let pos = [r.int()?, r.int()?, r.int()?];
    let reach = r.int()? != 0;
    let single = r.int()? != 0;
    let title = r.str()?;
    let title = (!title.is_empty()).then(|| Component::from_json_str(title));
    Some((pos, title, reach, single))
}

/// Applies a slot, field or offers op to the open menu. True when the offers changed.
pub(crate) fn write(m: &mut Menu, op: i32, data: &[u8]) -> bool {
    let mut r = WireReader::new(data);
    if r.int().is_none() {
        return false;
    }
    match op {
        op::SLOT => {
            let (Some(slot), Some(bytes)) = (r.int(), r.bytes()) else {
                return false;
            };
            if let Ok(i) = usize::try_from(slot)
                && i < m.own.len()
            {
                m.put(i, parse_item(bytes));
            }
            false
        }
        op::FIELD => {
            set_field(m, &mut r);
            false
        }
        op::RESEND => {
            m.broadcast_full();
            false
        }
        op::OFFERS => {
            let (Some(level), Some(xp)) = (r.int(), r.int()) else {
                return false;
            };
            let Some(offers) = read_offers(&mut r) else {
                return false;
            };
            if m.kind != Kind::Merchant {
                return false;
            }
            m.x.offers = offers;
            m.x.merchant_level = level;
            m.x.merchant_xp = xp;
            if m.own.iter().any(|i| !i.is_empty()) {
                magnetite_inventory::merchant_changed(m);
            }
            true
        }
        _ => false,
    }
}

fn set_data(m: &mut Menu, i: usize, v: i32) {
    if let Some(d) = m.data.get_mut(i) {
        *d = v;
    }
}

fn set_field(m: &mut Menu, r: &mut WireReader<'_>) {
    let Some(f) = r.int() else {
        return;
    };
    if m.kind == Kind::Enchanting && f == field::OFFERS {
        // Each row is the enchantment key or empty.
        for i in 0..3 {
            let (Some(key), Some(level), Some(cost)) = (r.str(), r.int(), r.int()) else {
                return;
            };
            let clue = registry_id("minecraft:enchantment", key);
            m.x.clue[i] = clue;
            m.x.clue_level[i] = if clue < 0 { -1 } else { level };
            m.x.costs[i] = cost;
            set_data(m, i, cost);
            set_data(m, 4 + i, clue);
            set_data(m, 7 + i, m.x.clue_level[i]);
        }
        return;
    }
    let Some(v) = r.int() else {
        return;
    };
    match (m.kind, f) {
        (Kind::Anvil, field::REPAIR_ITEM_COUNT) => m.x.repair_count = v,
        (Kind::Anvil, field::REPAIR_COST) => {
            m.x.cost = v;
            set_data(m, 0, v);
        }
        (Kind::Anvil, field::MAX_REPAIR_COST) => m.x.max_cost = Some(v),
        (Kind::Anvil, field::BYPASS_LEVELS) => m.x.bypass_levels = v != 0,
        (Kind::Beacon, field::PRIMARY) => {
            m.x.primary = v;
            set_data(m, 1, v);
        }
        (Kind::Beacon, field::SECONDARY) => {
            m.x.secondary = v;
            set_data(m, 2, v);
        }
        (_, field::DATA) => {
            if let (Ok(i), Some(value)) = (usize::try_from(v), r.int()) {
                set_data(m, i, value);
            }
        }
        (Kind::Crafter, field::CRAFTER_SLOT) => {
            if let (Ok(i), Some(off)) = (usize::try_from(v), r.int())
                && i < 9
            {
                m.x.disabled[i] = off != 0;
                set_data(m, i, off);
            }
        }
        (Kind::Enchanting, field::SEED) => {
            m.x.seed = v;
            set_data(m, 3, v);
        }
        (Kind::Lectern, field::PAGE) => {
            m.x.page = v.min(pages(m) - 1).max(0);
            set_data(m, 0, m.x.page);
        }
        _ => {}
    }
}

// Pages of the book on a lectern.
fn pages(m: &Menu) -> i32 {
    m.own.first().map_or(0, magnetite_inventory::page_count)
}

// Offers in the merchant open record format.
fn read_offers(r: &mut WireReader<'_>) -> Option<Vec<MerchantOffer>> {
    let cost = |bytes: &[u8]| {
        let s = parse_item(bytes);
        (!s.is_empty()).then(|| ItemCost {
            item: s.item,
            count: s.count,
            components: s.components.added,
        })
    };
    let n = r.int()?.clamp(0, 256);
    let mut offers = Vec::new();
    for _ in 0..n {
        let (a, b, result) = (r.bytes()?, r.bytes()?, r.bytes()?);
        let (uses, max_uses, xp, special, demand) =
            (r.int()?, r.int()?, r.int()?, r.int()?, r.int()?);
        let mult = r.long()?;
        let (Some(cost_a), result) = (cost(a), parse_item(result)) else {
            continue;
        };
        if result.is_empty() {
            continue;
        }
        offers.push(MerchantOffer {
            cost_a,
            result,
            cost_b: cost(b),
            out_of_stock: uses >= max_uses,
            uses,
            max_uses,
            xp,
            special_price_diff: special,
            price_multiplier: f64::from_bits(mult as u64) as f32,
            demand,
            no_orb: false,
        });
    }
    Some(offers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> HostPlayer {
        let profile = magnetite_protocol::types::GameProfile {
            id: uuid::Uuid::nil(),
            name: "Viewer".into(),
            properties: Vec::new(),
        };
        let (link, _rx) = magnetite_net::Link::detached(profile, "127.0.0.1:1".parse().unwrap());
        HostPlayer::new(
            link,
            magnetite_command::GameMode::Survival,
            8,
            "en_us",
            Default::default(),
        )
    }

    fn ints(values: &[i32]) -> Vec<u8> {
        let mut w = WireWriter::new();
        for &v in values {
            w.int(v);
        }
        w.finish()
    }

    #[test]
    fn the_mirror_follows_the_open_menu_and_its_token() {
        let h = host();
        expect(&h, &ints(&[7]));
        let mut anvil = magnetite_inventory::new_menu(3, Kind::Anvil, Component::text("A"));
        anvil.x.text = Some("Sword".into());
        anvil.x.cost = 5;
        publish(&h, &anvil, Behind::Nothing, 0);
        let mut w = WireWriter::new();
        read(Some(&h), &mut w).unwrap();
        let bytes = w.finish();
        let mut r = WireReader::new(&bytes);
        assert_eq!((r.int(), r.int(), r.int()), (Some(3), Some(7), Some(114)));
        assert!(r.str().is_some_and(|t| t.contains('A')));
        assert_eq!((r.int(), r.int()), (Some(0), Some(0)));
        let data = r.int().unwrap();
        for _ in 0..data {
            r.int();
        }
        assert_eq!(r.int(), Some(5));
        assert_eq!(
            (r.int(), r.int(), r.int(), r.int(), r.int()),
            (Some(1), Some(0), Some(5), Some(40), Some(0))
        );
        assert_eq!((r.int(), r.str()), (Some(1), Some("Sword")));
        // A view token finds the window.
        assert_eq!(target(&h, &ints(&[-7])), Some(3));
        assert_eq!(target(&h, &ints(&[3])), Some(3));
        assert_eq!(target(&h, &ints(&[-8])), None);
        closed(&h);
        assert_eq!(target(&h, &ints(&[3])), None);
    }

    #[test]
    fn view_writes_set_the_typed_fields() {
        let mut anvil = magnetite_inventory::new_menu(1, Kind::Anvil, Component::text("A"));
        let f = |field: i32, values: &[i32]| {
            let mut w = WireWriter::new();
            w.int(1).int(field);
            for &v in values {
                w.int(v);
            }
            w.finish()
        };
        write(&mut anvil, op::FIELD, &f(field::REPAIR_COST, &[12]));
        write(&mut anvil, op::FIELD, &f(field::MAX_REPAIR_COST, &[60]));
        write(&mut anvil, op::FIELD, &f(field::BYPASS_LEVELS, &[1]));
        assert_eq!((anvil.x.cost, anvil.data[0]), (12, 12));
        assert_eq!((anvil.x.max_cost, anvil.x.bypass_levels), (Some(60), true));
        let mut table = magnetite_inventory::new_menu(1, Kind::Enchanting, Component::text("E"));
        write(&mut table, op::FIELD, &f(field::SEED, &[99]));
        let mut w = WireWriter::new();
        w.int(1).int(field::OFFERS);
        w.str("minecraft:sharpness").int(2).int(7);
        w.str("").int(0).int(0);
        w.str("minecraft:unbreaking").int(3).int(30);
        write(&mut table, op::FIELD, &w.finish());
        let sharpness = registry_id("minecraft:enchantment", "minecraft:sharpness");
        let unbreaking = registry_id("minecraft:enchantment", "minecraft:unbreaking");
        assert!(sharpness >= 0 && unbreaking >= 0);
        assert_eq!(table.x.seed, 99);
        assert_eq!(table.x.clue, [sharpness, -1, unbreaking]);
        assert_eq!(
            (table.x.clue_level, table.x.costs),
            ([2, -1, 3], [7, 0, 30])
        );
        assert_eq!(
            &table.data[..10],
            &[7, 0, 30, 99, sharpness, -1, unbreaking, 2, -1, 3]
        );
        // The mirror reads the offers back as keys.
        let (ints, strs) = typed_state(&table);
        assert_eq!(ints[..4], [99, sharpness, 2, 7]);
        assert_eq!(strs, ["minecraft:sharpness", "", "minecraft:unbreaking"]);
        let mut crafter = magnetite_inventory::new_menu(1, Kind::Crafter, Component::text("C"));
        write(&mut crafter, op::FIELD, &f(field::CRAFTER_SLOT, &[4, 1]));
        assert!(crafter.x.disabled[4]);
        // A field of another menu kind changes nothing.
        write(&mut crafter, op::FIELD, &f(field::PAGE, &[3]));
        assert_eq!(crafter.x.page, 0);
    }
}
