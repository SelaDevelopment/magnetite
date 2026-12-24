// Vanilla style logging to the console and logs/latest.log with rotation, crashes and watchdog.

use crate::log_queue::LogQueue;
use parking_lot::Mutex;
use std::borrow::Cow;
use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Local wall clock time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Local {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl Local {
    /// The date as year, month and day with dashes.
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    fn same_day(&self, o: &Self) -> bool {
        (self.year, self.month, self.day) == (o.year, o.month, o.day)
    }

    /// The time as hours, minutes and seconds.
    pub fn time(&self) -> String {
        format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }
}

/// Civil date of days since 1970.
fn civil(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
    (year, month, day)
}

/// UTC time of seconds since 1970.
pub(crate) fn utc(secs: i64) -> Local {
    let (year, month, day) = civil(secs.div_euclid(86_400));
    let rest = secs.rem_euclid(86_400) as u32;
    Local {
        year,
        month,
        day,
        hour: rest / 3600,
        minute: rest / 60 % 60,
        second: rest % 60,
    }
}

#[cfg(windows)]
mod os {
    use super::Local;

    #[repr(C)]
    #[derive(Default)]
    struct SystemTime16 {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        millis: u16,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SystemTimeToTzSpecificLocalTime(
            zone: *const std::ffi::c_void,
            utc: *const SystemTime16,
            local: *mut SystemTime16,
        ) -> i32;
    }

    /// Local time of seconds since 1970 in the time zone of the machine.
    pub(super) fn local(secs: i64) -> Option<Local> {
        let u = super::utc(secs);
        let utc = SystemTime16 {
            year: u.year as u16,
            month: u.month as u16,
            day: u.day as u16,
            hour: u.hour as u16,
            minute: u.minute as u16,
            second: u.second as u16,
            ..Default::default()
        };
        let mut out = SystemTime16::default();
        // Safe because both structs are valid SYSTEMTIME values and a null zone means the current one.
        let ok = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut out) };
        (ok != 0).then_some(Local {
            year: i32::from(out.year),
            month: u32::from(out.month),
            day: u32::from(out.day),
            hour: u32::from(out.hour),
            minute: u32::from(out.minute),
            second: u32::from(out.second),
        })
    }
}

#[cfg(unix)]
mod os {
    use super::Local;
    use std::ffi::c_int;

    // The leading fields of struct tm.
    #[repr(C)]
    #[derive(Default)]
    struct Tm {
        sec: c_int,
        min: c_int,
        hour: c_int,
        mday: c_int,
        mon: c_int,
        year: c_int,
        wday: c_int,
        yday: c_int,
        isdst: c_int,
        tail: [u64; 8],
    }

    unsafe extern "C" {
        fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm;
    }

    /// Local time of seconds since 1970 in the time zone of the machine.
    pub(super) fn local(secs: i64) -> Option<Local> {
        let mut tm = Tm::default();
        // Safe because tm is larger than struct tm and time is a valid 64 bit time value.
        let ok = unsafe { !localtime_r(&secs, &mut tm).is_null() };
        ok.then_some(Local {
            year: tm.year + 1900,
            month: (tm.mon + 1) as u32,
            day: tm.mday as u32,
            hour: tm.hour as u32,
            minute: tm.min as u32,
            second: tm.sec as u32,
        })
    }
}

#[cfg(not(any(windows, unix)))]
mod os {
    pub(super) fn local(_secs: i64) -> Option<super::Local> {
        None
    }
}

/// Local time of a moment.
pub(crate) fn local_at(t: SystemTime) -> Local {
    let secs = match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    };
    os::local(secs).unwrap_or_else(|| utc(secs))
}

/// Local time now.
pub(crate) fn local_now() -> Local {
    local_at(SystemTime::now())
}

/// The log file and the date its lines belong to.
struct LogFile {
    dir: PathBuf,
    file: Option<std::fs::File>,
    date: String,
}

impl LogFile {
    fn open(dir: &Path) -> Self {
        let _ = std::fs::create_dir_all(dir);
        let latest = dir.join("latest.log");
        // Vanilla rolls a non empty latest.log at startup.
        if let Ok(meta) = std::fs::metadata(&latest)
            && meta.len() > 0
        {
            let date = meta
                .modified()
                .map_or_else(|_| local_now().date(), |m| local_at(m).date());
            if let Err(e) = roll(dir, &date, false) {
                eprintln!("could not roll {}: {e}", latest.display());
            }
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&latest)
            .ok();
        Self {
            dir: dir.to_owned(),
            file,
            date: local_now().date(),
        }
    }

    // A new day rolls the file first.
    fn write(&mut self, line: &[u8], now: &Local) {
        let today = now.date();
        if today != self.date {
            self.file = None;
            let _ = roll(&self.dir, &self.date, true);
            self.date = today;
            self.file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.dir.join("latest.log"))
                .ok();
        }
        if let Some(f) = &mut self.file {
            let _ = f.write_all(line);
        }
    }
}

/// The next free name of a rolled log.
pub(crate) fn rolled_name(dir: &Path, date: &str) -> PathBuf {
    let mut index = 1;
    if let Ok(entries) = std::fs::read_dir(dir) {
        let prefix = format!("{date}-");
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let n = name
                .strip_prefix(&prefix)
                .and_then(|r| r.strip_suffix(".log.gz").or_else(|| r.strip_suffix(".log")))
                .and_then(|n| n.parse::<u32>().ok());
            if let Some(n) = n {
                index = index.max(n + 1);
            }
        }
    }
    dir.join(format!("{date}-{index}.log.gz"))
}

/// Moves latest.log to its dated gzip name.
fn roll(dir: &Path, date: &str, background: bool) -> std::io::Result<()> {
    let target = rolled_name(dir, date);
    let plain = target.with_extension("");
    std::fs::rename(dir.join("latest.log"), &plain)?;
    let work = move || {
        let done = std::fs::read(&plain)
            .ok()
            .and_then(|b| magnetite_anvil::Compression::Gzip.encode(&b).ok())
            .is_some_and(|gz| std::fs::write(&target, gz).is_ok());
        if done && let Err(e) = std::fs::remove_file(&plain) {
            tracing::warn!("could not remove {}: {e}", plain.display());
        }
    };
    if background {
        let _ = std::thread::Builder::new()
            .name("Log rollover".into())
            .spawn(work);
    } else {
        work();
    }
    Ok(())
}

/// Where console lines go.
type ConsoleSink = Box<dyn FnMut(String) + Send>;

static SINK: Mutex<Option<ConsoleSink>> = Mutex::new(None);
static FILE: Mutex<Option<LogFile>> = Mutex::new(None);
/// Whether console lines carry ANSI colors.
static COLORS: AtomicBool = AtomicBool::new(false);

/// Sends console lines through a line editor while it shows a prompt.
pub(crate) fn set_console_sink(sink: Option<ConsoleSink>) {
    *SINK.lock() = sink;
}

/// One formatted line.
struct Line {
    text: String,
    now: Local,
    level: tracing::Level,
}

/// Lines on their way to the log thread.
static LINES: LogQueue<Line> = LogQueue::new();

/// Hands one formatted line to the log thread.
fn emit(text: String, now: Local, level: tracing::Level) {
    if let Err(line) = LINES.push(Line { text, now, level }) {
        write_lines(&[line]);
    }
}

/// Writes lines to the log file and the console.
fn write_lines(lines: &[Line]) {
    let started = crate::tick_detail::log_start();
    if let Some(f) = FILE.lock().as_mut() {
        // Lines of one day go to the file in one write.
        for day in lines.chunk_by(|a, b| a.now.same_day(&b.now)) {
            let plain: String = day.iter().map(|l| crate::ansi::strip(&l.text)).collect();
            f.write(plain.as_bytes(), &day[0].now);
        }
    }
    let colors = COLORS.load(Ordering::Relaxed);
    let shown = lines.iter().map(|l| {
        if colors {
            crate::ansi::colorize(&l.text, l.level)
        } else {
            crate::ansi::strip(&l.text)
        }
    });
    match SINK.lock().as_mut() {
        Some(sink) => shown.for_each(|l| sink(l.trim_end().to_owned())),
        None => {
            let all: String = shown.collect();
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(all.as_bytes());
            let _ = out.flush();
        }
    }
    crate::tick_detail::log_write(started);
}

/// Waits until the log thread wrote every line.
pub fn flush() {
    LINES.flush(Duration::from_secs(5));
}

// Targets whose messages may take several lines.
const LONG_MESSAGES: [&str; 2] = ["plugin", "crash"];

// Keeps text that clients chose from looking like a line of its own.
fn one_line(text: &str) -> Cow<'_, str> {
    if text.contains(['\n', '\r']) {
        text.replace('\n', "\\n").replace('\r', "\\r").into()
    } else {
        text.into()
    }
}

/// The vanilla pattern, the time, thread and level.
struct VanillaFormat;

impl<S, N> tracing_subscriber::fmt::FormatEvent<S, N> for VanillaFormat
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
    N: for<'a> tracing_subscriber::fmt::FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &tracing_subscriber::fmt::FmtContext<'_, S, N>,
        mut writer: tracing_subscriber::fmt::format::Writer<'_>,
        event: &tracing::Event<'_>,
    ) -> std::fmt::Result {
        let thread = std::thread::current();
        write!(
            writer,
            "[{}] [{}/{}]: ",
            local_now().time(),
            thread_name(thread.name()),
            event.metadata().level()
        )?;
        let mut text = String::new();
        let fields = tracing_subscriber::fmt::format::Writer::new(&mut text);
        ctx.field_format().format_fields(fields, event)?;
        if LONG_MESSAGES.contains(&event.metadata().target()) {
            writeln!(writer, "{text}")
        } else {
            writeln!(writer, "{}", one_line(&text))
        }
    }
}

/// Host call that logs a line of a plugin with the name of its Java thread.
pub(crate) const PLUGIN_LOG: i32 = 173;

thread_local! {
    // Name of the Java thread whose line is written now.
    static JAVA_THREAD: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Runs `log` for a line of the named Java thread.
pub(crate) fn from_java_thread(name: &str, log: impl FnOnce()) {
    let shown = name.chars().filter(|c| !c.is_control()).collect();
    JAVA_THREAD.set(shown);
    log();
    JAVA_THREAD.take();
}

/// The thread name vanilla shows.
fn thread_name(name: Option<&str>) -> Cow<'_, str> {
    match name {
        Some("magnetite-tick") => "Server thread".into(),
        Some(n) => n.into(),
        None => JAVA_THREAD.with_borrow(|java| match java.as_str() {
            "" => "unnamed".into(),
            java => java.to_owned().into(),
        }),
    }
}

/// Writer of one event and its level.
struct EventWriter(Vec<u8>, tracing::Level);

impl Write for EventWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for EventWriter {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            let text = String::from_utf8_lossy(&self.0).into_owned();
            emit(text, local_now(), self.1);
        }
    }
}

/// Makes one writer per event that knows the event's level.
struct EventWriters;

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for EventWriters {
    type Writer = EventWriter;

    fn make_writer(&'a self) -> EventWriter {
        EventWriter(Vec::new(), tracing::Level::INFO)
    }

    fn make_writer_for(&'a self, meta: &tracing::Metadata<'_>) -> EventWriter {
        EventWriter(Vec::new(), *meta.level())
    }
}

/// Sets up vanilla logging with logs/latest.log in a folder.
pub fn init(dir: &Path) {
    *FILE.lock() = Some(LogFile::open(&dir.join("logs")));
    use std::io::IsTerminal;
    let terminal = std::io::stdout().is_terminal();
    let colors = crate::ansi::wanted(|k| std::env::var(k).ok(), terminal) && crate::ansi::enable();
    COLORS.store(colors, Ordering::Relaxed);
    let _ = std::thread::Builder::new()
        .name("Log writer".into())
        .spawn(|| LINES.run(write_lines));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_ansi(false)
        .event_format(VanillaFormat)
        .with_writer(EventWriters)
        .try_init();
}

/// Set once a crash report was written.
static CRASHED: AtomicBool = AtomicBool::new(false);

/// Whether the server crashed.
pub fn crashed() -> bool {
    CRASHED.load(Ordering::Relaxed)
}

/// Witty comments of vanilla crash reports.
const NUGGETS: &[&str] = &[
    "Who set us up the TNT?",
    "Everything's going to plan. No, really, that was supposed to happen.",
    "Uh... Did I do that?",
    "Oops.",
    "Why did you do that?",
    "I feel sad now :(",
    "My bad.",
    "I'm sorry, Dave.",
    "I let you down. Sorry :(",
    "On the bright side, I bought you a teddy bear!",
    "Daisy, daisy...",
    "Oh - I know what I did wrong!",
    "Hey, that tickles! Hehehe!",
    "I blame Dinnerbone.",
    "You should try our sister game, Minceraft!",
    "Don't be sad. I'll do better next time, I promise!",
    "Don't be sad, have a hug! <3",
    "I just don't know what went wrong :(",
    "Shall we play a game?",
    "Quite honestly, I wouldn't worry myself about that.",
    "I bet Cylons wouldn't have this problem.",
    "Sorry :(",
    "Surprise! Haha. Well, this is awkward.",
    "Would you like a cupcake?",
    "Hi. I'm Minecraft, and I'm a crashaholic.",
    "Ooh. Shiny.",
    "This doesn't make any sense!",
    "Why is it breaking :(",
    "Don't do that.",
    "Ouch. That hurt :(",
    "You're mean.",
    "This is a token for 1 free hug. Redeem at your nearest Mojangsta: [~~HUG~~]",
    "There are four lights!",
    "But it works on my machine.",
];

/// A vanilla style crash report.
pub(crate) struct CrashReport {
    /// What crashed.
    pub title: String,
    /// The error and its stack.
    pub error: String,
    /// Extra categories.
    pub categories: Vec<(String, Vec<(String, String)>)>,
    /// Details of the System Details category.
    pub system: Vec<(String, String)>,
}

impl CrashReport {
    /// A report with the vanilla system details.
    pub(crate) fn new(title: &str, error: String) -> Self {
        let os = format!(
            "{} ({}) version unknown",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let cpus = std::thread::available_parallelism().map_or(0, |n| n.get());
        Self {
            title: title.to_owned(),
            error,
            categories: Vec::new(),
            system: vec![
                (
                    "Minecraft Version".into(),
                    magnetite_data::version::VERSION_NAME.into(),
                ),
                (
                    "Minecraft Version ID".into(),
                    magnetite_data::version::VERSION_NAME.into(),
                ),
                ("Operating System".into(), os),
                (
                    "Server Software".into(),
                    format!("Magnetite {}", magnetite_command::server_version()),
                ),
                ("CPUs".into(), cpus.to_string()),
                (
                    "Is Modded".into(),
                    "Definitely; Server brand changed to 'Magnetite'".into(),
                ),
                ("Type".into(), "Dedicated Server".into()),
            ],
        }
    }

    /// The report text.
    pub(crate) fn text(&self, now: &Local, nanos: u128) -> String {
        let mut b = String::from("---- Minecraft Crash Report ----\n// ");
        b.push_str(NUGGETS[(nanos % NUGGETS.len() as u128) as usize]);
        b.push_str("\n\n");
        b.push_str(&format!("Time: {} {}\n", now.date(), now.time()));
        b.push_str(&format!("Description: {}\n\n", self.title));
        b.push_str(&self.error);
        // A printed Java stack trace ends with a line break.
        if !self.error.ends_with('\n') {
            b.push('\n');
        }
        b.push_str("\n\nA detailed walkthrough of the error, its code path and all known details is as follows:\n");
        b.push_str(&"-".repeat(87));
        b.push_str("\n\n");
        for (title, details) in &self.categories {
            b.push_str(&format!("-- {title} --\nDetails:"));
            for (k, v) in details {
                b.push_str(&format!("\n\t{k}: {v}"));
            }
            b.push_str("\n\n");
        }
        b.push_str("-- System Details --\nDetails:");
        for (k, v) in &self.system {
            b.push_str(&format!("\n\t{k}: {v}"));
        }
        b
    }

    /// Saves the report to crash-reports.
    pub(crate) fn save(&self, server_dir: &Path) -> Option<PathBuf> {
        let now = local_now();
        let name = format!(
            "crash-{}_{:02}.{:02}.{:02}-server.txt",
            now.date(),
            now.hour,
            now.minute,
            now.second
        );
        let dir = server_dir.join("crash-reports");
        let path = dir.join(name);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let text = self.text(&now, nanos);
        let saved = std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(&path, &text))
            .is_ok();
        CRASHED.store(true, Ordering::Relaxed);
        if saved {
            let shown = std::path::absolute(&path).unwrap_or_else(|_| path.clone());
            tracing::error!("This crash report has been saved to: {}", shown.display());
            Some(path)
        } else {
            tracing::error!("We were unable to save this crash report to disk.");
            None
        }
    }
}

/// Writes the crash report of a tick thread that ended in a panic.
pub(crate) fn tick_thread_crashed(server_dir: &Path, payload: &(dyn std::any::Any + Send)) {
    if crashed() {
        return;
    }
    let message = payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "Box<dyn Any>".to_owned());
    tracing::error!(target: "crash", "Encountered an unexpected exception\n{message}");
    CrashReport::new("Exception in server tick loop", message).save(server_dir);
}

/// Writes a crash report when the tick thread panics.
pub fn install_crash_handler(server_dir: &Path) {
    let dir = server_dir.to_owned();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread_name(thread.name()).into_owned();
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "Box<dyn Any>".to_owned());
        let place = info
            .location()
            .map_or(String::new(), |l| format!(" at {}:{}", l.file(), l.line()));
        let trace = std::backtrace::Backtrace::force_capture();
        let error = format!("thread '{name}' panicked{place}:\n{message}\n{trace}");
        if name == "Server thread" {
            tracing::error!(target: "crash", "Encountered an unexpected exception\n{error}");
            CrashReport::new("Exception in server tick loop", error).save(&dir);
        } else {
            tracing::error!(target: "crash", "Caught previously unhandled exception :\n{error}");
            previous(info);
        }
    }));
}

/// Stops the server when one tick runs longer than max-tick-time.
pub fn start_watchdog(
    max_tick_ms: i64,
    server_dir: &Path,
    stats: Arc<Mutex<crate::Stats>>,
    stop: Arc<AtomicBool>,
) {
    if max_tick_ms <= 0 {
        return;
    }
    let dir = server_dir.to_owned();
    let limit = Duration::from_millis(max_tick_ms as u64);
    let _ = std::thread::Builder::new()
        .name("Server Watchdog".into())
        .spawn(move || {
            let mut seen = stats.lock().loops;
            let mut since = std::time::Instant::now();
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(500).min(limit));
                let (loops, ticks, tiles, players) = {
                    let s = stats.lock();
                    (s.loops, s.ticks, s.active_tiles, s.players)
                };
                if loops != seen {
                    seen = loops;
                    since = std::time::Instant::now();
                    continue;
                }
                let late = since.elapsed();
                if late <= limit || stop.load(Ordering::Relaxed) {
                    continue;
                }
                tracing::error!(
                    "A single server tick took {:.2} seconds (should be max {:.2})",
                    late.as_secs_f32(),
                    0.05
                );
                tracing::error!("Considering it to be crashed, server will forcibly shutdown.");
                let mut report = CrashReport::new(
                    "Watching Server",
                    "java.lang.Error: Watchdog (Watching Server)".into(),
                );
                report.categories.push((
                    "Performance stats".into(),
                    vec![
                        ("Ticks run".into(), ticks.to_string()),
                        ("Active tiles".into(), tiles.to_string()),
                        ("Players".into(), players.to_string()),
                    ],
                ));
                report.save(&dir);
                flush();
                std::process::exit(1);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    // Keeps what a test logs.
    #[derive(Clone, Default)]
    struct Kept(Arc<Mutex<Vec<u8>>>);

    impl Write for Kept {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn text_of_a_client_never_starts_a_new_line() {
        let kept = Kept::default();
        let writer = kept.clone();
        let log = tracing_subscriber::fmt()
            .with_ansi(false)
            .event_format(VanillaFormat)
            .with_writer(move || writer.clone())
            .finish();
        let name = "a\r\n[12:00:00] [Server thread/INFO]: Stopping the server";
        tracing::subscriber::with_default(log, || {
            tracing::warn!("{name} is wrong");
            tracing::info!(target: "plugin", "first\nsecond");
        });
        let text = String::from_utf8(kept.0.lock().clone()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert!(lines[0].ends_with("Stopping the server is wrong"), "{text}");
        assert!(lines[0].contains(r"a\r\n[12:00:00]"), "{text}");
        assert_eq!(lines[2], "second");
    }

    #[test]
    fn civil_dates() {
        assert_eq!(utc(0).date(), "1970-01-01");
        assert_eq!(utc(951_782_400).date(), "2000-02-29");
        let t = utc(1_795_444_496);
        assert_eq!(
            (t.date(), t.time()),
            ("2026-11-23".into(), "14:34:56".into())
        );
        assert_eq!(utc(-1).date(), "1969-12-31");
        // Local time differs from UTC by whole quarter hours at most a day apart.
        let now = SystemTime::now();
        let (l, u) = (
            local_at(now),
            utc(now.duration_since(UNIX_EPOCH).unwrap().as_secs() as i64),
        );
        assert!(l.minute % 15 == u.minute % 15 && l.second == u.second);
    }

    #[test]
    fn rotation_names_and_gzip() {
        let dir = std::env::temp_dir().join(format!("magnetite-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            rolled_name(&dir, "2026-11-23"),
            dir.join("2026-11-23-1.log.gz")
        );
        std::fs::write(dir.join("2026-11-23-1.log.gz"), b"x").unwrap();
        std::fs::write(dir.join("2026-11-23-4.log.gz"), b"x").unwrap();
        std::fs::write(dir.join("2026-11-22-9.log.gz"), b"x").unwrap();
        assert_eq!(
            rolled_name(&dir, "2026-11-23"),
            dir.join("2026-11-23-5.log.gz")
        );
        // Startup rolls a non empty latest.log into the next gzip of its date.
        std::fs::write(dir.join("latest.log"), b"[00:00:00] [main/INFO]: hello\n").unwrap();
        let written = std::fs::metadata(dir.join("latest.log"))
            .unwrap()
            .modified()
            .unwrap();
        let rolled = rolled_name(&dir, &local_at(written).date());
        let mut f = LogFile::open(&dir);
        let gz = std::fs::read(&rolled).unwrap();
        let back = magnetite_anvil::Compression::Gzip.decode(&gz).unwrap();
        assert_eq!(back, b"[00:00:00] [main/INFO]: hello\n");
        assert_eq!(std::fs::metadata(dir.join("latest.log")).unwrap().len(), 0);
        // A new day rolls again before writing.
        let mut tomorrow = local_now();
        tomorrow.year += 1;
        f.write(b"a\n", &local_now());
        f.write(b"b\n", &tomorrow);
        assert_eq!(std::fs::read(dir.join("latest.log")).unwrap(), b"b\n");
        drop(f);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crash_report_text_like_vanilla() {
        let mut r = CrashReport::new("Exception in server tick loop", "boom".into());
        r.categories.push((
            "Performance stats".into(),
            vec![("Players".into(), "3".into())],
        ));
        let now = utc(1_795_444_496);
        let t = r.text(&now, 2);
        assert!(t.starts_with("---- Minecraft Crash Report ----\n// Uh... Did I do that?\n\nTime: 2026-11-23 14:34:56\nDescription: Exception in server tick loop\n\nboom\n\n\nA detailed walkthrough"));
        assert!(t.contains(&format!("{}\n\n-- Performance stats --\nDetails:\n\tPlayers: 3\n\n-- System Details --\nDetails:\n\tMinecraft Version: ", "-".repeat(87))));
        let dir = std::env::temp_dir().join(format!("magnetite-crash-{}", std::process::id()));
        let path = r.save(&dir).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("crash-") && name.ends_with("-server.txt"));
        assert!(crashed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vanilla_line_format() {
        assert_eq!(thread_name(Some("magnetite-tick")), "Server thread");
        assert_eq!(thread_name(None), "unnamed");
    }

    #[test]
    fn lines_of_java_threads_show_their_name() {
        from_java_thread("Chat\nThread", || {
            assert_eq!(thread_name(None), "ChatThread");
            assert_eq!(thread_name(Some("magnetite-tick")), "Server thread");
        });
        assert_eq!(thread_name(None), "unnamed");
    }
}
