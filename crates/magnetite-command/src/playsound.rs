use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{err, num};
use magnetite_protocol::packets::play::Sound;
use magnetite_protocol::types::{Holder, SoundDef};

type R = Result<i32, CommandError>;

const SOURCES: [&str; 11] = [
    "master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient",
    "voice", "ui",
];

pub(crate) fn source_id(name: &str) -> Option<i32> {
    SOURCES.iter().position(|s| *s == name).map(|i| i as i32)
}

pub(crate) fn vec3(c: &Ctx, arg: &str) -> Result<[f64; 3], CommandError> {
    match c.arg(arg) {
        Some(t) => crate::args::position(t, c.source.pos, c.source.rot, true),
        None => Ok(c.source.pos),
    }
}

pub(crate) fn dist2(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

pub fn playsound(c: &mut Ctx) -> R {
    let sound = crate::state::normalize(c.arg("sound").unwrap_or(""));
    let src = c
        .lits()
        .get(1)
        .and_then(|s| source_id(s))
        .ok_or_else(|| err("command.unknown.command"))?;
    let targets = if c.arg("targets").is_some() {
        c.targets("targets", true, false)?
    } else {
        c.player().map(|p| vec![p]).unwrap_or_default()
    };
    let pos = vec3(c, "pos")?;
    let f = |c: &Ctx, a: &str, d: f32| c.arg(a).and_then(|s| s.parse().ok()).unwrap_or(d);
    let volume = f(c, "volume", 1.0);
    let pitch = f(c, "pitch", 1.0);
    let min_volume = f(c, "minVolume", 0.0);
    let range = if volume > 1.0 {
        16.0 * volume as f64
    } else {
        16.0
    };
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as i64);
    let mut sent = Vec::new();
    for p in &targets {
        let d = dist2(pos, p.pos);
        let (mut at, mut vol) = (pos, volume);
        if d > range * range {
            if min_volume <= 0.0 {
                continue;
            }
            let dd = d.sqrt();
            at = std::array::from_fn(|i| p.pos[i] + (pos[i] - p.pos[i]) / dd * 2.0);
            vol = min_volume;
        }
        let packet = Sound {
            sound: Holder::Direct(SoundDef {
                id: sound.clone(),
                fixed_range: None,
            }),
            source: src,
            x: (at[0] * 8.0) as i32,
            y: (at[1] * 8.0) as i32,
            z: (at[2] * 8.0) as i32,
            volume: vol,
            pitch,
            seed,
        };
        c.server.cmd_mut().out.send(p.uuid, &packet);
        sent.push(p.name.clone());
    }
    if sent.is_empty() {
        return Err(err("commands.playsound.failed"));
    }
    if sent.len() == 1 {
        c.ok(
            tr(
                "commands.playsound.success.single",
                vec![text(&sound), text(&sent[0])],
            ),
            true,
        );
    } else {
        c.ok(
            tr(
                "commands.playsound.success.multiple",
                vec![text(&sound), num(sent.len())],
            ),
            true,
        );
    }
    Ok(sent.len() as i32)
}
