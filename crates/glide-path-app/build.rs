//! With the `embed-assets` feature, list every file of `assets/skin` in
//! `$OUT_DIR/embedded_skin.rs` (as `include_bytes!`), so the skin is built into the binary.

use std::error::Error;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-env-changed=CARGO_FEATURE_EMBED_ASSETS");
    if std::env::var_os("CARGO_FEATURE_EMBED_ASSETS").is_none() {
        return Ok(());
    }
    let skin = Path::new(&std::env::var("CARGO_MANIFEST_DIR")?).join("assets/skin");
    println!("cargo::rerun-if-changed={}", skin.display());
    let mut files = Vec::new();
    collect(&skin, &mut files)?;
    files.sort();
    let mut code = String::from("&[\n");
    for file in &files {
        let name = file
            .strip_prefix(&skin)?
            .to_string_lossy()
            .replace('\\', "/");
        writeln!(
            code,
            "    ({name:?}, include_bytes!({:?}).as_slice()),",
            file.display().to_string()
        )?;
    }
    code.push(']');
    let out = Path::new(&std::env::var("OUT_DIR")?).join("embedded_skin.rs");
    std::fs::write(out, code)?;
    Ok(())
}

/// Every file under `dir`.
fn collect(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), Box<dyn Error>> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}
