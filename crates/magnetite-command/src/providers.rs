use crate::args::GameMode;
use crate::argument::{
    BlockNext, BlockText, HEIGHTMAPS, MIRRORS, OPERATIONS, SWINGS, TEAM_COLORS, TURNS,
};
use crate::complete::{
    Builder, display_slots, filter_resources, full_id_of, slot_names, suggest, suggest_resource,
    suggest_resource_prefixed, tr_tip,
};
use crate::item_cmd::ItemNext;
use crate::item_pred::{Offer, Offers, SUB};
use crate::reader::Reader;
use crate::selector::{Given, OPTIONS, SORTS, SelState, Selector, Source, Target, Trace};
use crate::server::Server;
use magnetite_data::blocks::BlockInfo;
use magnetite_data::files;
use magnetite_protocol::types::command::{
    ArgumentParser, ContextKind, CoordKind, CustomSuggestion, PlainParser,
};
use std::collections::BTreeSet;

/// Element ids and tag ids of a registry.
pub fn registry(server: &dyn Server, key: &str) -> (Vec<String>, Vec<String>) {
    let path = key.strip_prefix("minecraft:").unwrap_or(key);
    let lib = &server.cmd().library;
    let mut ids: BTreeSet<String> = match static_names(path) {
        Some(names) => names.iter().map(|s| (*s).to_owned()).collect(),
        None => file_ids(path, ".json"),
    };
    if let Some(m) = lib.json.get(path) {
        ids.extend(m.keys().cloned());
    }
    if let Some(m) = lib.ids.get(path) {
        ids.extend(m.iter().cloned());
    }
    let mut tags = file_ids(&format!("tags/{path}"), ".json");
    if let Some(m) = lib.pack_tags.get(path) {
        tags.extend(m.keys().cloned());
    }
    (ids.into_iter().collect(), tags.into_iter().collect())
}

/// Whether a registry has an element or a tag as far as that can be told.
pub fn known(server: Option<&dyn Server>, key: &str, id: &str, tag: bool) -> bool {
    let path = key.strip_prefix("minecraft:").unwrap_or(key);
    let name = id.strip_prefix("minecraft:").unwrap_or(id);
    if !tag && let Some(names) = static_names(path) {
        return names.contains(&id) || names.contains(&name);
    }
    let Some(server) = server else {
        return true;
    };
    match path {
        // Plugins add recipes the data files don't know.
        "recipe" => return true,
        "advancement" => return crate::advancement::registry().map.contains_key(id),
        "worldgen/biome" if !tag => return magnetite_data::biomes::id_of(id).is_some(),
        _ => {}
    }
    let lib = &server.cmd().library;
    if tag {
        return files::data(&format!("tags/{path}/{name}.json")).is_some()
            || lib.pack_tags.get(path).is_some_and(|m| m.contains_key(id));
    }
    files::data(&format!("{path}/{name}.json")).is_some()
        || lib.json.get(path).is_some_and(|m| m.contains_key(id))
        || lib.ids.get(path).is_some_and(|m| m.contains(id))
        || registry(server, key).0.is_empty()
}

// Built-in registries some commands name.
fn static_names(path: &str) -> Option<&'static [&'static str]> {
    use magnetite_data::registries as r;
    Some(match path {
        "attribute" => r::ATTRIBUTE.names,
        "entity_type" => r::ENTITY_TYPE.names,
        "mob_effect" => r::MOB_EFFECT.names,
        "point_of_interest_type" => r::POINT_OF_INTEREST_TYPE.names,
        "particle_type" => r::PARTICLE_TYPE.names,
        "sound_event" => r::SOUND_EVENT.names,
        "block" => r::BLOCK.names,
        "item" => r::ITEM.names,
        "environment_attribute" => r::ENVIRONMENT_ATTRIBUTE.names,
        _ => return None,
    })
}

// Ids of the vanilla data files and pack worldgen files under a folder.
fn file_ids(dir: &str, ext: &str) -> BTreeSet<String> {
    let prefix = format!("{dir}/");
    files::list(&prefix)
        .into_iter()
        .filter_map(|p| {
            let name = p.strip_prefix(&prefix)?.strip_suffix(ext)?;
            Some(if name.contains(':') {
                name.to_owned()
            } else {
                format!("minecraft:{name}")
            })
        })
        .collect()
}

// Vanilla recipes the recipe command may give.
fn learnable(v: Option<&serde_json::Value>) -> bool {
    let ty = v
        .and_then(|v| v.get("type"))
        .and_then(|t| t.as_str())
        .unwrap_or("");
    !(ty.starts_with("minecraft:crafting_special_")
        || ty == "minecraft:crafting_decorated_pot"
        || ty.contains("brewing"))
}

fn recipes(server: &dyn Server) -> Vec<String> {
    static VANILLA: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let vanilla = VANILLA.get_or_init(|| {
        file_ids("recipe", ".json")
            .into_iter()
            .filter(|id| {
                let name = id.strip_prefix("minecraft:").unwrap_or(id);
                learnable(files::data_json(&format!("recipe/{name}.json")).as_ref())
            })
            .collect()
    });
    let lib = &server.cmd().library;
    let mut out: BTreeSet<String> = vanilla.iter().cloned().collect();
    if let Some(m) = lib.json.get("recipe") {
        for (id, v) in m {
            if learnable(Some(v)) {
                out.insert(id.clone());
            } else {
                out.remove(id);
            }
        }
    }
    out.into_iter().collect()
}

/// Registry elements and tags.
pub fn suggest_registry(
    server: &dyn Server,
    key: &str,
    tags: bool,
    elements: bool,
    b: &mut Builder,
) {
    let (ids, tag_ids) = registry(server, key);
    if tags {
        suggest_resource_prefixed(&tag_ids, b, "#");
    }
    if elements {
        if key == "minecraft:recipe" {
            suggest_resource(&recipes(server), b);
        } else {
            suggest_resource(&ids, b);
        }
    }
}

/// Parsed arguments of the context a suggestion comes from.
pub struct Args<'a> {
    pub input: &'a str,
    /// Names of the nodes from the command down to the node being completed.
    pub path: Vec<&'a str>,
    /// Arguments by name with their text.
    pub values: Vec<(&'a str, &'a str)>,
}

impl Args<'_> {
    /// Text of an argument.
    pub fn arg(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| *v)
    }

    fn has(&self, name: &str) -> bool {
        self.path.contains(&name)
    }

    fn command(&self) -> &str {
        self.path.first().copied().unwrap_or("")
    }

    fn prev(&self) -> &str {
        let n = self.path.len();
        if n >= 2 { self.path[n - 2] } else { "" }
    }
}

// Entities an entity argument picks.
fn resolve(server: &dyn Server, source: &Source, text: &str, players: bool) -> Option<Vec<Target>> {
    let sel = Selector::parse(text).ok()?;
    let mut found = sel.find(server, source, &server.current_dimension()).ok()?;
    found.retain(|t| t.is_player() || !players);
    (!found.is_empty()).then_some(found)
}

// Score holder names of an argument.
fn holder_names(server: &dyn Server, source: &Source, text: &str) -> Vec<String> {
    if text == "*" {
        return server.cmd().scoreboard.tracked_players();
    }
    if text.starts_with('@') {
        return resolve(server, source, text, false)
            .unwrap_or_default()
            .iter()
            .map(crate::util::holder_name)
            .collect();
    }
    vec![text.to_owned()]
}

fn quote_if_needed(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
    {
        return s.to_owned();
    }
    let mut out = String::from("\"");
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

// The clock a time command names or the one its world follows.
fn asked_clock(args: &Args, server: &mut dyn Server) -> Option<usize> {
    match args.arg("clock") {
        Some(id) => crate::clock::index_of(&crate::complete::full_id_of(id)),
        None => crate::clock::default_of(server.cmd().active_border_dim()),
    }
}

/// Suggestions of a node that asks the server. False when no provider is known.
pub fn custom(
    server: &mut dyn Server,
    source: &Source,
    args: &Args,
    parser: &ArgumentParser,
    b: &mut Builder,
) -> bool {
    let name = args.path.last().copied().unwrap_or("");
    let cmd = args.command();
    if matches!(parser, ArgumentParser::ScoreHolder { .. }) {
        let names = server.known_names(source);
        let out = fill_selector(b, source.may_select(), &names);
        b.add(out);
        return true;
    }
    if matches!(parser, ArgumentParser::Plain(PlainParser::Function)) {
        let lib = &server.cmd().library;
        suggest_resource_prefixed(&lib.tag_names(), b, "#");
        suggest_resource(&lib.function_names(), b);
        return true;
    }
    match (cmd, name) {
        ("advancement", "criterion") => {
            let id = args.arg("advancement").unwrap_or("");
            let id = crate::complete::full_id_of(id);
            if let Some(a) = crate::advancement::registry().map.get(&id) {
                suggest(a.criteria.iter().map(|c| c.name.as_str()), b);
            }
        }
        ("attribute", "id") => {
            let target = args.arg("target").unwrap_or("");
            let attribute = crate::complete::full_id_of(args.arg("attribute").unwrap_or(""));
            if let Some(t) = resolve(&*server, source, target, false).filter(|t| t.len() == 1) {
                suggest_resource(&server.attribute_modifiers(t[0].id, &attribute), b);
            }
        }
        (_, "id") if args.prev() == "bossbar" || cmd == "bossbar" => {
            let ids: Vec<String> = server.cmd().bossbars.bars.keys().cloned().collect();
            suggest_resource(&ids, b);
        }
        (_, "target" | "source") if args.prev() == "storage" => {
            let ids: Vec<String> = server.cmd().storage.keys().cloned().collect();
            suggest_resource(&ids, b);
        }
        ("datapack", "name" | "existing") => {
            let lib = &server.cmd().library;
            let selected: Vec<String> = lib.packs.iter().map(|(id, _)| id.clone()).collect();
            let list: Vec<String> = if name == "name" && args.has("enable") {
                lib.available
                    .iter()
                    .map(|(id, _)| id.clone())
                    .filter(|id| !selected.contains(id))
                    .collect()
            } else {
                selected
            };
            suggest(list.iter().map(|s| quote_if_needed(s)), b);
        }
        ("deop", _) => {
            let names: Vec<String> = server
                .lists()
                .ops
                .iter()
                .map(|(p, _)| p.name.clone())
                .collect();
            suggest(names, b);
        }
        ("op", _) => {
            let players = server.players();
            let names: Vec<String> = players
                .into_iter()
                .filter(|p| server.lists().level(p.uuid) == 0)
                .map(|p| p.name)
                .collect();
            suggest(names, b);
        }
        ("pardon", _) => {
            let names: Vec<String> = server
                .lists()
                .bans
                .iter()
                .filter_map(|x| x.profile.as_ref().map(|p| p.name.clone()))
                .collect();
            suggest(names, b);
        }
        ("pardon-ip", _) => {
            let ips: Vec<String> = server
                .lists()
                .ip_bans
                .iter()
                .filter_map(|x| x.ip.clone())
                .collect();
            suggest(ips, b);
        }
        ("whitelist", _) => {
            let names: Vec<String> = if args.has("add") {
                let players = server.players();
                let lists = server.lists();
                players
                    .into_iter()
                    .filter(|p| !lists.whitelist.iter().any(|w| w.uuid == p.uuid))
                    .map(|p| p.name)
                    .collect()
            } else {
                server
                    .lists()
                    .whitelist
                    .iter()
                    .map(|p| p.name.clone())
                    .collect()
            };
            suggest(names, b);
        }
        (_, "id") if cmd == "stopwatch" || args.prev() == "stopwatch" => {
            let ids: Vec<String> = server.cmd().stopwatches.keys().cloned().collect();
            suggest_resource(&ids, b);
        }
        ("place", "template") => suggest_resource(&templates(&*server), b),
        ("recipe", "recipe") => suggest_resource(&recipes(&*server), b),
        ("random", "sequence") => {
            let ids: Vec<String> = server.cmd().seq().sequences.keys().cloned().collect();
            suggest(ids, b);
        }
        ("schedule", _) if args.has("clear") => {
            let ids: Vec<String> = server
                .cmd()
                .scheduled
                .iter()
                .filter(|e| !e.id.starts_with('#'))
                .map(|e| e.id.clone())
                .collect();
            suggest_resource(&ids, b);
        }
        ("scoreboard", "objective") if args.has("enable") => {
            let targets = holder_names(&*server, source, args.arg("targets").unwrap_or("*"));
            let board = &server.cmd().scoreboard;
            let found: Vec<String> = board
                .objectives
                .values()
                .filter(|o| o.criteria == "trigger")
                .filter(|o| {
                    targets
                        .iter()
                        .any(|t| board.get(t, &o.name).is_none_or(|s| s.locked))
                })
                .map(|o| o.name.clone())
                .collect();
            suggest(found, b);
        }
        ("tag", "name") if args.has("remove") => {
            let targets = resolve(&*server, source, args.arg("targets").unwrap_or(""), false);
            let mut tags = BTreeSet::new();
            for t in targets.unwrap_or_default() {
                tags.extend(server.cmd().tags_of(&t.uuid));
            }
            suggest(tags, b);
        }
        ("test", "tests") => {
            let (ids, _) = registry(&*server, "minecraft:test_instance");
            let contents = b.lower();
            let mut hits = Vec::new();
            crate::complete::filter_resources(ids.iter().map(String::as_str), &contents, |id| {
                hits.push(id.strip_prefix("minecraft:").unwrap_or(id).to_owned())
            });
            for h in hits {
                b.suggest(&h);
            }
        }
        ("tick", "rate") => suggest(["20"], b),
        ("tick", "time") if args.has("sprint") => suggest(["60s", "1d", "3d"], b),
        ("tick", "time") => suggest(["1t", "1s"], b),
        ("time", "timemarker") => {
            let clock = asked_clock(args, server);
            let ids = clock.map(crate::clock::shown_markers).unwrap_or_default();
            suggest_resource(&ids, b);
        }
        ("time", "timeline") => {
            let clock = asked_clock(args, server);
            let ids = clock.map(crate::clock::timelines_of).unwrap_or_default();
            suggest_resource(&ids, b);
        }
        ("trigger", "objective") => {
            let Some(id) = source.player else {
                return true;
            };
            let Some(me) = server.entity(id) else {
                return true;
            };
            let holder = crate::util::holder_name(&me);
            let board = &server.cmd().scoreboard;
            let found: Vec<String> = board
                .objectives
                .values()
                .filter(|o| o.criteria == "trigger")
                .filter(|o| board.get(&holder, &o.name).is_some_and(|s| !s.locked))
                .map(|o| o.name.clone())
                .collect();
            suggest(found, b);
        }
        _ => return false,
    }
    true
}

/// Structure templates the place template command can use.
pub fn templates(server: &dyn Server) -> Vec<String> {
    let mut out = BTreeSet::new();
    if let Some(dir) = server.world_dir() {
        let generated = dir.join("generated");
        if let Ok(rd) = std::fs::read_dir(&generated) {
            for ns in rd.flatten() {
                let ns_name = ns.file_name().to_string_lossy().into_owned();
                let root = ns.path().join("structure");
                let mut stack = vec![root.clone()];
                while let Some(d) = stack.pop() {
                    let Ok(rd) = std::fs::read_dir(&d) else {
                        continue;
                    };
                    for e in rd.flatten() {
                        let p = e.path();
                        if p.is_dir() {
                            stack.push(p);
                        } else if let Some(rel) = p
                            .strip_prefix(&root)
                            .ok()
                            .and_then(|r| r.to_str())
                            .and_then(|r| r.strip_suffix(".nbt"))
                        {
                            let rel = rel.replace('\\', "/");
                            if crate::reader::valid_identifier(&format!("{ns_name}:{rel}")) {
                                out.insert(format!("{ns_name}:{rel}"));
                            }
                        }
                    }
                }
            }
        }
    }
    out.extend(file_ids("structure", ".nbt"));
    if let Some(m) = server.cmd().library.ids.get("structure") {
        out.extend(m.iter().cloned());
    }
    out.into_iter().collect()
}

fn selector_tips(b: &mut Builder) {
    for (s, key) in [
        ("@p", "nearestPlayer"),
        ("@a", "allPlayers"),
        ("@r", "randomPlayer"),
        ("@s", "self"),
        ("@e", "allEntities"),
        ("@n", "nearestEntity"),
    ] {
        b.tip(s, tr_tip(&format!("argument.entity.selector.{key}")));
    }
}

fn option_keys(b: &mut Builder, trace: &Trace) {
    let lower = b.lower();
    for key in OPTIONS {
        if trace.usable(key) && key.starts_with(&lower) {
            b.tip(
                &format!("{key}="),
                tr_tip(&format!("argument.entity.options.{key}.description")),
            );
        }
    }
}

/// Suggestions for a name or selector that starts at the builder start.
pub fn fill_selector<'a>(b: &Builder<'a>, allow: bool, names: &[String]) -> Builder<'a> {
    let (cursor, trace) = crate::selector::trace(b.input, b.start, allow);
    let mut out = b.offset(cursor);
    match trace.state {
        SelState::NameOrSelector => {
            suggest(names, &mut out);
            if allow {
                selector_tips(&mut out);
            }
        }
        SelState::Name(start) => {
            let mut sub = out.offset(start);
            suggest(names, &mut sub);
            out.add(sub);
        }
        SelState::Selector => {
            let mut sub = out.offset(cursor.saturating_sub(1));
            selector_tips(&mut sub);
            out.add(sub);
        }
        SelState::OpenOptions => out.suggest("["),
        SelState::Key => option_keys(&mut out, &trace),
        SelState::NextOrClose => {
            out.suggest(",");
            out.suggest("]");
        }
        SelState::Value("sort") => suggest(SORTS.map(|(name, _)| name), &mut out),
        SelState::Value("gamemode") => suggest_modes(&mut out, trace.modes),
        SelState::Value("type") => suggest_kinds(&mut out, &trace),
        SelState::Value(_) | SelState::Nothing => {}
    }
    out
}

fn suggest_modes(b: &mut Builder, given: Given) {
    let typed = b.lower();
    let (prefix, turned) = match typed.strip_prefix('!') {
        Some(rest) => (rest, true),
        None => (typed.as_str(), false),
    };
    let normal = !turned && given.fits(false);
    let inverted = (turned || prefix.is_empty()) && given.fits(true);
    for mode in GameMode::ALL.map(GameMode::name) {
        if !mode.starts_with(prefix) {
            continue;
        }
        if inverted {
            b.suggest(&format!("!{mode}"));
        }
        if normal {
            b.suggest(mode);
        }
    }
}

fn suggest_kinds(b: &mut Builder, trace: &Trace) {
    let names = magnetite_data::registries::ENTITY_TYPE.names;
    if trace.kinds.fits(true) {
        suggest_resource_prefixed(names, b, "!");
    }
    if trace.kinds.fits(false) {
        suggest_resource(names, b);
    }
    if trace.kinds.fits(true) {
        let mut tags = file_ids("tags/entity_type", ".json");
        tags.retain(|t| !trace.tags.contains(t));
        let tags: Vec<String> = tags.into_iter().collect();
        suggest_resource_prefixed(&tags, b, "#");
        suggest_resource_prefixed(&tags, b, "!#");
    }
}

/// Suggestions of a vanilla argument type.
pub fn by_type(server: &mut dyn Server, source: &Source, parser: &ArgumentParser, b: &mut Builder) {
    let allow = source.may_select();
    match parser {
        ArgumentParser::Entity { .. } | ArgumentParser::ScoreHolder { .. } => {
            let names = server.known_names(source);
            let out = fill_selector(b, allow, &names);
            b.add(out);
        }
        ArgumentParser::Time { .. } => {
            let rem = b.remaining();
            let n = rem
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_digit() || *c == '.' || *c == '-'))
                .map_or(rem.len(), |(i, _)| i);
            if n > 0 && rem[..n].parse::<f32>().is_ok() {
                let mut sub = b.offset(b.start + n);
                suggest(["d", "s", "t", ""], &mut sub);
                b.add(sub);
            }
        }
        ArgumentParser::ResourceOrTag(reg) => suggest_registry(&*server, reg, true, true, b),
        ArgumentParser::Resource(reg) | ArgumentParser::ResourceSelector(reg) => {
            suggest_registry(&*server, reg, false, true, b)
        }
        ArgumentParser::Coords { kind, .. } => coordinates(b, *kind == CoordKind::Vec3, false),
        ArgumentParser::Contextual { kind, .. } => {
            let reg = crate::argument::context_registry(*kind);
            // Slot sources offer the slot range names first.
            if *kind == ContextKind::SlotSource {
                let mut sub = b.offset(b.start);
                suggest(magnetite_entity::slot_source::slot_range_names(), &mut sub);
                b.add(sub);
            }
            suggest_registry(&*server, reg, false, true, b)
        }
        ArgumentParser::Plain(p) => plain(server, source, *p, b),
        _ => {}
    }
}

fn coordinates(b: &mut Builder, three: bool, int: bool) {
    let rem = b.remaining().to_owned();
    let local = rem.starts_with('^');
    let c = if local { "^" } else { "~" };
    let axes = if three { 3 } else { 2 };
    let valid = |s: &str| crate::argument::coords(&mut Reader::new(s, 0), axes, int).is_ok();
    let mut out = Vec::new();
    let mut fields: Vec<&str> = rem.split(' ').collect();
    // Java split drops trailing empty parts.
    while fields.len() > 1 && fields.last() == Some(&"") {
        fields.pop();
    }
    if rem.is_empty() {
        let full = if three {
            format!("{c} {c} {c}")
        } else {
            format!("{c} {c}")
        };
        if valid(&full) {
            out.push(c.to_owned());
            if three {
                out.push(format!("{c} {c}"));
            }
            out.push(full);
        }
    } else if fields.len() == 1 {
        let full = if three {
            format!("{} {c} {c}", fields[0])
        } else {
            format!("{} {c}", fields[0])
        };
        if valid(&full) {
            if three {
                out.push(format!("{} {c}", fields[0]));
            }
            out.push(full);
        }
    } else if fields.len() == 2 && three {
        let full = format!("{} {} {c}", fields[0], fields[1]);
        if valid(&full) {
            out.push(full);
        }
    }
    suggest(out, b);
}

// Signs that may stand at an empty place.
fn signs(b: &mut Builder, signs: &[(&str, bool)]) {
    if b.remaining().is_empty() {
        let fitting = signs.iter().filter(|(_, fits)| *fits);
        fitting.for_each(|(sign, _)| b.suggest(sign));
    }
}

// What may follow in a block argument.
fn suggest_block(server: &dyn Server, tags: bool, b: &mut Builder) {
    let mut r = Reader::new(b.input, b.start);
    let mut t = BlockText::default();
    let _ = crate::argument::read_block(&mut r, tags, &mut t);
    let mut sub = b.offset(r.pos);
    let blocks = match t.next {
        BlockNext::Name | BlockNext::Tag | BlockNext::Nothing => Vec::new(),
        _ => t.blocks(),
    };
    let data = |b: &&BlockInfo| magnetite_data::block_data::block_entity(b.default_state).is_some();
    let data = blocks.iter().any(data);
    let given = |key: &str| t.properties.iter().any(|(k, _)| k == key);
    let all = || blocks.iter().flat_map(|b| b.properties);
    match t.next {
        BlockNext::Name => suggest_registry(server, "minecraft:block", tags, true, &mut sub),
        BlockNext::Tag => suggest_registry(server, "minecraft:block", true, false, &mut sub),
        BlockNext::Open => {
            let props = all().next().is_some();
            signs(&mut sub, &[("[", props), ("{", data)]);
        }
        BlockNext::Key | BlockNext::KeyOrEnd => {
            signs(&mut sub, &[("]", t.next == BlockNext::KeyOrEnd)]);
            let typed = sub.lower();
            for (key, _) in all().filter(|(k, _)| k.starts_with(&typed) && !given(k)) {
                sub.suggest(&format!("{key}="));
            }
        }
        BlockNext::Equals => signs(&mut sub, &[("=", true)]),
        BlockNext::Value => {
            for (_, values) in all().filter(|(k, _)| *k == t.key) {
                values.iter().for_each(|v| sub.suggest(v));
            }
            if t.tag {
                if all().any(|(k, _)| !given(k)) {
                    sub.suggest(",");
                }
                sub.suggest("]");
            }
        }
        BlockNext::NextOrEnd => {
            signs(
                &mut sub,
                &[("]", true), (",", all().any(|(k, _)| !given(k)))],
            );
        }
        BlockNext::Data => signs(&mut sub, &[("{", data)]),
        BlockNext::Nothing => {}
    }
    b.add(sub);
}

// Suggests item components with a text behind them.
fn suggest_components(b: &mut Builder, behind: &str) {
    let all = &magnetite_data::registries::DATA_COMPONENT_TYPE.names;
    let mut found = Vec::new();
    filter_resources(all.iter().copied(), &b.lower(), |id| {
        let id = full_id_of(id);
        if crate::item_cmd::is_component(&id) {
            found.push(format!("{id}{behind}"));
        }
    });
    found.iter().for_each(|f| b.suggest(f));
}

// What may follow in an item argument.
fn suggest_item(server: &dyn Server, b: &mut Builder) {
    let mut r = Reader::new(b.input, b.start);
    let mut next = ItemNext::default();
    let _ = crate::item_cmd::read_item_steps(&mut r, &mut next);
    let mut sub = b.offset(r.pos);
    match next {
        ItemNext::Item => suggest_registry(server, "minecraft:item", false, true, &mut sub),
        ItemNext::Open => signs(&mut sub, &[("[", true)]),
        ItemNext::Entry => {
            sub.suggest("!");
            suggest_components(&mut sub, "=");
        }
        ItemNext::Removed => suggest_components(&mut sub, ""),
        ItemNext::Equals => signs(&mut sub, &[("=", true)]),
        ItemNext::NextOrEnd => signs(&mut sub, &[(",", true), ("]", true)]),
        ItemNext::Nothing => {}
    }
    b.add(sub);
}

// What may follow in an item predicate.
fn suggest_item_test(server: &dyn Server, b: &mut Builder) {
    let mut r = Reader::new(b.input, b.start);
    let mut offers = Offers::default();
    let _ = crate::item_pred::read_steps(&mut r, &mut offers);
    let mut sub = b.offset(offers.at.max(b.start));
    for offer in offers.list {
        match offer {
            Offer::Items => suggest_registry(server, "minecraft:item", false, true, &mut sub),
            Offer::Tags => suggest_resource(&registry(server, "minecraft:item").1, &mut sub),
            Offer::Sign(sign) => suggest([sign], &mut sub),
            Offer::Tests => {
                suggest_resource(&["minecraft:count"], &mut sub);
                suggest_resource(&SUB, &mut sub);
            }
            Offer::Components => {
                suggest_resource(&["minecraft:count"], &mut sub);
                suggest_components(&mut sub, "");
            }
        }
    }
    b.add(sub);
}

fn plain(server: &mut dyn Server, source: &Source, p: PlainParser, b: &mut Builder) {
    match p {
        PlainParser::Bool => {
            let lower = b.lower();
            for v in ["true", "false"] {
                if v.starts_with(&lower) {
                    b.suggest(v);
                }
            }
        }
        PlainParser::GameProfile => {
            let names = server.known_names(source);
            let out = fill_selector(b, source.may_select(), &names);
            b.add(out);
        }
        PlainParser::BlockPos => coordinates(b, true, true),
        PlainParser::ColumnPos => coordinates(b, false, true),
        PlainParser::Dimension => suggest_resource(&server.dimensions(), b),
        PlainParser::Team => {
            let teams: Vec<String> = server.cmd().scoreboard.teams.keys().cloned().collect();
            suggest(teams, b);
        }
        PlainParser::Objective => {
            let names: Vec<String> = server.cmd().scoreboard.objectives.keys().cloned().collect();
            suggest(names, b);
        }
        PlainParser::ObjectiveCriteria => suggest(crate::score::custom_criteria(), b),
        PlainParser::Operation => suggest(OPERATIONS, b),
        PlainParser::ScoreboardSlot => suggest(display_slots(), b),
        PlainParser::TeamColor => suggest(TEAM_COLORS, b),
        PlainParser::HexColor => suggest(["F00", "FF0000"], b),
        PlainParser::EntityAnchor => suggest(["feet", "eyes"], b),
        PlainParser::Gamemode => suggest(GameMode::ALL.map(GameMode::name), b),
        PlainParser::TemplateMirror => suggest(MIRRORS, b),
        PlainParser::TemplateRotation => suggest(TURNS, b),
        PlainParser::Heightmap => suggest(HEIGHTMAPS, b),
        PlainParser::SwingAnimation => suggest(SWINGS, b),
        PlainParser::ItemSlot => suggest(slot_names(true), b),
        PlainParser::ItemSlots => suggest(slot_names(false), b),
        PlainParser::Particle => {
            suggest_registry(&*server, "minecraft:particle_type", false, true, b)
        }
        PlainParser::BlockState => suggest_block(&*server, false, b),
        PlainParser::BlockPredicate => suggest_block(&*server, true, b),
        PlainParser::ItemStack => suggest_item(&*server, b),
        PlainParser::ItemPredicate => suggest_item_test(&*server, b),
        PlainParser::Dialog => suggest_registry(&*server, "minecraft:dialog", false, true, b),
        PlainParser::Feature => {
            suggest_registry(&*server, "minecraft:worldgen/feature", false, true, b)
        }
        _ => {}
    }
}

/// Suggestions of a custom provider other than asking the server.
pub fn named(server: &dyn Server, provider: &CustomSuggestion, b: &mut Builder) {
    match provider {
        CustomSuggestion::AvailableSounds => {
            suggest_registry(server, "minecraft:sound_event", false, true, b)
        }
        CustomSuggestion::Literal(words) => suggest(words.iter().map(String::as_str), b),
        CustomSuggestion::SummonableEntities => {
            let contents = b.lower();
            let mut hits = Vec::new();
            let ids = magnetite_data::registries::ENTITY_TYPE
                .names
                .iter()
                .copied()
                .filter(|n| !matches!(*n, "minecraft:player" | "minecraft:fishing_bobber"));
            crate::complete::filter_resources(ids, &contents, |id| hits.push(id));
            for id in hits {
                let key = format!("entity.{}", id.replace(':', "."));
                b.tip(id, tr_tip(&key));
            }
        }
        _ => {}
    }
}
