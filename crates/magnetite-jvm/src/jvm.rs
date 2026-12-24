use crate::table::NativeTable;
use anyhow::{Context, Result, bail};
use jni_sys::{JNI_OK, JNI_VERSION_21, JNIEnv, JavaVM, JavaVMInitArgs, JavaVMOption, jint, jvalue};
use std::ffi::{CString, c_void};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// Where to find Java, the bridge libraries and plugins.
#[derive(Debug, Clone, Default)]
pub struct JvmConfig {
    /// Java home.
    pub java_home: Option<PathBuf>,
    /// Folder whose jars form the class path.
    pub libraries: PathBuf,
    /// Jars put on the class path ahead of the folder.
    pub extra_jars: Vec<PathBuf>,
    /// Jars put on the class path after the folder.
    pub tail_jars: Vec<PathBuf>,
    /// System properties for the bridge.
    pub properties: Vec<(String, String)>,
    /// Extra JVM options.
    pub args: Vec<String>,
}

/// Options every JVM of the bridge starts with.
pub const BASE_ARGS: [&str; 4] = [
    "--enable-native-access=ALL-UNNAMED",
    // The bridge adds the members plugins expect to Minecraft classes before they load.
    "--add-opens=java.base/java.lang=ALL-UNNAMED",
    // The bridge hands the keys of ciphers that plugins make to Rust.
    "--add-opens=java.base/javax.crypto=ALL-UNNAMED",
    "--add-opens=java.base/com.sun.crypto.provider=ALL-UNNAMED",
];

type CreateVm = unsafe extern "system" fn(*mut *mut JavaVM, *mut *mut c_void, *mut c_void) -> jint;

impl JvmConfig {
    /// The Java home of the settings or the one found on this system.
    pub fn home(&self) -> Option<PathBuf> {
        static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
        self.java_home
            .clone()
            .or_else(|| FOUND.get_or_init(detect_java_home).clone())
    }

    /// Puts the options that save memory ahead of the options of the settings.
    pub fn add_defaults(&mut self) {
        let release = self
            .home()
            .and_then(|home| std::fs::read_to_string(home.join("release")).ok());
        if release.is_some_and(|text| plain_hotspot(&text)) {
            let own = defaults(&self.args);
            self.args.splice(0..0, own);
        }
    }

    /// Every jar of the class path in its order.
    pub fn jars(&self) -> Result<Vec<PathBuf>> {
        let dir = &self.libraries;
        let mut jars: Vec<PathBuf> = std::fs::read_dir(dir)
            .with_context(|| format!("missing bridge libraries at {}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "jar"))
            .collect();
        if jars.is_empty() {
            bail!("no jars in {}", dir.display());
        }
        jars.sort();
        jars.splice(0..0, self.extra_jars.iter().cloned());
        jars.extend(self.tail_jars.iter().cloned());
        Ok(jars)
    }

    /// The class path as Java reads it.
    pub fn class_path(&self) -> Result<String> {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let jars = self.jars()?;
        let names: Vec<String> = jars.iter().map(|p| p.display().to_string()).collect();
        Ok(names.join(sep))
    }
}

// Tells from the release file of a Java home whether it knows the options below.
fn plain_hotspot(release: &str) -> bool {
    let value = |key: &str| {
        release
            .lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.trim().trim_matches('"'))
    };
    let major = value("JAVA_VERSION").and_then(|v| v.split(['.', '-', '+']).next()?.parse().ok());
    major.is_some_and(|major: u32| major >= 25)
        && value("GRAALVM_VERSION").is_none()
        && value("JVM_VARIANT").is_none_or(|v| v.eq_ignore_ascii_case("hotspot"))
}

// An option of the settings turns off every default it touches.
fn defaults(args: &[String]) -> Vec<String> {
    let named = |name: &str| args.iter().any(|a| a.contains(name));
    let mut out = Vec::new();
    let mut add = |names: &[&str], options: &[&str]| {
        if !names.iter().any(|n| named(n)) {
            out.extend(options.iter().map(|o| (*o).to_owned()));
        }
    };
    add(
        &["UseCompactObjectHeaders"],
        &["-XX:+UseCompactObjectHeaders"],
    );
    // The heap shrinks again after busy times.
    add(
        &["HeapFreeRatio"],
        &["-XX:MinHeapFreeRatio=15", "-XX:MaxHeapFreeRatio=30"],
    );
    add(
        &["G1PeriodicGCInterval"],
        &["-XX:G1PeriodicGCInterval=300000"],
    );
    if cfg!(target_os = "linux") {
        add(
            &["TrimNativeHeapInterval"],
            &["-XX:TrimNativeHeapInterval=60000"],
        );
    }
    out
}

/// The java program of a Java home.
pub fn launcher(home: &Path) -> PathBuf {
    home.join("bin")
        .join(if cfg!(windows) { "java.exe" } else { "java" })
}

// Follows java on the path to a Java home without running it.
fn home_on_path() -> Option<PathBuf> {
    let name = if cfg!(windows) { "java.exe" } else { "java" };
    let paths = std::env::var_os("PATH")?;
    let first = std::env::split_paths(&paths)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())?;
    let real = if cfg!(windows) {
        first
    } else {
        first.canonicalize().ok()?
    };
    let home = real.parent()?.parent()?.to_path_buf();
    library_path(&home).is_file().then_some(home)
}

fn detect_java_home() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("JAVA_HOME") {
        return Some(h.into());
    }
    if let Some(home) = home_on_path() {
        return Some(home);
    }
    // Ask the java launcher on PATH for its home.
    let out = Command::new("java")
        .args(["-XshowSettings:properties", "-version"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    text.lines()
        .find_map(|l| l.trim().strip_prefix("java.home = "))
        .map(|h| PathBuf::from(h.trim()))
}

/// The JVM library of a Java home.
pub fn library_path(home: &Path) -> PathBuf {
    if cfg!(windows) {
        home.join("bin/server/jvm.dll")
    } else if cfg!(target_os = "macos") {
        home.join("lib/server/libjvm.dylib")
    } else {
        home.join("lib/server/libjvm.so")
    }
}

// Throws the pending Java exception as a Rust error.
unsafe fn check(env: *mut JNIEnv, what: &str) -> Result<()> {
    let f = unsafe { (**env).v1_2 };
    if unsafe { (f.ExceptionCheck)(env) } {
        unsafe {
            (f.ExceptionDescribe)(env);
            (f.ExceptionClear)(env);
        }
        bail!("Java exception during {what}");
    }
    Ok(())
}

// Loads the launcher library that Java agents need on Windows.
fn load_launcher(home: &Path) {
    if !cfg!(windows) {
        return;
    }
    let path = home.join("bin").join("jli.dll");
    match unsafe { libloading::Library::new(&path) } {
        Ok(lib) => std::mem::forget(lib),
        Err(e) => tracing::debug!("{} did not load, {e}", path.display()),
    }
}

/// Creates the JVM on this thread and calls the bridge bootstrap.
pub(crate) fn start(config: &JvmConfig, table: &'static NativeTable) -> Result<()> {
    let home = config
        .home()
        .context("no Java found, set java_home or JAVA_HOME")?;
    let lib_path = library_path(&home);
    load_launcher(&home);
    // The library stays loaded for the life of the process.
    let lib = Box::leak(Box::new(
        unsafe { libloading::Library::new(&lib_path) }
            .with_context(|| format!("loading {}", lib_path.display()))?,
    ));
    let create: libloading::Symbol<CreateVm> = unsafe { lib.get(b"JNI_CreateJavaVM\0") }?;

    let mut opts: Vec<CString> = vec![CString::new(format!(
        "-Djava.class.path={}",
        config.class_path()?
    ))?];
    for a in BASE_ARGS {
        opts.push(CString::new(a)?);
    }
    for (k, v) in &config.properties {
        opts.push(CString::new(format!("-D{k}={v}"))?);
    }
    for a in &config.args {
        opts.push(CString::new(a.as_str())?);
    }
    let mut raw: Vec<JavaVMOption> = opts
        .iter()
        .map(|o| JavaVMOption {
            optionString: o.as_ptr().cast_mut(),
            extraInfo: std::ptr::null_mut(),
        })
        .collect();
    let mut args = JavaVMInitArgs {
        version: JNI_VERSION_21,
        nOptions: raw.len() as jint,
        options: raw.as_mut_ptr(),
        ignoreUnrecognized: false,
    };
    let mut vm: *mut JavaVM = std::ptr::null_mut();
    let mut env: *mut c_void = std::ptr::null_mut();
    let rc = unsafe { create(&mut vm, &mut env, (&mut args as *mut JavaVMInitArgs).cast()) };
    if rc != JNI_OK {
        bail!("JNI_CreateJavaVM failed with {rc}");
    }
    let env: *mut JNIEnv = env.cast();
    let f = unsafe { (**env).v1_2 };
    let class = unsafe { (f.FindClass)(env, c"dev/magnetite/bridge/Bootstrap".as_ptr()) };
    unsafe { check(env, "finding the bridge bootstrap") }?;
    let init = unsafe { (f.GetStaticMethodID)(env, class, c"init".as_ptr(), c"(JI)V".as_ptr()) };
    unsafe { check(env, "looking up Bootstrap.init") }?;
    let args = [
        jvalue {
            j: table as *const NativeTable as i64,
        },
        jvalue {
            i: table.abi_version as i32,
        },
    ];
    unsafe { (f.CallStaticVoidMethodA)(env, class, init, args.as_ptr()) };
    unsafe { check(env, "Bootstrap.init") }?;
    tracing::info!("Java bridge started with {}", home.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_java_gets_the_defaults() {
        assert!(plain_hotspot(
            "IMPLEMENTOR=\"A\"\nJAVA_VERSION=\"25.0.3\"\n"
        ));
        assert!(plain_hotspot(
            "JAVA_VERSION=\"26\"\nJVM_VARIANT=\"Hotspot\"\n"
        ));
        assert!(!plain_hotspot("JAVA_VERSION=\"21.0.4\"\n"));
        assert!(!plain_hotspot(
            "JAVA_VERSION=\"25.0.1\"\nGRAALVM_VERSION=\"25\"\n"
        ));
        assert!(!plain_hotspot(
            "JAVA_VERSION=\"25\"\nJVM_VARIANT=\"Openj9\"\n"
        ));
        assert!(!plain_hotspot(""));
    }

    #[test]
    fn an_option_of_the_settings_wins_over_a_default() {
        let args = |all: &[&str]| -> Vec<String> { all.iter().map(|a| (*a).to_owned()).collect() };
        let all = defaults(&args(&["-Xmx2G"]));
        assert!(all.contains(&"-XX:+UseCompactObjectHeaders".to_owned()));
        assert!(all.contains(&"-XX:MaxHeapFreeRatio=30".to_owned()));
        let some = defaults(&args(&[
            "-XX:-UseCompactObjectHeaders",
            "-XX:MinHeapFreeRatio=50",
        ]));
        assert!(
            !some
                .iter()
                .any(|a| a.contains("Compact") || a.contains("FreeRatio"))
        );
    }
}
