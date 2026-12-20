//! Records what produced a result, to answer later why a submission got the grade it did.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Result;
use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use super::sandbox::IMAGE;
use crate::course::base_root;
use crate::files::file_name;

#[derive(Debug, Serialize)]
pub struct Provenance {
    generated_at: String,
    homework: String,
    submissions: Source,
    autograder_git_commit: GitState,
    docker_image: Image,
    params: Value,
}

#[derive(Debug, Serialize)]
struct Source {
    name: String,
    sha256: String,
}

#[derive(Debug, Serialize)]
struct GitState {
    commit: Option<String>,
    dirty: Option<bool>,
}

#[derive(Debug, Serialize)]
struct Image {
    tag: &'static str,
    id: Option<String>,
}

impl Provenance {
    /// `params` holds the parameters that shaped the grading, such as timeouts.
    pub fn collect(slug: &str, source: &Path, params: Value) -> Result<Self> {
        Ok(Self {
            generated_at: Timestamp::now().to_string(),
            homework: slug.to_owned(),
            submissions: Source { name: file_name(source), sha256: hash(source)? },
            autograder_git_commit: GitState {
                commit: stdout_of("git", &["rev-parse", "HEAD"]),
                dirty: stdout_of("git", &["status", "--porcelain"]).map(|s| !s.is_empty()),
            },
            docker_image: Image {
                tag: IMAGE,
                id: stdout_of("docker", &["image", "ls", "--quiet", "--no-trunc", IMAGE]),
            },
            params,
        })
    }
}

/// Hashes a zip, or every file of a folder (its relative path, then its content) in a stable order.
fn hash(source: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    if source.is_dir() {
        let mut files: Vec<PathBuf> = Vec::new();
        for entry in WalkDir::new(source) {
            let entry = entry?;
            if entry.file_type().is_file() {
                files.push(entry.into_path());
            }
        }
        files.sort();
        for file in files {
            hasher.update(file.strip_prefix(source)?.as_os_str().as_encoded_bytes());
            io::copy(&mut File::open(file)?, &mut hasher)?;
        }
    } else {
        io::copy(&mut File::open(source)?, &mut hasher)?;
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// A command's trimmed output when run in this repository, or `None` if it fails: missing
/// provenance shouldn't cost the results.
fn stdout_of(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).current_dir(base_root()).output().ok()?;
    let text = output.status.success().then_some(output.stdout)?;
    Some(String::from_utf8_lossy(&text).trim().to_owned())
}
