#![allow(dead_code)]
use std::path::PathBuf;

pub fn oracle_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../generated/oracle/worldgen")
}

// Reads an oracle file or reports that the test is skipped.
pub fn read_oracle(name: &str) -> Option<String> {
    let p = oracle_dir().join(name);
    match std::fs::read_to_string(&p) {
        Ok(s) => Some(s),
        Err(_) => {
            magnetite_data::skip_test(&format!(
                "{} is missing, run cargo xtask fixtures",
                p.display()
            ));
            None
        }
    }
}

pub fn read_oracle_bytes(name: &str) -> Option<Vec<u8>> {
    let p = oracle_dir().join(name);
    match std::fs::read(&p) {
        Ok(s) => Some(s),
        Err(_) => {
            magnetite_data::skip_test(&format!(
                "{} is missing, run cargo xtask fixtures",
                p.display()
            ));
            None
        }
    }
}

pub fn float_bits(bits: &str) -> f32 {
    f32::from_bits(bits.parse::<i32>().expect("float bits") as u32)
}

pub fn double_bits(bits: &str) -> f64 {
    f64::from_bits(bits.parse::<i64>().expect("double bits") as u64)
}

pub const SEEDS: [i64; 3] = [0, 12345, -7242911342975122821];
