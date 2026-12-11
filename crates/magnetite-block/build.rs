// Turns the extracted redstone data into a static table.

use std::path::{Path, PathBuf};

fn missing(path: &Path) -> ! {
    panic!(
        "\n\nmissing or unreadable {}\nRun `cargo xtask extract --jar <path-to-26.3-server.jar>` first.\n\n",
        path.display()
    )
}

fn field<'a>(path: &Path, name: &str, v: &'a serde_json::Value, key: &str) -> &'a str {
    v[key]
        .as_str()
        .unwrap_or_else(|| panic!("{} has no string {key} for {name}", path.display()))
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../generated/extracted");
    let path = root.join("redstone_data.json");
    println!("cargo:rerun-if-changed={}", path.display());
    let bytes = std::fs::read(&path).unwrap_or_else(|_| missing(&path));
    let Ok(serde_json::Value::Object(map)) = serde_json::from_slice(&bytes) else {
        missing(&path)
    };
    let mut out = String::from("pub static BLOCK_DATA: &[(&str, &str, &str)] = &[\n");
    for (name, v) in &map {
        let i = field(&path, name, v, "instrument");
        let p = field(&path, name, v, "push");
        out.push_str(&format!("    ({name:?}, {i:?}, {p:?}),\n"));
    }
    out.push_str("];\n");
    let dest = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("redstone_data.rs");
    std::fs::write(dest, out).unwrap();
}
