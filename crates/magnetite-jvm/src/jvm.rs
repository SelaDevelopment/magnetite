use crate::table::NativeTable;
use anyhow::{Context, Result, bail};
use jni_sys::{JNI_OK, JNI_VERSION_21, JNIEnv, JavaVM, JavaVMInitArgs, JavaVMOption, jint, jvalue};
use std::ffi::{CString, c_void};
use std::path::{Path, PathBuf};
use std::process::Command;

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

type CreateVm = unsafe extern "system" fn(*mut *mut JavaVM, *mut *mut c_void, *mut c_void) -> jint;

fn detect_java_home() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("JAVA_HOME") {
        return Some(h.into());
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

fn library_path(home: &Path) -> PathBuf {
    if cfg!(windows) {
        home.join("bin/server/jvm.dll")
    } else if cfg!(target_os = "macos") {
        home.join("lib/server/libjvm.dylib")
    } else {
        home.join("lib/server/libjvm.so")
    }
}

fn class_path(dir: &Path, extra: &[PathBuf], tail: &[PathBuf]) -> Result<String> {
    let mut jars: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("missing bridge libraries at {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "jar"))
        .collect();
    if jars.is_empty() {
        bail!("no jars in {}", dir.display());
    }
    jars.sort();
    jars.splice(0..0, extra.iter().cloned());
    jars.extend(tail.iter().cloned());
    let sep = if cfg!(windows) { ";" } else { ":" };
    Ok(jars
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(sep))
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
        .java_home
        .clone()
        .or_else(detect_java_home)
        .context("no Java found, set java_home or JAVA_HOME")?;
    let lib_path = library_path(&home);
    load_launcher(&home);
    // The library stays loaded for the life of the process.
    let lib = Box::leak(Box::new(
        unsafe { libloading::Library::new(&lib_path) }
            .with_context(|| format!("loading {}", lib_path.display()))?,
    ));
    let create: libloading::Symbol<CreateVm> = unsafe { lib.get(b"JNI_CreateJavaVM\0") }?;

    let mut opts: Vec<CString> = vec![
        CString::new(format!(
            "-Djava.class.path={}",
            class_path(&config.libraries, &config.extra_jars, &config.tail_jars)?
        ))?,
        CString::new("--enable-native-access=ALL-UNNAMED")?,
        // The bridge adds the members plugins expect to Minecraft classes before they load.
        CString::new("--add-opens=java.base/java.lang=ALL-UNNAMED")?,
    ];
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
