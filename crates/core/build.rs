//! Puts the translations into the program.

use std::{env, error::Error, fmt::Write, fs, path::PathBuf};

const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../translations");

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed={FOLDER}");
    let mut paths = fs::read_dir(FOLDER)?
        .map(|entry| Ok(fs::canonicalize(entry?.path())?))
        .collect::<Result<Vec<PathBuf>, Box<dyn Error>>>()?;
    paths.sort();

    let mut code = "&[".to_owned();
    for path in paths {
        let locale = path.file_stem().unwrap_or_default().to_string_lossy();
        // As text, `{:?}` writes a valid Rust string for any path.
        let path = path.to_string_lossy();
        write!(code, "({locale:?}, include_str!({path:?})),")?;
    }
    code.push(']');
    fs::write(
        PathBuf::from(env::var("OUT_DIR")?).join("translations.rs"),
        code,
    )?;
    Ok(())
}
