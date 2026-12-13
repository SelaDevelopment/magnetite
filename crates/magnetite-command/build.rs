use std::path::{Path, PathBuf};
use std::{env, fs};

fn missing(path: &Path) -> ! {
    panic!(
        "\n\nmissing {}\nRun `cargo xtask extract --jar <path-to-26.3-server.jar>` first.\n\n",
        path.display()
    )
}

// Embeds the vanilla command trees and the English command messages.
fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let generated = env::var("MAGNETITE_GENERATED_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| manifest.join("../../generated"));
    let trees = generated.join("extracted/commands");
    let lang = generated.join("vanilla/lang/en_us.json");
    println!("cargo:rerun-if-env-changed=MAGNETITE_GENERATED_DIR");
    println!("cargo:rerun-if-changed={}", trees.display());
    println!("cargo:rerun-if-changed={}", lang.display());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    for level in 0..=4 {
        let src = trees.join(format!("level_{level}.bin"));
        let bytes = fs::read(&src).unwrap_or_else(|_| missing(&src));
        fs::write(out.join(format!("level_{level}.bin")), bytes).unwrap();
    }
    let text = fs::read_to_string(&lang).unwrap_or_else(|_| missing(&lang));
    let all: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).unwrap();
    let keep = [
        "commands.",
        "command.",
        "argument.",
        "arguments.",
        "gameMode.",
        "chat.",
        "multiplayer.",
        "permissions.",
        "parsing.",
        "options.difficulty.",
        "entity.minecraft.",
        "item.minecraft.",
        "block.minecraft.",
    ];
    let kept: serde_json::Map<String, serde_json::Value> = all
        .into_iter()
        .filter(|(k, _)| keep.iter().any(|p| k.starts_with(p)))
        .collect();
    fs::write(out.join("lang.json"), serde_json::to_vec(&kept).unwrap()).unwrap();
}
