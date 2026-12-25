use magnetite_data::{dims, files};
use std::sync::OnceLock;

/// Ids of the clocks every world keeps.
pub const CLOCKS: [&str; 2] = ["minecraft:overworld", "minecraft:the_end"];

/// Index of the overworld clock.
pub const OVERWORLD: usize = 0;

/// Time marker the clock moves to after a night slept through.
pub const WAKE_UP: &str = "minecraft:wake_up_from_sleep";

/// One clock of a world.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clock {
    /// Ticks the clock counted.
    pub ticks: i64,
    /// Part of the next tick.
    pub partial: f32,
    /// Ticks the clock moves in a game tick.
    pub rate: f32,
    /// The clock stands still.
    pub paused: bool,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            ticks: 0,
            partial: 0.0,
            rate: 1.0,
            paused: false,
        }
    }
}

impl Clock {
    /// Moves on by one game tick.
    pub fn advance(&mut self) {
        if self.paused {
            return;
        }
        self.partial += self.rate;
        let whole = self.partial.floor();
        self.partial -= whole;
        self.ticks += whole as i64;
    }

    /// Jumps to a time.
    pub fn set(&mut self, ticks: i64) {
        self.ticks = ticks;
        self.partial = 0.0;
    }
}

/// Every clock of a world in the order of their ids.
pub type Clocks = [Clock; CLOCKS.len()];

/// Index of a clock by its full id.
pub fn index_of(id: &str) -> Option<usize> {
    CLOCKS.iter().position(|c| *c == id)
}

/// The clock the time of day of a dimension follows.
pub fn default_of(dim: &str) -> Option<usize> {
    index_of(dims::type_of(dims::id_of(dim)?).default_clock.as_deref()?)
}

struct Timeline {
    id: String,
    clock: String,
    period: Option<i64>,
    markers: Vec<(String, i64, bool)>,
}

fn all() -> &'static [Timeline] {
    static T: OnceLock<Vec<Timeline>> = OnceLock::new();
    T.get_or_init(|| {
        files::list("timeline/")
            .into_iter()
            .filter_map(|path| {
                let v = files::data_json(&path)?;
                let name = path.strip_prefix("timeline/")?.strip_suffix(".json")?;
                let markers = v["time_markers"]
                    .as_object()
                    .map(|m| {
                        m.iter()
                            .filter_map(|(k, e)| match e {
                                serde_json::Value::Number(n) => {
                                    Some((k.clone(), n.as_i64()?, false))
                                }
                                _ => Some((
                                    k.clone(),
                                    e["ticks"].as_i64()?,
                                    e["show_in_commands"].as_bool().unwrap_or(false),
                                )),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Some(Timeline {
                    id: format!("minecraft:{name}"),
                    clock: v["clock"].as_str().unwrap_or(CLOCKS[OVERWORLD]).to_owned(),
                    period: v["period_ticks"].as_i64(),
                    markers,
                })
            })
            .collect()
    })
}

/// A moment a clock can move to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marker {
    ticks: i64,
    period: Option<i64>,
}

impl Marker {
    /// The next time the clock reaches the marker.
    pub fn next(self, now: i64) -> i64 {
        let Some(p) = self.period else {
            return self.ticks;
        };
        let wait = self.ticks - now % p;
        now + if wait > 0 { wait } else { p + wait }
    }
}

/// A time marker of a clock.
pub fn marker(clock: usize, id: &str) -> Option<Marker> {
    let own = all().iter().filter(|t| t.clock == CLOCKS[clock]);
    own.flat_map(|t| t.markers.iter().map(move |m| (t.period, m)))
        .find(|(_, m)| m.0 == id)
        .map(|(period, m)| Marker { ticks: m.1, period })
}

/// Ids of the time markers of a clock that commands suggest.
pub fn shown_markers(clock: usize) -> Vec<String> {
    let own = all().iter().filter(|t| t.clock == CLOCKS[clock]);
    own.flat_map(|t| t.markers.iter().filter(|m| m.2))
        .map(|m| m.0.clone())
        .collect()
}

/// Ids of the timelines that follow a clock.
pub fn timelines_of(clock: usize) -> Vec<String> {
    let own = all().iter().filter(|t| t.clock == CLOCKS[clock]);
    own.map(|t| t.id.clone()).collect()
}

/// The clock and the period of a timeline.
pub fn timeline(id: &str) -> Option<(&'static str, Option<i64>)> {
    let t = all().iter().find(|t| t.id == id)?;
    Some((&t.clock, t.period))
}
