// Server wide settings that reach players while they connect.

use crate::Config;
use crate::fetch_profile::Asked;
use crate::game::Game;
use crate::host::right;
use crate::world_events::QueryHook;
use magnetite_command::events::difficulty_change;
use magnetite_command::server::changed;
use magnetite_command::{Difficulty, GameMode, ModeChange};
use magnetite_net::{Link, Net};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{PlayerInfoEntry, PlayerInfoUpdate, info_action};
use magnetite_protocol::packets::{ServerLinkEntry, ServerLinkKind};
use magnetite_text::Component;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Known link type of a bug report.
pub(crate) const BUG_REPORT: i32 = 0;

/// Remote access and pause state of a running server.
#[derive(Default)]
pub(crate) struct Admin {
    /// Commands from RCON clients.
    pub rcon: crate::remote::RconQueue,
    /// The JSON-RPC management server.
    pub management: Option<crate::management::Management>,
    /// Replies of the RCON command that runs now.
    pub capture: Option<String>,
    /// Profiles somebody waits for.
    pub asked: Vec<Asked>,
    /// Ticks the server has been empty.
    pub empty_ticks: i32,
    /// Set while a plugin keeps an empty server running.
    pub keep_awake: bool,
    /// Tab completion requests of the console.
    pub completions: crate::console::CompletionQueue,
    /// Debug subscriptions each player asked for as bits.
    pub debug: std::collections::HashMap<i32, u32>,
    /// Chunk debug values subscribed operators got.
    pub chunk_values: debug_values::ChunkValues,
    /// The running command comes from the game mode switcher.
    pub switching: bool,
    /// Subscriptions any operator wants.
    pub debug_bits: u32,
    /// Block, entity and point of interest debug values subscribed operators got.
    pub tracking: debug_tracking::Tracking,
}

impl Admin {
    /// True when an operator subscribed to this debug subscription id.
    pub(crate) fn debug_wanted(&self, id: i32) -> bool {
        self.debug_bits & debug_tracking::bit(id) != 0
    }
}

/// Hands the connection settings of the config to the network layer.
pub(crate) fn apply_net(net: &Net, config: &Config) -> anyhow::Result<()> {
    net.live.log_ips.store(config.log_ips, Ordering::Relaxed);
    net.live.set_pack(config.resource_pack.clone());
    net.live.set_links(server_links(&config.bug_report_link));
    if config.enable_code_of_conduct {
        net.live.set_codes_of_conduct(read_codes_of_conduct(
            &config.server_dir.join("codeofconduct"),
        )?);
    }
    Ok(())
}

/// Starts query, RCON and the management server when server.properties turns them on.
pub(crate) fn start_remote(
    game: &mut Game,
    runtime: &tokio::runtime::Runtime,
) -> anyhow::Result<()> {
    let r = game.config.remote.clone();
    if r.enable_query {
        tracing::info!("Starting GS4 status listener");
        let info = crate::remote::QueryInfo {
            net: game.net.clone(),
            level_name: game.config.level_name.clone(),
            server_port: game.net.config.bind.port(),
            max_players: game.config.max_players,
            software: game.host.software.clone(),
            hook: Some(Arc::new(QueryHook(game.host.clone()))),
        };
        runtime.block_on(crate::remote::start_query(&r.server_ip, r.query_port, info));
    }
    if r.enable_rcon {
        tracing::info!("Starting remote control listener");
        runtime.block_on(crate::remote::start_rcon(
            &r.server_ip,
            r.rcon_port,
            &r.rcon_password,
            game.admin.rcon.clone(),
        ));
    }
    game.admin.management = crate::management::Management::start(&game.config, &game.net, runtime)?;
    Ok(())
}

/// Data packs a new world starts with. None keeps every pack.
pub(crate) fn initial_packs(
    available: &[String],
    enabled: &[String],
    disabled: &[String],
) -> Option<Vec<String>> {
    let builtin = |p: &String| p.is_empty() || p == "vanilla";
    let disabled: Vec<&String> = disabled.iter().filter(|p| !builtin(p)).collect();
    let listed: Vec<&String> = enabled.iter().filter(|p| !builtin(p)).collect();
    if disabled.is_empty() && listed.is_empty() {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for p in listed {
        if available.contains(p) {
            out.push(p.clone());
        } else {
            tracing::warn!("Missing data pack {p}");
        }
    }
    for p in available {
        if !out.contains(p) && !disabled.contains(&p) {
            tracing::info!("Found new data pack {p}, loading it automatically");
            out.push(p.clone());
        }
    }
    Some(out)
}

/// The links of server.properties.
pub(crate) fn server_links(bug_report_link: &str) -> Vec<ServerLinkEntry> {
    if bug_report_link.is_empty() {
        return Vec::new();
    }
    match untrusted_link(bug_report_link) {
        Ok(url) => vec![ServerLinkEntry {
            kind: ServerLinkKind::Known(BUG_REPORT),
            url,
        }],
        Err(e) => {
            tracing::warn!("Failed to parse bug link {bug_report_link}: {e}");
            Vec::new()
        }
    }
}

/// Checks a link.
pub(crate) fn untrusted_link(link: &str) -> Result<String, String> {
    if link.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("Illegal character in URI: {link}"));
    }
    let Some((scheme, _)) = link.split_once(':') else {
        return Err(format!("Missing protocol in URI: {link}"));
    };
    let valid = scheme
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !valid {
        return Err(format!("Missing protocol in URI: {link}"));
    }
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => Ok(link.to_owned()),
        _ => Err(format!("Unsupported protocol in URI: {link}")),
    }
}

/// Reads codeofconduct texts by lowercase language.
pub(crate) fn read_codes_of_conduct(dir: &Path) -> anyhow::Result<HashMap<String, String>> {
    if !dir.is_dir() {
        anyhow::bail!("Code of Conduct folder does not exist: {}", dir.display());
    }
    let root = dir.canonicalize()?;
    let mut out = HashMap::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(language) = name.strip_suffix(".txt") else {
            continue;
        };
        // A link out of the folder is refused.
        if path.canonicalize()?.parent() != Some(root.as_path()) {
            anyhow::bail!(
                "Failed to read Code of Conduct file \"{name}\" because it links to a file outside the allowed directory"
            );
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| anyhow::anyhow!("Failed to read Code of Conduct file {name}: {e}"))?;
        let lines: Vec<&str> = text.lines().collect();
        out.insert(language.to_lowercase(), strip_color(&lines.join("\n")));
    }
    Ok(out)
}

/// Removes legacy formatting codes.
pub(crate) fn strip_color(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\u{a7}' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// The login refusal of a ban.
pub(crate) fn ban_reason(b: &magnetite_command::lists::Ban, ip: bool) -> Component {
    let kind = if ip { "banned_ip" } else { "banned" };
    let reason = Component::translate(
        format!("multiplayer.disconnect.{kind}.reason"),
        vec![Component::text(&b.reason)],
    );
    match b.expires {
        // Vanilla writes the end as yyyy-MM-dd at HH:mm:ss z.
        Some(ms) => {
            let ((y, m, d), (h, min, s), _) = magnetite_command::lists::utc_parts(ms);
            let at = format!("{y:04}-{m:02}-{d:02} at {h:02}:{min:02}:{s:02} UTC");
            reason.append(Component::translate(
                format!("multiplayer.disconnect.{kind}.expiration"),
                vec![Component::text(at)],
            ))
        }
        None => reason,
    }
}

/// Skin part bit of the hat layer.
const HAT: u8 = 0x40;

/// Whether a player shows the hat layer.
pub(crate) fn shows_hat(e: &crate::game::GameEntity) -> bool {
    use magnetite_data::entity_data::avatar::DATA_PLAYER_MODE_CUSTOMISATION;
    use magnetite_protocol::types::MetaValue;
    match e.meta.get(DATA_PLAYER_MODE_CUSTOMISATION.index) {
        Some(MetaValue::Byte(b)) => *b as u8 & HAT != 0,
        _ => true,
    }
}

/// Puts skin parts and main hand of client settings into player metadata. True if the hat changed.
pub(crate) fn apply_client_options(
    e: &mut crate::game::GameEntity,
    skin_parts: u8,
    main_hand: i32,
) -> bool {
    use magnetite_data::entity_data::avatar::{
        DATA_PLAYER_MAIN_HAND, DATA_PLAYER_MODE_CUSTOMISATION,
    };
    use magnetite_protocol::types::MetaValue;
    let had_hat = shows_hat(e);
    crate::survival::set_meta(
        e,
        DATA_PLAYER_MODE_CUSTOMISATION.index,
        MetaValue::Byte(skin_parts as i8),
    );
    // Arms wrap.
    crate::survival::set_meta(
        e,
        DATA_PLAYER_MAIN_HAND.index,
        MetaValue::HumanoidArm(main_hand.rem_euclid(2)),
    );
    had_hat != shows_hat(e)
}

/// Client settings sent in play.
pub(crate) fn client_information(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>, body: &[u8]) {
    use magnetite_protocol::packets::config::ClientInformation;
    let Ok(info) = magnetite_protocol::decode_exact::<ClientInformation>(body) else {
        return;
    };
    if !apply_client_options(ctx.player, info.skin_parts, info.main_hand) {
        return;
    }
    ctx.shared.commands.push((ctx.id, "\u{1}tab".to_owned()));
}

/// Difficulty change from the client menu.
pub(crate) fn difficulty_packet(
    ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>,
    id: i32,
    body: &[u8],
) {
    use magnetite_data::packets::play::serverbound as sb;
    use magnetite_protocol::packets::play::{ChangeDifficultyIn, LockDifficulty};
    let line = if id == sb::CHANGE_DIFFICULTY {
        let Ok(p) = magnetite_protocol::decode_exact::<ChangeDifficultyIn>(body) else {
            return;
        };
        format!("\u{1}difficulty {}", p.difficulty)
    } else {
        let Ok(p) = magnetite_protocol::decode_exact::<LockDifficulty>(body) else {
            return;
        };
        format!("\u{1}lock_difficulty {}", p.locked)
    };
    ctx.shared.commands.push((ctx.id, line));
}

/// Debug subscriptions the client asks for. Only operators get their values.
pub(crate) fn debug_packet(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>, body: &[u8]) {
    use magnetite_protocol::packets::play::DebugSubscriptionRequest;
    let Ok(p) = magnetite_protocol::decode_exact::<DebugSubscriptionRequest>(body) else {
        return;
    };
    let known = magnetite_data::registries::DEBUG_SUBSCRIPTION.len() as i32;
    let ids = p.subscriptions.iter().map(|v| v.0).filter(|&i| i < known);
    let bits = ids.fold(0, |b, i| b | debug_tracking::bit(i));
    ctx.shared
        .commands
        .push((ctx.id, format!("\u{1}debug {bits}")));
}

/// A click on a custom action of a text or dialog. Vanilla only logs it.
pub(crate) fn custom_click_packet(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>, body: &[u8]) {
    use magnetite_protocol::packets::play::CustomClickActionPlay;
    let Ok(p) = magnetite_protocol::decode_exact::<CustomClickActionPlay>(body) else {
        return;
    };
    tracing::debug!(
        "Received custom click action {} with payload {:?} from {}",
        p.id,
        p.payload.0,
        ctx.id
    );
    custom_click(ctx.id, &p.id, p.payload.0.as_ref());
}

/// Tells plugins that a player clicked a custom action.
pub(crate) fn custom_click(player: i32, id: &str, payload: Option<&magnetite_nbt::Tag>) {
    crate::plugin_events::fire(magnetite_jvm::events::CUSTOM_CLICK, |w| {
        write_click(w.int(player), id, payload);
    });
}

/// Writes a custom action and what the client sent along.
pub(crate) fn write_click(
    w: &mut magnetite_jvm::wire::WireWriter,
    id: &str,
    payload: Option<&magnetite_nbt::Tag>,
) {
    w.str(id);
    match payload {
        Some(tag) => {
            let mut nbt = Vec::new();
            magnetite_nbt::write_network(&mut nbt, Some(tag));
            w.int(1).str(&tag.to_string()).bytes(&nbt);
        }
        None => {
            w.int(0);
        }
    }
}

/// A resource pack answer in play. A refused required pack closed it.
pub(crate) fn pack_status_packet(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>, body: &[u8]) {
    use magnetite_protocol::packets::play::ResourcePackPlay;
    let Ok(p) = magnetite_protocol::decode_exact::<ResourcePackPlay>(body) else {
        return;
    };
    let (hi, lo) = p.id.as_u64_pair();
    crate::plugin_events::fire(magnetite_jvm::events::RESOURCE_PACK_STATUS, |w| {
        w.int(ctx.id).long(hi as i64).long(lo as i64).int(p.action);
    });
}

/// An RCON command Java runs on this thread.
struct RconRun {
    peer: String,
    said: String,
    queued: Vec<(usize, String)>,
}

thread_local! {
    static RCON: std::cell::RefCell<Option<RconRun>> = const { std::cell::RefCell::new(None) };
}

/// What Java did for an RCON command.
pub(crate) struct RconSaid {
    pub handled: bool,
    pub said: String,
    pub queued: Vec<(usize, String)>,
}

impl RconSaid {
    /// The reply.
    pub(crate) fn reply(&self, mut vanilla: impl FnMut(&str) -> String) -> String {
        let mut out = String::new();
        let mut at = 0;
        for (pos, line) in &self.queued {
            let mut pos = (*pos).clamp(at, self.said.len());
            while !self.said.is_char_boundary(pos) {
                pos += 1;
            }
            out.push_str(&self.said[at..pos]);
            at = pos;
            out.push_str(&vanilla(line));
        }
        out.push_str(&self.said[at..]);
        out
    }
}

/// Runs a Java console call as an RCON command.
pub(crate) fn with_rcon(peer: std::net::SocketAddr, run: impl FnOnce() -> bool) -> RconSaid {
    let peer = format!("{}:{}", peer.ip(), peer.port());
    RCON.with(|r| {
        *r.borrow_mut() = Some(RconRun {
            peer,
            said: String::new(),
            queued: Vec::new(),
        })
    });
    let handled = run();
    let run = RCON.with(|r| r.borrow_mut().take());
    let (said, queued) = run.map_or_else(Default::default, |r| (r.said, r.queued));
    RconSaid {
        handled,
        said,
        queued,
    }
}

/// Keeps a vanilla command a plugin ran as the console.
pub(crate) fn rcon_defer(line: &str) -> bool {
    RCON.with(|c| match &mut *c.borrow_mut() {
        Some(run) => {
            run.queued.push((run.said.len(), line.to_owned()));
            true
        }
        None => false,
    })
}

/// Host call sub operations of the remote console.
pub(crate) mod rcon_op {
    /// Whether an RCON command runs on this thread.
    pub const STATE: i32 = 0;
    /// Appends text to the output of the running RCON command.
    pub const OUTPUT: i32 = 1;
}

/// The remote console host call. Fails with minus two when no RCON command runs.
pub(crate) fn remote_console_op(
    r: &mut magnetite_jvm::wire::WireReader<'_>,
    w: &mut magnetite_jvm::wire::WireWriter,
) -> Result<(), i32> {
    match r.int().ok_or(-1)? {
        rcon_op::STATE => RCON.with(|c| match &*c.borrow() {
            Some(run) => {
                w.int(1).str(&run.peer);
            }
            None => {
                w.int(0);
            }
        }),
        rcon_op::OUTPUT => {
            let text = r.str().ok_or(-1)?;
            RCON.with(|c| match &mut *c.borrow_mut() {
                Some(run) => {
                    run.said.push_str(text);
                    Ok(())
                }
                None => Err(-2),
            })?;
        }
        _ => return Err(-1),
    }
    Ok(())
}

/// The tick time sample of vanilla TpsDebugDimensions.
pub(crate) fn tick_sample(
    full: std::time::Duration,
    tick: std::time::Duration,
    idle: std::time::Duration,
) -> [i64; 4] {
    let ns = |d: std::time::Duration| d.as_nanos().min(i64::MAX as u128) as i64;
    let tasks = ns(full)
        .saturating_sub(ns(tick))
        .saturating_sub(ns(idle))
        .max(0);
    [ns(full), ns(tick), tasks, ns(idle)]
}

/// Ticks an entity may float before the flying kick.
fn max_flying_ticks(gravity: f64) -> i32 {
    if gravity < 9.999_999_747_378_752e-6 {
        return i32::MAX;
    }
    (80.0 * (0.08 / gravity).max(1.0)).ceil() as i32
}

/// The flying kick state of one player.
#[derive(Default)]
pub(crate) struct FlyCheck {
    /// Position at the last check.
    last: Option<[f64; 3]>,
    /// The client floats with nothing around.
    floating: bool,
    /// Ticks spent floating.
    ticks: i32,
    /// The vehicle the player drives floated after its last move.
    vehicle_floating: bool,
    /// The driven vehicle ended its last move on something.
    vehicle_rests: bool,
    /// Ticks spent floating a vehicle.
    vehicle_ticks: i32,
}

fn kick_flying(link: &Link, cause: &str) {
    let reason = Component::translate("multiplayer.disconnect.flying", vec![]);
    crate::logins::kick(link.entity_id(), link, reason, cause);
}

/// Counts floating ticks and kicks after too many.
pub(crate) fn fly_tick(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>) {
    use magnetite_data::entity_data::living_entity::{DATA_LIVING_ENTITY_FLAGS, SLEEPING_POS_ID};
    use magnetite_protocol::types::MetaValue;
    let allow_flight = ctx.shared.world.allow_flight;
    let e = &*ctx.player;
    let pos = e.pos.to_array();
    let Some(p) = e.player() else {
        return;
    };
    let moved = p.flying.last.map(|l| (l != pos, l[1]));
    // Each move decides again whether the client floats.
    let floating = match moved {
        Some((true, last_y)) => {
            let mayfly =
                p.host.flags.load(Ordering::Relaxed) & crate::host::flag::ALLOW_FLIGHT != 0;
            let gliding = matches!(e.meta.get(0), Some(MetaValue::Byte(b)) if *b as u8 & 0x80 != 0);
            let spinning = matches!(
                e.meta.get(DATA_LIVING_ENTITY_FLAGS.index),
                Some(MetaValue::Byte(b)) if *b & 0x04 != 0
            );
            pos[1] - last_y >= -0.03125
                && !allow_flight
                && !mayfly
                && !gliding
                && !spinning
                && !crate::survival::is_spectator(e)
                && !crate::survival::effects::has_effect(e, "levitation")
                && no_blocks_around(ctx.lease, pos)
        }
        Some((false, _)) => p.flying.floating,
        None => false,
    };
    let sleeping = matches!(
        e.meta.get(SLEEPING_POS_ID.index),
        Some(MetaValue::OptionalBlockPos(Some(_)))
    );
    let counts = floating && !sleeping && e.vehicle.is_none() && !crate::survival::is_dead(e);
    let limit = max_flying_ticks(e.gravity());
    let driven = driven_vehicle(ctx);
    let Some(p) = ctx.player.player_mut() else {
        return;
    };
    p.flying.last = Some(pos);
    p.flying.floating = floating;
    if counts {
        p.flying.ticks += 1;
        if p.flying.ticks > limit {
            tracing::warn!("{} was kicked for floating too long!", p.link.profile.name);
            kick_flying(&p.link, "FLYING_PLAYER");
            return;
        }
    } else {
        p.flying.floating = false;
        p.flying.ticks = 0;
    }
    // A vehicle the player drives has its own count.
    let f = &mut p.flying;
    match driven {
        Some(gravity) if f.vehicle_floating => {
            f.vehicle_ticks += 1;
            if f.vehicle_ticks > max_flying_ticks(gravity) {
                tracing::warn!(
                    "{} was kicked for floating a vehicle too long!",
                    p.link.profile.name
                );
                kick_flying(&p.link, "FLYING_VEHICLE");
            }
        }
        Some(_) => {
            f.vehicle_floating = false;
            f.vehicle_ticks = 0;
        }
        None => {
            f.vehicle_floating = false;
            f.vehicle_rests = false;
            f.vehicle_ticks = 0;
        }
    }
}

// Gravity of the root vehicle when the player drives it.
fn driven_vehicle(ctx: &crate::packets::PlayerCtx<'_, '_, '_>) -> Option<f64> {
    let mut id = ctx.player.vehicle?;
    let mut seen = 0;
    loop {
        let s = ctx.shared.entities.published(id)?.read();
        if !ctx
            .lease
            .covers(magnetite_world::ChunkPos::new(s.chunk_x, s.chunk_z))
        {
            return None;
        }
        // Safe because the lease covers the chunk the entity is listed in and nothing writes it now.
        let v = unsafe { ctx.shared.entities.get_shared(id) }?;
        seen += 1;
        match v.vehicle {
            Some(up) if seen < 8 => id = up,
            Some(_) => return None,
            None => {
                let held = crate::mounts::held_items(ctx.player);
                let drives = v.passengers.first() == Some(&ctx.id)
                    && (v.boat_driven() || v.steered_by_rider(&held));
                return drives.then(|| v.gravity());
            }
        }
    }
}

/// Decides whether a driven vehicle floats after an accepted move.
pub(crate) fn vehicle_moved(
    ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>,
    vehicle: &crate::game::GameEntity,
    dy: f64,
    landed: bool,
) {
    let allow_flight = ctx.shared.world.allow_flight;
    let b = vehicle.bbox();
    let grow = 0.0625;
    let clear = no_blocks_in(
        ctx.lease,
        [b.min.x - grow, b.min.y - grow - 0.55, b.min.z - grow],
        [b.max.x + grow, b.max.y + grow, b.max.z + grow],
    );
    let Some(p) = ctx.player.player_mut() else {
        return;
    };
    let f = &mut p.flying;
    f.vehicle_floating = dy >= -0.03125
        && !f.vehicle_rests
        && !allow_flight
        && vehicle.kind.name != "minecraft:happy_ghast"
        && !vehicle.no_gravity
        && clear;
    f.vehicle_rests = landed;
}

// Only air in the player box grown by a sixteenth and reaching below the feet.
fn no_blocks_around(lease: &magnetite_lattice::TileLease<'_>, pos: [f64; 3]) -> bool {
    let (half, height, grow) = (0.3, 1.8, 0.0625);
    no_blocks_in(
        lease,
        [
            pos[0] - half - grow,
            pos[1] - grow - 0.55,
            pos[2] - half - grow,
        ],
        [
            pos[0] + half + grow,
            pos[1] + height + grow,
            pos[2] + half + grow,
        ],
    )
}

// Only air in a box. Chunks outside the lease count as solid so nobody is kicked by mistake.
fn no_blocks_in(lease: &magnetite_lattice::TileLease<'_>, lo: [f64; 3], hi: [f64; 3]) -> bool {
    for x in lo[0].floor() as i32..=hi[0].floor() as i32 {
        for z in lo[2].floor() as i32..=hi[2].floor() as i32 {
            let cp = magnetite_world::ChunkPos::new(x >> 4, z >> 4);
            let Ok(Some(chunk)) = lease.chunk(cp) else {
                return false;
            };
            for y in lo[1].floor() as i32..=hi[1].floor() as i32 {
                let state = chunk.block((x & 15) as usize, y, (z & 15) as usize);
                if !magnetite_world::is_air(state) {
                    return false;
                }
            }
        }
    }
    true
}

impl Game {
    /// Runs an internal line a packet queued for the main window.
    pub(crate) fn admin_line(&mut self, id: i32, line: &str) -> bool {
        let (kind, arg) = line.split_once(' ').unwrap_or((line, ""));
        match kind {
            "difficulty" | "lock_difficulty" => {
                let Some(v) = self.views.get(&id) else {
                    return true;
                };
                let name = v.link.profile.name.clone();
                let op = self.lists.lock().level(v.link.uuid()) >= 2;
                if kind == "lock_difficulty" {
                    if op {
                        self.set_difficulty_locked(arg == "true");
                    }
                    return true;
                }
                let d = Difficulty::ALL[arg.parse::<usize>().unwrap_or(0) % 4];
                if op {
                    self.set_difficulty(d, false, Some(id));
                } else {
                    tracing::warn!(
                        "Player {name} tried to change difficulty to {} without required permissions",
                        d.name()
                    );
                }
                true
            }
            "gamemode" => {
                let Some(v) = self.views.get(&id) else {
                    return true;
                };
                let op = self.lists.lock().level(v.link.uuid()) >= 2;
                if !op && !self.has_right(id, right::GAME_MODE, false) {
                    let name = &v.link.profile.name;
                    tracing::warn!(
                        "Player {name} tried to change game mode to {arg} without required permissions"
                    );
                    return true;
                }
                self.admin.switching = true;
                self.run_command(Some(id), line);
                self.admin.switching = false;
                true
            }
            "debug" => {
                match arg.trim().parse() {
                    Ok(bits) if bits != 0 => self.admin.debug.insert(id, bits),
                    _ => self.admin.debug.remove(&id),
                };
                true
            }
            "tab" => {
                self.host.tab_dirty.lock().push(id);
                // Everyone sees the new hat layer in the tab list.
                if let Some(e) = self.entities.get(id) {
                    let update = PlayerInfoUpdate {
                        actions: info_action::UPDATE_HAT,
                        entries: vec![PlayerInfoEntry {
                            uuid: e.uuid,
                            show_hat: shows_hat(e),
                            ..Default::default()
                        }],
                    };
                    self.tell_tab(id, &Arc::new(update.to_bytes()));
                }
                true
            }
            _ => false,
        }
    }

    /// Locks or unlocks the difficulty and tells every client.
    pub(crate) fn set_difficulty_locked(&mut self, locked: bool) {
        self.world.difficulty_locked = locked;
        self.world.changed |= changed::DIFFICULTY;
        self.apply_world_changes();
    }

    /// Sends the tick time sample to subscribed operators.
    pub(crate) fn debug_tick_sample(&mut self, sample: [i64; 4]) {
        let subs = self.debug_subscribers();
        self.admin.debug_bits = subs.iter().fold(0, |b, s| b | s.bits);
        self.debug_chunk_values();
        self.debug_tracked_values(&subs);
        if self.admin.debug.is_empty() {
            return;
        }
        let tick_time = magnetite_data::registries::DEBUG_SUBSCRIPTION
            .id("minecraft:dedicated_server_tick_time")
            .map_or(0, |i| debug_tracking::bit(i as i32));
        let views = &self.views;
        self.admin.debug.retain(|id, _| views.contains_key(id));
        let packet = std::sync::Arc::new(
            magnetite_protocol::packets::play::DebugSample {
                sample: sample.to_vec(),
                sample_type: 0,
            }
            .to_bytes(),
        );
        let lists = self.lists.lock();
        for (id, subs) in &self.admin.debug {
            // Only operators get debug data.
            if let Some(v) = self.views.get(id)
                && subs & tick_time != 0
                && lists.level(v.link.uuid()) > 0
            {
                v.link.send_raw(packet.clone());
            }
        }
    }

    /// The source of console lines.
    pub(crate) fn console_source(&self) -> magnetite_command::Source {
        let mut s = magnetite_command::Source::console();
        if self.admin.capture.is_some() {
            s.name = "Rcon".into();
        }
        s.pos = self.common_spawn().1.map(f64::from);
        s
    }

    /// Answers tab completion requests of the console.
    pub(crate) fn console_completions(&mut self) {
        while let Some(c) = self.admin.completions.pop() {
            let answer = self.console_suggest(&c.line);
            let _ = c.reply.send(answer);
        }
    }

    /// Runs queued RCON commands and sends their output back.
    pub(crate) fn rcon_tick(&mut self) {
        while let Some(c) = self.admin.rcon.pop() {
            // A command whose player names need the profile service replies once it answered.
            let Some(c) = self.defer_rcon(c) else {
                continue;
            };
            let out = self.rcon_command(&c.line, c.peer);
            let _ = c.reply.send(out);
        }
    }

    pub(crate) fn rcon_command(&mut self, line: &str, peer: std::net::SocketAddr) -> String {
        let line = crate::plugins::console_text(line);
        // Java runs plugin commands with a remote console sender whose messages come back here.
        let java = match self.bridge {
            Some(b) => with_rcon(peer, || {
                let told = self.java_line(line);
                crate::world_access::plugin_code(self, || b.console_command(&told))
            }),
            None => RconSaid {
                handled: false,
                said: String::new(),
                queued: Vec::new(),
            },
        };
        let mut out = java.reply(|queued| self.rcon_vanilla(queued));
        if !java.handled {
            out.push_str(&self.rcon_vanilla(line));
        }
        out
    }

    // Runs one vanilla command as the remote console and returns its replies.
    fn rcon_vanilla(&mut self, line: &str) -> String {
        self.admin.capture = Some(String::new());
        self.run_command(None, line);
        self.admin.capture.take().unwrap_or_default()
    }

    /// Counts empty ticks and says whether the world pauses.
    pub(crate) fn paused_for_empty(&mut self, sprinting: bool) -> bool {
        let threshold = self.config.pause_when_empty_seconds.saturating_mul(20);
        if threshold <= 0 {
            return false;
        }
        if self.views.is_empty() && !sprinting && !self.admin.keep_awake {
            self.admin.empty_ticks = self.admin.empty_ticks.saturating_add(1);
        } else {
            self.admin.empty_ticks = 0;
        }
        if self.admin.empty_ticks < threshold {
            return false;
        }
        if self.admin.empty_ticks == threshold {
            tracing::info!(
                "Server empty for {} seconds, pausing",
                self.config.pause_when_empty_seconds
            );
            self.save_everything(false);
        }
        true
    }

    /// True while the empty server pauses.
    pub(crate) fn is_paused(&self) -> bool {
        let threshold = self.config.pause_when_empty_seconds.saturating_mul(20);
        threshold > 0 && self.admin.empty_ticks >= threshold
    }

    /// Writes one key of server.properties.
    pub(crate) fn persist(&self, key: &str, value: &str) {
        let path = self.config.server_dir.join("server.properties");
        if let Err(e) = crate::properties::Properties::update_file(&path, key, value) {
            tracing::warn!("could not update {}: {e}", path.display());
        }
    }

    /// Copies the connection settings of the config to the network layer after a change.
    pub(crate) fn sync_live(&self) {
        let (c, live) = (&self.config, &self.net.live);
        if live.motd().1 != c.motd {
            live.set_motd(&c.motd);
        }
        live.max_players.store(c.max_players, Ordering::Relaxed);
        self.host
            .max_players
            .store(c.max_players, Ordering::Relaxed);
        self.host
            .enforce_whitelist
            .store(c.enforce_whitelist, Ordering::Relaxed);
        live.enable_status.store(c.enable_status, Ordering::Relaxed);
        live.hide_online_players
            .store(c.hide_online_players, Ordering::Relaxed);
        live.accept_transfers
            .store(c.accept_transfers, Ordering::Relaxed);
        live.log_ips.store(c.log_ips, Ordering::Relaxed);
        self.lists.lock().op_level = c.op_permission_level;
    }

    /// Kicks players off the whitelist when it is on and enforced.
    pub(crate) fn kick_unlisted(&mut self) {
        let lists = self.lists.lock();
        if !self.config.enforce_whitelist || !lists.whitelist_on {
            return;
        }
        // Vanilla checks the whitelist file alone here.
        let views = self.views.iter();
        let gone: Vec<_> = views
            .filter(|(_, v)| !lists.whitelisted(v.link.uuid()))
            .map(|(&id, v)| (id, v.link.clone()))
            .collect();
        drop(lists);
        for (id, link) in gone {
            let reason = Component::translate("multiplayer.disconnect.not_whitelisted", vec![]);
            crate::logins::kick(id, &link, reason, "WHITELIST");
        }
    }

    /// The game mode every player must have.
    pub(crate) fn forced_game_mode(&self) -> Option<GameMode> {
        self.config
            .force_gamemode
            .then_some(self.world.default_game_mode)
    }

    /// Puts every player in a game mode and counts the changes.
    pub(crate) fn enforce_game_mode(&mut self, mode: Option<GameMode>) -> i32 {
        let Some(mode) = mode else {
            return 0;
        };
        let mut ids: Vec<i32> = self.views.keys().copied().collect();
        ids.sort_unstable();
        let mut n = 0;
        for id in ids {
            let current = self
                .entities
                .get(id)
                .and_then(|e| e.player())
                .map(|p| p.game_mode);
            if current.is_some_and(|m| m != mode)
                && self.change_game_mode(id, mode, "DEFAULT_GAMEMODE") == ModeChange::Done
            {
                n += 1;
            }
        }
        n
    }

    /// Sets the difficulty unless locked.
    pub(crate) fn set_difficulty(&mut self, d: Difficulty, ignore_lock: bool, by: Option<i32>) {
        if !ignore_lock && self.world.difficulty_locked {
            return;
        }
        let d = if self.config.hardcore {
            Difficulty::Hard
        } else {
            d
        };
        difficulty_change(by, d as i32);
        self.world.difficulty = d;
        self.world.changed |= changed::DIFFICULTY | changed::MONSTERS;
        self.apply_world_changes();
    }

    /// Changes the server view distance and tells every client.
    pub(crate) fn set_view_distance(&mut self, distance: i32) {
        let distance = distance.clamp(2, 32);
        self.config.view_distance = distance;
        // The server value replaces what plugins set per world.
        crate::host_world_queries::clear_distances(true);
        let bytes = std::sync::Arc::new(
            magnetite_protocol::packets::play::SetChunkCacheRadius { radius: distance }.to_bytes(),
        );
        for v in self.views.values_mut() {
            v.link.send_raw(bytes.clone());
            v.set_server_view(distance);
        }
    }

    /// Changes the simulation distance and tells every client.
    pub(crate) fn set_simulation_distance(&mut self, distance: i32) {
        let distance = distance.clamp(2, 32);
        self.config.simulation_distance = distance;
        crate::host_world_queries::clear_distances(false);
        let bytes = std::sync::Arc::new(
            magnetite_protocol::packets::play::SetSimulationDistance { distance }.to_bytes(),
        );
        for (&id, v) in &self.views {
            // A player with its own distance from a plugin keeps it.
            let own = self.player_sim_distance(id);
            if own == distance {
                v.link.send_raw(bytes.clone());
            } else {
                v.link
                    .send(&magnetite_protocol::packets::play::SetSimulationDistance {
                        distance: own,
                    });
            }
        }
    }
}

#[path = "debug_tracking.rs"]
pub(crate) mod debug_tracking;
#[path = "debug_values.rs"]
pub(crate) mod debug_values;

#[cfg(test)]
#[path = "admin_tests.rs"]
mod admin_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bug_report_link_like_vanilla() {
        let links = server_links("https://example.com/bugs");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].kind, ServerLinkKind::Known(BUG_REPORT));
        assert_eq!(links[0].url, "https://example.com/bugs");
        assert!(server_links("").is_empty());
        assert!(server_links("ftp://example.com").is_empty());
        assert!(server_links("example.com").is_empty());
        assert!(server_links("https://exa mple.com").is_empty());
        assert!(untrusted_link("HTTP://x").is_ok());
    }

    #[test]
    fn initial_packs_like_vanilla() {
        let have = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let avail = have(&["file/a", "file/b", "file/c"]);
        assert_eq!(
            initial_packs(&avail, &have(&["vanilla"]), &have(&[""])),
            None
        );
        assert_eq!(
            initial_packs(&avail, &have(&["vanilla"]), &have(&["file/b"])),
            Some(have(&["file/a", "file/c"]))
        );
        assert_eq!(
            initial_packs(
                &avail,
                &have(&["vanilla", "file/c", "file/x"]),
                &have(&["file/a"])
            ),
            Some(have(&["file/c", "file/b"]))
        );
    }

    #[test]
    fn codes_of_conduct_by_language() {
        let dir = std::env::temp_dir().join(format!("magnetite-coc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(read_codes_of_conduct(&dir).is_err());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("en_US.txt"), "Be \u{a7}cnice\r\nline two\n").unwrap();
        std::fs::write(dir.join("de_de.txt"), "Sei nett").unwrap();
        std::fs::write(dir.join("notes.md"), "ignored").unwrap();
        let map = read_codes_of_conduct(&dir).unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(map["en_us"], "Be nice\nline two");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
