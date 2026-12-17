#![forbid(unsafe_code)]
#![allow(dead_code)]

//! Build script compiling `data/` TOML files into the embedded `WURDARP\0` rule pack.

#[path = "src/authoring/mod.rs"]
mod authoring;
#[path = "src/error.rs"]
mod error;
#[path = "src/model.rs"]
mod model;
#[path = "src/rulepack.rs"]
mod rulepack;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const BUILTIN_CONTENT_VERSION: &str = "2026.12.1";

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let data_dir = manifest_dir.join("data");
    let schemas_dir = manifest_dir.join("schemas");

    emit_rerun_dir(&data_dir);
    emit_rerun_dir(&schemas_dir);

    let pack_bytes = authoring::compile_rule_pack_from_dir(&data_dir, BUILTIN_CONTENT_VERSION)
        .unwrap_or_else(|err| panic!("failed to compile built-in rule pack: {err}"));

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let out_path = out_dir.join("builtin.wurda-rp");
    fs::write(&out_path, pack_bytes)
        .unwrap_or_else(|err| panic!("failed to write {}: {err}", out_path.display()));
}

fn emit_rerun_dir(dir: &Path) {
    println!("cargo:rerun-if-changed={}", dir.display());
    if let Ok(entries) = fs::read_dir(dir) {
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|x| x.path())).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                emit_rerun_dir(&path);
            } else {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }
}
