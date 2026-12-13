use crate::complete::{
    Builder, GAME_MODES, HEIGHTMAPS, OPERATIONS, SELECTOR_OPTIONS, SelState, TEAM_COLORS,
    display_slots, selector_state, slot_names, suggest, suggest_resource,
    suggest_resource_prefixed, tr_tip,
};
use crate::selector::{Selector, Source, Target};
use crate::server::Server;
use magnetite_data::files;
use magnetite_protocol::types::command::{
    ArgumentParser, ContextKind, CoordKind, CustomSuggestion, PlainParser,
};
use std::collections::BTreeSet;

/// Element ids and tag ids of a registry, data packs included, both as full ids.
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

// Vanilla recipes the recipe command may give, special ones left out like isSpecial.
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

/// Registry elements and tags like SharedSuggestionProvider.suggestRegistryElements.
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

// Entities an entity argument picks, none when it does not resolve.
fn resolve(server: &dyn Server, source: &Source, text: &str, players: bool) -> Option<Vec<Target>> {
    let sel = Selector::parse(text).ok()?;
    if text.starts_with('@') && source.level < 2 {
        return None;
    }
    let dim = server.current_dimension();
    let all = crate::dispatch::candidates(server, &sel, players, &dim);
    let found = sel.resolve_with(source, &all, 1, server);
    (!found.is_empty()).then_some(found)
}

// Score holder names of an argument, the wildcard meaning every tracked name.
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

fn player_names(server: &dyn Server) -> Vec<String> {
    server.players().into_iter().map(|p| p.name).collect()
}

/// Suggestions of a node that asks the server like vanilla. False when no provider is known.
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
        let names = player_names(&*server);
        let out = fill_selector(&*server, b, source.level >= 2, &names, true);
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
            let ids: Vec<String> = crate::clock::markers()
                .into_iter()
                .map(|(k, _)| k)
                .collect();
            suggest_resource(&ids, b);
        }
        ("time", "timeline") => {
            let clock =
                crate::complete::full_id_of(args.arg("clock").unwrap_or("minecraft:overworld"));
            let ids: Vec<String> = crate::clock::timelines()
                .into_iter()
                .map(|(k, _)| k)
                .filter(|k| {
                    let name = k.strip_prefix("minecraft:").unwrap_or(k);
                    files::data_json(&format!("timeline/{name}.json"))
                        .and_then(|v| v.get("clock")?.as_str().map(str::to_owned))
                        .is_none_or(|c| c == clock)
                })
                .collect();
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

/// Structure templates the place template command can use, like listTemplates.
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
                            if crate::complete::valid_identifier(&format!("{ns_name}:{rel}")) {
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

// Option keys that may be given only once.
const ONCE: &[&str] = &[
    "distance",
    "level",
    "x",
    "y",
    "z",
    "dx",
    "dy",
    "dz",
    "x_rotation",
    "y_rotation",
    "limit",
    "sort",
    "scores",
    "advancements",
];

fn option_keys(b: &mut Builder, used: &[String], is_self: bool) {
    let lower = b.lower();
    for key in SELECTOR_OPTIONS {
        if ONCE.contains(key) && used.iter().any(|u| u == key) {
            continue;
        }
        if is_self && matches!(*key, "limit" | "sort") {
            continue;
        }
        if key.starts_with(&lower) {
            b.tip(
                &format!("{key}="),
                tr_tip(&format!("argument.entity.options.{key}.description")),
            );
        }
    }
}

/// EntitySelectorParser.fillSuggestions over an argument that starts at the builder start.
pub fn fill_selector<'a>(
    server: &dyn Server,
    b: &Builder<'a>,
    allow: bool,
    names: &[String],
    _holders: bool,
) -> Builder<'a> {
    let (cursor, state, used) = selector_state(b.input, b.start, allow);
    let is_self = b.input[b.start..].starts_with("@s");
    let mut out = b.offset(cursor);
    match state {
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
        SelState::KeyOrClose => {
            out.suggest("]");
            option_keys(&mut out, &used, is_self);
        }
        SelState::Key => option_keys(&mut out, &used, is_self),
        SelState::NextOrClose => {
            out.suggest(",");
            out.suggest("]");
        }
        SelState::Value(key) => match key.as_str() {
            "sort" => suggest(["nearest", "furthest", "random", "arbitrary"], &mut out),
            "gamemode" => {
                let mut prefix = out.lower();
                let (mut normal, mut inverted) = (true, true);
                if let Some(rest) = prefix.strip_prefix('!') {
                    normal = false;
                    prefix = rest.to_owned();
                } else if !prefix.is_empty() {
                    inverted = false;
                }
                for m in GAME_MODES {
                    if m.starts_with(&prefix) {
                        if inverted {
                            out.suggest(&format!("!{m}"));
                        }
                        if normal {
                            out.suggest(m);
                        }
                    }
                }
            }
            "type" => {
                let (ids, tags) = registry(server, "minecraft:entity_type");
                suggest_resource_prefixed(&ids, &mut out, "!");
                suggest_resource(&ids, &mut out);
                suggest_resource_prefixed(&tags, &mut out, "#");
                suggest_resource_prefixed(&tags, &mut out, "!#");
            }
            _ => {}
        },
        SelState::Nothing => {}
    }
    out
}

/// Suggestions of a vanilla argument type, like its listSuggestions on the server.
pub fn by_type(server: &mut dyn Server, source: &Source, parser: &ArgumentParser, b: &mut Builder) {
    let allow = source.level >= 2;
    match parser {
        ArgumentParser::Entity { .. } | ArgumentParser::ScoreHolder { .. } => {
            let names = player_names(&*server);
            let out = fill_selector(&*server, b, allow, &names, false);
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
            let reg = match kind {
                ContextKind::LootTable => "minecraft:loot_table",
                ContextKind::LootPredicate => "minecraft:predicate",
                ContextKind::LootModifier => "minecraft:item_modifier",
                ContextKind::ContextFloatProvider => "minecraft:context_float_provider",
                ContextKind::ContextIntProvider => "minecraft:context_int_provider",
                ContextKind::SlotSource => "minecraft:slot_source",
            };
            // Slot sources offer the slot range names first, like SlotSourceArgument.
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
    let valid = |s: &str| crate::complete::coords_valid(s, if three { 3 } else { 2 }, int);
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
            let names = player_names(&*server);
            let out = fill_selector(&*server, b, source.level >= 2, &names, false);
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
        PlainParser::Gamemode => suggest(GAME_MODES, b),
        PlainParser::TemplateMirror => suggest(["none", "left_right", "front_back"], b),
        PlainParser::TemplateRotation => {
            suggest(["none", "clockwise_90", "180", "counterclockwise_90"], b)
        }
        PlainParser::Heightmap => suggest(HEIGHTMAPS, b),
        PlainParser::SwingAnimation => suggest(["none", "whack", "stab"], b),
        PlainParser::ItemSlot => suggest(slot_names(true), b),
        PlainParser::ItemSlots => suggest(slot_names(false), b),
        PlainParser::Particle => {
            suggest_registry(&*server, "minecraft:particle_type", false, true, b)
        }
        PlainParser::BlockState | PlainParser::BlockPredicate
            if !b.remaining().contains(['[', '{']) =>
        {
            let tags = p == PlainParser::BlockPredicate;
            suggest_registry(&*server, "minecraft:block", tags, true, b);
        }
        PlainParser::ItemStack | PlainParser::ItemPredicate
            if !b.remaining().contains(['[', '{']) =>
        {
            let tags = p == PlainParser::ItemPredicate;
            suggest_registry(&*server, "minecraft:item", tags, true, b);
        }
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
