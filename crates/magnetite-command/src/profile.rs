use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Names of the Magnetite tick phases in profiler reports.
pub const PHASES: [&str; 8] = [
    "ingest",
    "global",
    "players",
    "world",
    "entities",
    "commit",
    "mainWindow",
    "publish",
];

/// Longest perf recording, like the vanilla metrics recorder.
pub const PERF_SECONDS: u64 = 10;

/// Most ticks a perf recording keeps.
const MAX_SAMPLES: usize = 100_000;

/// Separator of profiler paths, as vanilla uses.
const SEP: char = '\u{1e}';

/// Witty comments of the vanilla profiler report header.
const NUGGETS: [&str; 15] = [
    "I'd Rather Be Surfing",
    "Shiny numbers!",
    "Am I not running fast enough? :(",
    "I'm working as hard as I can!",
    "Will I ever be good enough for you? :(",
    "Speedy. Zoooooom!",
    "Hello world",
    "40% better than a crash report.",
    "Now with extra numbers",
    "Now with less numbers",
    "Now with the same numbers",
    "You should add flames to things, it makes them go faster!",
    "Do you feel the need for... optimization?",
    "*cracks redstone whip*",
    "Maybe if you treated it better then it'll have more motivation to work faster! Poor server.",
];

/// Timings of one finished tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TickSample {
    /// Server tick number.
    pub tick: u64,
    /// Nanoseconds the tick took.
    pub nanos: u64,
    /// Nanoseconds per phase.
    pub phases: [u64; 8],
}

/// A running profile.
#[derive(Debug, Clone)]
pub struct Recording {
    /// When it started.
    pub started: Instant,
    /// Wall clock milliseconds since the epoch at the start.
    pub started_ms: u64,
    /// Ticks recorded.
    pub ticks: u64,
    /// Nanoseconds spent ticking.
    pub busy: u64,
    /// Nanoseconds per phase.
    pub phases: [u64; 8],
    /// Every tick with its wall clock milliseconds, kept for perf only.
    pub samples: Option<Vec<(TickSample, u64)>>,
    /// Player who started a perf recording, none for the console.
    pub source: Option<i32>,
    /// A stop was asked for.
    pub stop: bool,
}

impl Recording {
    fn new(keep: bool, source: Option<i32>) -> Self {
        Self {
            started: Instant::now(),
            started_ms: epoch_ms(),
            ticks: 0,
            busy: 0,
            phases: [0; 8],
            samples: keep.then(Vec::new),
            source,
            stop: false,
        }
    }

    fn add(&mut self, s: TickSample) {
        self.ticks += 1;
        self.busy += s.nanos;
        for (a, b) in self.phases.iter_mut().zip(s.phases) {
            *a += b;
        }
        if let Some(v) = &mut self.samples
            && v.len() < MAX_SAMPLES
        {
            v.push((s, epoch_ms()));
        }
    }

    /// Seconds since the start.
    pub fn seconds(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Ticks per second over the recording.
    pub fn tps(&self) -> f64 {
        self.ticks as f64 / self.seconds().max(1e-9)
    }

    /// Profiler entries by path with their nanoseconds and counts.
    fn entries(&self, wall: u64) -> BTreeMap<String, (u64, u64)> {
        entries_of(wall, self.busy, &self.phases, self.ticks)
    }
}

fn entries_of(wall: u64, busy: u64, phases: &[u64; 8], ticks: u64) -> BTreeMap<String, (u64, u64)> {
    let mut m = BTreeMap::new();
    let wall = wall.max(busy);
    m.insert("root".to_owned(), (wall, ticks));
    m.insert(format!("root{SEP}tick"), (busy, ticks));
    m.insert(format!("root{SEP}nextTickWait"), (wall - busy, ticks));
    for (name, ns) in PHASES.iter().zip(phases) {
        m.insert(format!("root{SEP}tick{SEP}{name}"), (*ns, ticks));
    }
    m
}

/// The tick profiler of the debug command and the metrics recorder of the perf command.
#[derive(Debug, Clone, Default)]
pub struct Profiler {
    /// Debug profiling waits for the next tick to start.
    pub debug_pending: bool,
    /// Running debug profile.
    pub debug: Option<Recording>,
    /// Perf recording waiting for the next tick, with the player who asked.
    pub perf_pending: Option<Option<i32>>,
    /// Running perf recording.
    pub perf: Option<Recording>,
}

impl Profiler {
    /// Whether the debug profiler runs or is about to.
    pub fn debug_running(&self) -> bool {
        self.debug_pending || self.debug.is_some()
    }

    /// Whether a perf recording runs or is about to.
    pub fn perf_running(&self) -> bool {
        self.perf_pending.is_some() || self.perf.is_some()
    }

    /// Whether anything needs tick samples.
    pub fn active(&self) -> bool {
        self.debug_running() || self.perf_running()
    }

    /// Adds a finished tick and starts what waited for it, returning a perf recording that ended.
    pub fn tick(&mut self, s: TickSample) -> Option<Recording> {
        if let Some(r) = &mut self.debug {
            r.add(s);
        }
        if std::mem::take(&mut self.debug_pending) {
            self.debug = Some(Recording::new(false, None));
        }
        if let Some(r) = &mut self.perf {
            r.add(s);
            if r.stop || r.started.elapsed() >= Duration::from_secs(PERF_SECONDS) {
                return self.perf.take();
            }
        }
        if let Some(source) = self.perf_pending.take() {
            self.perf = Some(Recording::new(true, source));
        }
        None
    }
}

/// Milliseconds since the epoch.
fn epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Date and time in UTC like the vanilla file names, with milliseconds when asked.
pub fn file_time(ms: u64, millis: bool) -> String {
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let mut s = format!(
        "{y:04}-{m:02}-{d:02}_{:02}.{:02}.{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    );
    if millis {
        s.push_str(&format!(".{:03}", ms % 1000));
    }
    s
}

struct Field {
    name: String,
    pct: f64,
    global: f64,
    count: u64,
}

fn direct_child(path: &str, key: &str) -> bool {
    key.len() > path.len() && key.starts_with(path) && !key[path.len() + 1..].contains(SEP)
}

// The vanilla getTimes of FilledProfileResults.
fn times(entries: &BTreeMap<String, (u64, u64)>, path: &str) -> Vec<Field> {
    let get = |k: &str| entries.get(k).copied().unwrap_or((0, 0));
    let mut global = get("root").0;
    let (self_time, self_count) = get(path);
    let prefix = if path.is_empty() {
        String::new()
    } else {
        format!("{path}{SEP}")
    };
    let children: Vec<(&String, (u64, u64))> = entries
        .iter()
        .filter(|(k, _)| direct_child(&prefix, k))
        .map(|(k, v)| (k, *v))
        .collect();
    let mut total: u64 = children.iter().map(|(_, v)| v.0).sum();
    let old = total as f32;
    if total < self_time {
        total = self_time;
    }
    if global < total {
        global = total;
    }
    let pct = |t: f64, of: u64| t * 100.0 / of.max(1) as f64;
    let mut out: Vec<Field> = children
        .iter()
        .map(|(k, (t, c))| Field {
            name: k[prefix.len()..].to_owned(),
            pct: pct(*t as f64, total),
            global: pct(*t as f64, global),
            count: *c,
        })
        .collect();
    if total as f32 > old {
        let extra = f64::from(total as f32 - old);
        out.push(Field {
            name: "unspecified".into(),
            pct: pct(extra, total),
            global: pct(extra, global),
            count: self_count,
        });
    }
    out.sort_by(|a, b| b.pct.total_cmp(&a.pct).then_with(|| b.name.cmp(&a.name)));
    out.insert(
        0,
        Field {
            name: path.to_owned(),
            pct: 100.0,
            global: pct(total as f64, global),
            count: self_count,
        },
    );
    out
}

fn indent(out: &mut String, depth: usize) {
    out.push_str(&format!("[{depth:02}] "));
    for _ in 0..depth {
        out.push_str("|   ");
    }
}

fn dump(
    entries: &BTreeMap<String, (u64, u64)>,
    depth: usize,
    path: &str,
    ticks: u64,
    out: &mut String,
) {
    let results = times(entries, path);
    if results.len() < 3 {
        return;
    }
    for r in &results[1..] {
        indent(out, depth);
        out.push_str(&format!(
            "{}({}/{:.0}) - {:.2}%/{:.2}%\n",
            r.name,
            r.count,
            r.count as f32 / ticks.max(1) as f32,
            r.pct,
            r.global
        ));
        if r.name != "unspecified" {
            dump(
                entries,
                depth + 1,
                &format!("{path}{SEP}{}", r.name),
                ticks,
                out,
            );
        }
    }
}

// The vanilla profiler results text.
fn report(entries: &BTreeMap<String, (u64, u64)>, span_ns: u64, ticks: u64) -> String {
    let nugget = NUGGETS[(span_ns % NUGGETS.len() as u64) as usize];
    let mut s = String::new();
    s.push_str("---- Minecraft Profiler Results ----\n");
    s.push_str(&format!("// {nugget}\n\n"));
    s.push_str(&format!(
        "Version: {}\n",
        magnetite_data::version::VERSION_NAME
    ));
    s.push_str(&format!("Time span: {} ms\n", span_ns / 1_000_000));
    s.push_str(&format!("Tick span: {ticks} ticks\n"));
    s.push_str(&format!(
        "// This is approximately {:.2} ticks per second. It should be 20 ticks per second\n\n",
        ticks as f32 / (span_ns as f32 / 1.0e9)
    ));
    s.push_str("--- BEGIN PROFILE DUMP ---\n\n");
    dump(entries, 0, "root", ticks, &mut s);
    s.push_str("--- END PROFILE DUMP ---\n\n");
    s
}

/// The vanilla profiler results text of a finished recording.
pub fn results_text(r: &Recording) -> String {
    let span = r.started.elapsed().as_nanos() as u64;
    report(&r.entries(span), span, r.ticks)
}

/// Writes the debug profiler report to the debug folder and returns its path.
pub fn save_debug(server_dir: &Path, r: &Recording) -> std::io::Result<PathBuf> {
    let dir = server_dir.join("debug");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!(
        "profile-results-{}.txt",
        file_time(r.started_ms, false)
    ));
    std::fs::write(&path, results_text(r))?;
    Ok(path)
}

/// Writes the perf report zip to debug/profiling and returns its file name.
pub fn save_perf(
    server_dir: &Path,
    level_name: &str,
    system: &str,
    r: &Recording,
) -> std::io::Result<String> {
    let dir = server_dir.join("debug").join("profiling");
    std::fs::create_dir_all(&dir)?;
    let base = format!(
        "{}-{}-{}",
        file_time(epoch_ms(), false),
        level_name,
        magnetite_data::version::VERSION_NAME
    );
    let mut name = format!("{base}.zip");
    let mut n = 1;
    while dir.join(&name).exists() {
        name = format!("{base} ({n}).zip");
        n += 1;
    }
    let mut files: Vec<(String, String)> = vec![("system.txt".into(), system.to_owned())];
    let samples = r.samples.as_deref().unwrap_or_default();
    let mut csv = String::from("@tick,ticktime\n");
    for (s, _) in samples {
        csv.push_str(&format!("{},{:.1}\n", s.tick, s.nanos as f64));
    }
    files.push(("server/metrics/ticking.csv".into(), csv));
    let mut prev: Option<u64> = None;
    for (s, ms) in samples {
        if let Some(p) = prev
            && s.nanos > p
            && (s.nanos - p) as f64 / p.max(1) as f64 >= 2.0
        {
            let e = entries_of(s.nanos, s.nanos, &s.phases, 1);
            files.push((
                format!(
                    "server/deviations/ticktime/{}@{}.txt",
                    s.tick,
                    file_time(*ms, true)
                ),
                report(&e, s.nanos, 1),
            ));
        }
        prev = Some(s.nanos);
    }
    files.push(("server/profiling.txt".into(), results_text(r)));
    let f = std::fs::File::create(dir.join(&name))?;
    let mut zip = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default();
    for (path, body) in files {
        zip.start_file(path, opts).map_err(std::io::Error::other)?;
        zip.write_all(body.as_bytes())?;
    }
    zip.finish().map_err(std::io::Error::other)?;
    Ok(name)
}

fn err(key: &str) -> CommandError {
    tr(key, vec![]).into()
}

/// The debug command, start and stop of the tick profiler.
pub(crate) fn debug(c: &mut Ctx) -> Result<i32, CommandError> {
    if c.has("start") {
        if c.server.cmd().profiler.debug_running() {
            return Err(err("commands.debug.alreadyRunning"));
        }
        c.server.cmd_mut().profiler.debug_pending = true;
        c.ok(tr("commands.debug.started", vec![]), true);
        return Ok(0);
    }
    let p = &mut c.server.cmd_mut().profiler;
    if !p.debug_running() {
        return Err(err("commands.debug.notRunning"));
    }
    p.debug_pending = false;
    let (seconds, ticks, tps) = match p.debug.take() {
        Some(r) => {
            if let Some(dir) = c.server.server_dir() {
                match save_debug(&dir, &r) {
                    Ok(path) => c
                        .server
                        .console(format!("Saved profiler results to {}", path.display())),
                    Err(e) => c
                        .server
                        .console(format!("Could not save profiler results: {e}")),
                }
            }
            (r.seconds(), r.ticks, r.tps())
        }
        None => (0.0, 0, f64::NAN),
    };
    let f2 = |v: f64| {
        if v.is_nan() {
            "NaN".to_owned()
        } else {
            format!("{v:.2}")
        }
    };
    c.ok(
        tr(
            "commands.debug.stopped",
            vec![text(f2(seconds)), text(ticks.to_string()), text(f2(tps))],
        ),
        true,
    );
    Ok(if tps.is_nan() { 0 } else { tps as i32 })
}

/// The perf command, a ten second metrics recording saved as a zip report.
pub(crate) fn perf(c: &mut Ctx) -> Result<i32, CommandError> {
    let start = c.has("start");
    let source = c.source.player;
    let p = &mut c.server.cmd_mut().profiler;
    if start {
        if p.perf_running() {
            return Err(err("commands.perf.alreadyRunning"));
        }
        p.perf_pending = Some(source);
        c.ok(tr("commands.perf.started", vec![]), false);
        return Ok(0);
    }
    match &mut p.perf {
        Some(r) => {
            r.stop = true;
            Ok(0)
        }
        None => Err(err("commands.perf.notRunning")),
    }
}

/// The jfr command, which fails like vanilla on a server without Flight Recorder.
pub(crate) fn jfr(c: &mut Ctx) -> Result<i32, CommandError> {
    if c.has("start") {
        c.server.console(
            "Attempted to start Flight Recorder, but it's not supported on this JVM".into(),
        );
        return Err(err("commands.jfr.start.failed"));
    }
    Err(tr(
        "commands.jfr.dump.failed",
        vec![text(
            "Attempted to stop Flight Recorder, but it's not supported on this JVM",
        )],
    )
    .into())
}

/// The perf stopped message for a finished recording.
pub fn perf_stopped(r: &Recording) -> magnetite_text::Component {
    let secs = r.seconds();
    tr(
        "commands.perf.stopped",
        vec![
            text(format!("{secs:.2}")),
            text(r.ticks.to_string()),
            text(format!("{:.2}", r.ticks as f64 / secs.max(1e-9))),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_lists_phases_under_tick() {
        let mut p = Profiler {
            debug_pending: true,
            ..Default::default()
        };
        p.tick(TickSample::default());
        for t in 0..20 {
            p.tick(TickSample {
                tick: t,
                nanos: 10_000_000,
                phases: [
                    1_000_000, 0, 2_000_000, 1_000_000, 3_000_000, 1_000_000, 500_000, 500_000,
                ],
            });
        }
        let r = p.debug.take().unwrap();
        assert_eq!(r.ticks, 20);
        let text = results_text(&r);
        assert!(text.starts_with("---- Minecraft Profiler Results ----"));
        assert!(text.contains("[00] tick(20/1)"));
        assert!(text.contains("[01] |   entities(20/1) - 30.00%"));
        assert!(text.contains("[01] |   unspecified(20/1) - 10.00%"));
        assert_eq!(file_time(0, true), "1970-01-01_00.00.00.000");
    }
}
