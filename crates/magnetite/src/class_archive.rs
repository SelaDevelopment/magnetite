// A Java class archive that makes later starts faster.

use crate::class_cache;
use magnetite_jvm::JvmConfig;
use parking_lot::Mutex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

const PREFIX: &str = "classes-";
/// The file that lies there while Java starts with an archive.
const STARTING: &str = "starting-with-archive";
/// Quiet time after the start before the archive is made.
const WAIT: Duration = Duration::from_secs(60);
/// Processors that leave enough room beside a full server.
const ROOMY: usize = 4;
const POLL: Duration = Duration::from_millis(250);
/// Memory that has to be free for the second JVM.
const MEMORY_NEEDED: u64 = 1536 << 20;

static STOPPED: AtomicBool = AtomicBool::new(false);
static MAKER: Mutex<Option<Child>> = Mutex::new(None);

// JVM options an archive does not work with.
const UNFIT: [&str; 15] = [
    "@",
    "-javaagent",
    "-agentlib",
    "-agentpath",
    "-Xshare",
    "-Xbootclasspath",
    "-XX:Flags",
    "-XX:VMOptionsFile",
    "-XX:SharedArchiveFile",
    "-XX:SharedClassListFile",
    "-XX:DumpLoadedClassList",
    "-XX:ArchiveClassesAtExit",
    "-XX:AOT",
    "--patch-module",
    "--limit-modules",
];

// JVM options that change how the archive looks.
const KEPT: [&str; 10] = [
    "-Xmx",
    "-XX:MaxHeapSize",
    "-XX:MaxRAM",
    "-XX:+Use",
    "-XX:-Use",
    "-XX:ObjectAlignmentInBytes",
    "-XX:+Unlock",
    "-XX:+IgnoreUnrecognizedVMOptions",
    "--add-",
    "--enable-",
];

/// The classes of this start written down for an archive.
pub(crate) struct Recording {
    list: PathBuf,
    jvm: JvmConfig,
    home: PathBuf,
}

/// Uses the archive of an earlier start or writes down the classes for a new one.
pub(crate) fn prepare(jvm: &mut JvmConfig) -> Option<Recording> {
    if !fits(&jvm.args)
        || ["JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS"]
            .iter()
            .any(|v| std::env::var_os(v).is_some())
    {
        return None;
    }
    let home = jvm.home()?;
    let archive = file(jvm, &home)?;
    let starting = class_cache::dir(&jvm.libraries).join(STARTING);
    let failed = starting.exists();
    if failed {
        // The last start with an archive never got through.
        let _ = fs::remove_file(&archive);
        let _ = fs::remove_file(&starting);
    }
    if archive.is_file() && !failed {
        // A closed folder takes no note and still has a good archive.
        let _ = fs::write(&starting, "");
        jvm.properties.push((
            "magnetite.class-archive".into(),
            archive.display().to_string(),
        ));
        jvm.args
            .push(format!("-XX:SharedArchiveFile={}", archive.display()));
        return None;
    }
    let list = archive.with_extension("lst");
    fs::create_dir_all(list.parent()?).ok()?;
    let recording = Recording {
        list: list.clone(),
        jvm: jvm.clone(),
        home,
    };
    jvm.args
        .push(format!("-XX:DumpLoadedClassList={}", list.display()));
    Some(recording)
}

/// Notes that Java came up with its archive.
pub(crate) fn started(libraries: &Path) {
    let _ = fs::remove_file(class_cache::dir(libraries).join(STARTING));
}

fn fits(args: &[String]) -> bool {
    !args.iter().any(|a| UNFIT.iter().any(|u| a.starts_with(u)))
}

// The archive that belongs to a JVM and its class path.
fn file(jvm: &JvmConfig, home: &Path) -> Option<PathBuf> {
    let mut facts = class_cache::fact(&magnetite_jvm::library_path(home));
    for a in &jvm.args {
        facts.push_str(a);
        facts.push('\n');
    }
    for jar in jvm.jars().ok()? {
        facts.push_str(&class_cache::fact(&jar));
    }
    let dir = class_cache::dir(&jvm.libraries);
    let name = format!("{PREFIX}{}.jsa", class_cache::key(&facts));
    class_cache::forget_others(&dir, PREFIX, &name);
    Some(dir.join(name))
}

/// Makes the archive in the background once the server had time to settle.
pub(crate) fn make_later(recording: Recording, online: Arc<AtomicUsize>) {
    let made = std::thread::Builder::new()
        .name("class-archive".into())
        .spawn(move || {
            if rest(WAIT) && quiet_time(&online) {
                recording.make();
            }
        });
    if let Err(e) = made {
        tracing::debug!("could not start the class archive thread, {e}");
    }
}

/// Ends the second JVM when the server stops.
pub(crate) fn stop() {
    STOPPED.store(true, Ordering::Relaxed);
    if let Some(mut child) = MAKER.lock().take() {
        let _ = child.kill();
    }
}

// Small machines make the archive only while nobody plays.
fn quiet_time(online: &AtomicUsize) -> bool {
    let roomy = std::thread::available_parallelism().is_ok_and(|n| n.get() >= ROOMY);
    while !roomy && online.load(Ordering::Relaxed) > 0 {
        if !rest(WAIT) {
            return false;
        }
    }
    true
}

// Waits and tells whether the server still runs.
fn rest(time: Duration) -> bool {
    let until = std::time::Instant::now() + time;
    while std::time::Instant::now() < until {
        if STOPPED.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(POLL);
    }
    true
}

impl Recording {
    fn make(mut self) {
        let Some(classes) = self.classes() else {
            return;
        };
        // The jar this start wrote is on the class path next time.
        class_cache::add_patched(&mut self.jvm);
        let Some(archive) = file(&self.jvm, &self.home) else {
            return;
        };
        let free = crate::memory::free();
        if free.is_none_or(|free| free < MEMORY_NEEDED) {
            tracing::debug!("not enough free memory for a class archive, {free:?} bytes");
            return;
        }
        let list = archive.with_extension("txt");
        let part = archive.with_extension("part");
        let made = fs::write(&list, classes).is_ok() && self.run(&list, &part);
        let _ = fs::remove_file(&list);
        // A power cut must not leave half a file under the final name.
        let written = made
            && fs::OpenOptions::new()
                .write(true)
                .open(&part)
                .and_then(|f| f.sync_all())
                .is_ok();
        if written && fs::rename(&part, &archive).is_ok() {
            tracing::debug!("made the class archive {}", archive.display());
        } else {
            let _ = fs::remove_file(&part);
        }
    }

    // The JVM still writes the list so the last line may be cut.
    fn classes(&self) -> Option<String> {
        let mut text = fs::read_to_string(&self.list).ok()?;
        text.truncate(text.rfind('\n')? + 1);
        Some(text)
    }

    fn run(&self, list: &Path, archive: &Path) -> bool {
        let Ok(class_path) = self.jvm.class_path() else {
            return false;
        };
        let mut java = Command::new(magnetite_jvm::launcher(&self.home));
        java.args(magnetite_jvm::BASE_ARGS)
            .args(kept(&self.jvm.args))
            .args(["-XX:ActiveProcessorCount=2", "-Xshare:dump"])
            .arg(format!("-XX:SharedClassListFile={}", list.display()))
            .arg(format!("-XX:SharedArchiveFile={}", archive.display()))
            .args(["-cp", &class_path])
            .env_remove("JDK_JAVA_OPTIONS")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        os::quiet(&mut java);
        match java.spawn() {
            Ok(child) => {
                os::end_first(&child);
                *MAKER.lock() = Some(child);
            }
            Err(e) => {
                tracing::debug!("could not run java for the class archive, {e}");
                return false;
            }
        }
        loop {
            if !rest(POLL) {
                stop();
                return false;
            }
            match MAKER.lock().as_mut().map(Child::try_wait) {
                Some(Ok(None)) => {}
                Some(Ok(Some(status))) => return status.success(),
                Some(Err(_)) | None => return false,
            }
        }
    }
}

// The collector shapes the stored objects so it is always named.
fn kept(args: &[String]) -> Vec<String> {
    let mut out: Vec<String> = args
        .iter()
        .filter(|a| KEPT.iter().any(|k| a.starts_with(k)))
        .cloned()
        .collect();
    if !out
        .iter()
        .any(|a| a.starts_with("-XX:+Use") && a.ends_with("GC"))
    {
        out.push("-XX:+UseG1GC".into());
    }
    out
}

#[cfg(windows)]
mod os {
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command};

    const IDLE_PRIORITY: u32 = 0x40;
    const NO_WINDOW: u32 = 0x0800_0000;

    pub(super) fn quiet(command: &mut Command) {
        command.creation_flags(IDLE_PRIORITY | NO_WINDOW);
    }

    pub(super) fn end_first(_: &Child) {}
}

#[cfg(unix)]
mod os {
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};

    unsafe extern "C" {
        fn nice(by: std::ffi::c_int) -> std::ffi::c_int;
    }

    pub(super) fn quiet(command: &mut Command) {
        // Safe because the call only changes the priority of the new process.
        unsafe {
            command.pre_exec(|| {
                nice(19);
                Ok(())
            });
        }
    }

    // Linux ends this process before the server when memory runs out.
    pub(super) fn end_first(child: &Child) {
        let _ = std::fs::write(format!("/proc/{}/oom_score_adj", child.id()), "1000");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(all: &[&str]) -> Vec<String> {
        all.iter().map(|a| (*a).to_owned()).collect()
    }

    #[test]
    fn agents_and_own_archives_turn_it_off() {
        assert!(fits(&args(&[
            "-Xmx2G",
            "-XX:+UseG1GC",
            "-Dfile.encoding=UTF-8"
        ])));
        assert!(!fits(&args(&["-Xmx2G", "-javaagent:a.jar"])));
        assert!(!fits(&args(&["-XX:SharedArchiveFile=mine.jsa"])));
    }

    #[test]
    fn the_second_jvm_gets_only_options_that_shape_the_archive() {
        let all = args(&[
            "-Xms4G",
            "-Xmx4G",
            "-XX:+AlwaysPreTouch",
            "-XX:+UseZGC",
            "-Dx=1",
        ]);
        assert_eq!(kept(&all), args(&["-Xmx4G", "-XX:+UseZGC"]));
        assert_eq!(kept(&args(&["-Xmx1G"])), args(&["-Xmx1G", "-XX:+UseG1GC"]));
    }

    #[test]
    fn the_list_loses_a_cut_last_line() {
        let dir = std::env::temp_dir().join(format!("magnetite-archive-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let recording = Recording {
            list: dir.join("a.lst"),
            jvm: JvmConfig::default(),
            home: PathBuf::new(),
        };
        fs::write(&recording.list, "java/lang/Object id: 0\njava/la").unwrap();
        assert_eq!(recording.classes().unwrap(), "java/lang/Object id: 0\n");
        fs::write(&recording.list, "java/la").unwrap();
        assert!(recording.classes().is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
