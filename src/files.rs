//! Small filesystem helpers shared across modules.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Everything about students lives in directories with this name, and nothing else does.
pub const PRIVATE_DIR: &str = "estudiantes";

/// The paths directly inside a directory, sorted.
pub fn sorted_entries(directory: &Path) -> Result<Vec<PathBuf>> {
    let mut entries = fs::read_dir(directory)
        .with_context(|| format!("can't list {}", directory.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort();
    Ok(entries)
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|found| found == extension)
}
