use crate::dispatch::CommandError;
use crate::lang::tr;
use magnetite_text::Component;
use uuid::Uuid;

/// Player game modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameMode {
    Survival,
    Creative,
    Adventure,
    Spectator,
}

impl GameMode {
    /// All modes in id order.
    pub const ALL: [GameMode; 4] = [
        Self::Survival,
        Self::Creative,
        Self::Adventure,
        Self::Spectator,
    ];

    /// Network id.
    pub fn id(self) -> u8 {
        self as u8
    }

    /// Mode for a network id.
    pub fn from_id(id: u8) -> Option<Self> {
        Self::ALL.get(id as usize).copied()
    }

    /// Lower case name.
    pub fn name(self) -> &'static str {
        ["survival", "creative", "adventure", "spectator"][self as usize]
    }

    /// Mode for a name.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == s)
    }

    /// Translated display name.
    pub fn display(self) -> Component {
        tr(&format!("gameMode.{}", self.name()), vec![])
    }
}

/// Reads a UUID as Java does with parts of any length.
pub fn uuid(t: &str) -> Option<Uuid> {
    let parts: Vec<&str> = t.split('-').collect();
    if t.len() > 36 || parts.len() != 5 {
        return None;
    }
    let part = |i: usize| i64::from_str_radix(parts[i], 16).ok().map(|v| v as u64);
    let high = (part(0)? & 0xffff_ffff) << 32 | (part(1)? & 0xffff) << 16 | part(2)? & 0xffff;
    let low = (part(3)? & 0xffff) << 48 | part(4)? & 0xffff_ffff_ffff;
    Some(Uuid::from_u64_pair(high, low))
}

/// One coordinate of a position argument.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Coord {
    /// World value.
    Abs(f64, bool),
    /// Offset from the source.
    Rel(f64),
    /// Offset along the source facing.
    Local(f64),
}

impl Coord {
    /// Parses one coordinate token.
    pub fn parse(t: &str) -> Option<Coord> {
        let num = |s: &str| {
            if s.is_empty() {
                Some(0.0)
            } else {
                s.parse::<f64>().ok()
            }
        };
        if let Some(r) = t.strip_prefix('~') {
            num(r).map(Coord::Rel)
        } else if let Some(r) = t.strip_prefix('^') {
            num(r).map(Coord::Local)
        } else {
            t.parse::<f64>()
                .ok()
                .map(|v| Coord::Abs(v, t.contains('.')))
        }
    }
}

/// Parses space separated coordinates.
pub fn coords(text: &str, n: usize) -> Result<Vec<Coord>, CommandError> {
    let list: Option<Vec<Coord>> = text.split(' ').map(Coord::parse).collect();
    let list = list.filter(|l| l.len() == n).ok_or_else(|| {
        tr(
            if n == 3 {
                "argument.pos3d.incomplete"
            } else {
                "argument.pos2d.incomplete"
            },
            vec![],
        )
    })?;
    let locals = list.iter().filter(|c| matches!(c, Coord::Local(_))).count();
    if locals != 0 && locals != n {
        return Err(tr("argument.pos.mixed", vec![]).into());
    }
    Ok(list)
}

/// Tells for each axis whether a position is written from the source.
pub fn relative_axes(text: &str) -> [bool; 3] {
    let c = coords(text, 3).unwrap_or_default();
    std::array::from_fn(|i| matches!(c.get(i), Some(Coord::Rel(_) | Coord::Local(_))))
}

/// Which of yaw and pitch a text gives as a turn.
pub fn relative_turns(text: &str) -> [bool; 2] {
    let c = coords(text, 2).unwrap_or_default();
    std::array::from_fn(|i| matches!(c.get(i), Some(Coord::Rel(_))))
}

/// Resolves a position against a source position and rotation.
pub fn position(
    text: &str,
    origin: [f64; 3],
    rot: [f32; 2],
    center: bool,
) -> Result<[f64; 3], CommandError> {
    let c = coords(text, 3)?;
    if let [Coord::Local(left), Coord::Local(up), Coord::Local(fwd)] = c[..] {
        return Ok(local(origin, rot, left, up, fwd));
    }
    let mut out = [0.0; 3];
    for i in 0..3 {
        out[i] = match c[i] {
            Coord::Abs(v, decimal) => {
                if center && i != 1 && !decimal {
                    v + 0.5
                } else {
                    v
                }
            }
            Coord::Rel(v) => origin[i] + v,
            Coord::Local(_) => unreachable!(),
        };
    }
    Ok(out)
}

/// Resolves a block position.
pub fn block_pos(text: &str, origin: [f64; 3], rot: [f32; 2]) -> Result<[i32; 3], CommandError> {
    let p = position(text, origin, rot, false)?;
    Ok([
        p[0].floor() as i32,
        p[1].floor() as i32,
        p[2].floor() as i32,
    ])
}

/// Resolves a yaw and pitch pair.
pub fn rotation(text: &str, rot: [f32; 2]) -> Result<[f32; 2], CommandError> {
    let c = coords(text, 2)?;
    let one = |c: Coord, base: f32| -> Result<f32, CommandError> {
        match c {
            Coord::Abs(v, _) => Ok(v as f32),
            Coord::Rel(v) => Ok(base + v as f32),
            Coord::Local(_) => Err(tr("argument.rotation.incomplete", vec![]).into()),
        }
    };
    Ok([one(c[0], rot[0])?, one(c[1], rot[1])?])
}

// Local coordinates along left.
fn local(origin: [f64; 3], rot: [f32; 2], left: f64, up: f64, fwd: f64) -> [f64; 3] {
    let rad = std::f64::consts::PI / 180.0;
    let (yaw, pitch) = (rot[0] as f64, rot[1] as f64);
    let y_cos = ((yaw + 90.0) * rad).cos();
    let y_sin = ((yaw + 90.0) * rad).sin();
    let x_cos = (-pitch * rad).cos();
    let x_sin = (-pitch * rad).sin();
    let x_cos_up = ((-pitch + 90.0) * rad).cos();
    let x_sin_up = ((-pitch + 90.0) * rad).sin();
    let f = [y_cos * x_cos, x_sin, y_sin * x_cos];
    let u = [y_cos * x_cos_up, x_sin_up, y_sin * x_cos_up];
    let l = [
        -(f[1] * u[2] - f[2] * u[1]),
        -(f[2] * u[0] - f[0] * u[2]),
        -(f[0] * u[1] - f[1] * u[0]),
    ];
    std::array::from_fn(|i| origin[i] + f[i] * fwd + u[i] * up + l[i] * left)
}

/// Parses a duration with an optional d, s or t unit into ticks.
pub fn ticks(t: &str) -> Option<i32> {
    crate::argument::time(&mut crate::reader::Reader::new(t, 0), None, None).ok()
}

/// Offline mode UUID for a player name.
pub fn offline_uuid(name: &str) -> Uuid {
    use md5::{Digest, Md5};
    let mut b: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    Uuid::from_bytes(b)
}
