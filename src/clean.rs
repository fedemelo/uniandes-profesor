//! Deletes what LaTeX leaves behind, and nothing else.
//!
//! Extensions alone can't decide: `.out` is hyperref's bookmarks file but also a test case's
//! expected output. A byproduct is only deleted next to a `.log` that TeX wrote for that document.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use anyhow::Result;
use walkdir::{DirEntry, WalkDir};

use crate::files::{PRIVATE_DIR, has_extension};

const BYPRODUCT_EXTENSIONS: [&str; 18] = [
    "aux",
    "bbl",
    "bcf",
    "blg",
    "fdb_latexmk",
    "fls",
    "glg",
    "glo",
    "gls",
    "ist",
    "listing",
    "lof",
    "lot",
    "out",
    "run.xml",
    "synctex.gz",
    "toc",
    "log",
];
const SKIPPED_DIRS: [&str; 4] = [".git", PRIVATE_DIR, "student-submissions", "autograder"];

/// Cleans everything under `root` and returns how many files and directories it deleted.
pub fn clean(root: &Path) -> Result<usize> {
    let is_kept = |entry: &DirEntry| {
        let skipped = SKIPPED_DIRS.iter().any(|name| entry.file_name() == *name);
        !(entry.depth() > 0 && entry.file_type().is_dir() && skipped)
    };
    let entries =
        WalkDir::new(root).into_iter().filter_entry(is_kept).collect::<Result<Vec<_>, _>>()?;

    let mut removed = 0;
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy();
        if entry.file_type().is_dir() && name.starts_with("_minted-") && path.exists() {
            fs::remove_dir_all(path)?;
            removed += 1;
        } else if has_extension(path, "log") && path.exists() && is_tex_log(path)? {
            for extension in BYPRODUCT_EXTENSIONS {
                let byproduct = path.with_extension(extension);
                if byproduct.is_file() {
                    fs::remove_file(byproduct)?;
                    removed += 1;
                }
            }
        }
    }
    Ok(removed)
}

/// TeX logs open with a line such as "This is pdfTeX, Version 3.14...".
fn is_tex_log(path: &Path) -> Result<bool> {
    let mut start = Vec::new();
    File::open(path)?.take(40).read_to_end(&mut start)?;
    let start = String::from_utf8_lossy(&start);
    Ok(start.starts_with("This is ") && start.contains("TeX"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_tex_byproducts_but_keeps_expected_outputs() {
        let tmp = tempfile::tempdir().unwrap();
        for (name, content) in [
            ("doc.log", "This is pdfTeX, Version 3\n"),
            ("doc.out", "bookmarks"),
            ("doc.pdf", "pdf"),
            ("case_01.out", "42\n"),
            ("server.log", "other log\n"),
            ("server.out", "data"),
        ] {
            fs::write(tmp.path().join(name), content).unwrap();
        }

        let removed = clean(tmp.path()).unwrap();

        assert_eq!(removed, 2);
        let mut left: Vec<_> = fs::read_dir(tmp.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["case_01.out", "doc.pdf", "server.log", "server.out"]);
    }
}
