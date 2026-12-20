use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use crate::files::{file_name, has_extension, sorted_entries};

#[derive(Debug, Clone)]
pub struct TestCase {
    pub name: String,
    pub input: Vec<u8>,
    pub expected: Vec<u8>,
}

impl TestCase {
    /// Whether a program's output matches, ignoring trailing whitespace and blank lines at the end.
    pub fn accepts(&self, output: &[u8]) -> bool {
        normalize(output) == normalize(&self.expected)
    }
}

/// Loads every `case_*.in` with its `.out`, sorted by name.
pub fn load(tests_dir: &Path) -> Result<Vec<TestCase>> {
    if !tests_dir.is_dir() {
        return Ok(Vec::new());
    }
    let read =
        |path: &Path| fs::read(path).with_context(|| format!("can't read {}", path.display()));
    sorted_entries(tests_dir)?
        .iter()
        .filter(|path| file_name(path).starts_with("case_") && has_extension(path, "in"))
        .map(|path| {
            Ok(TestCase {
                name: file_name(&path.with_extension("")),
                input: read(path)?,
                expected: read(&path.with_extension("out"))?,
            })
        })
        .collect()
}

fn normalize(output: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(output);
    text.trim_matches('\n').lines().map(|line| line.trim_end().to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_trailing_whitespace_per_line() {
        assert_eq!(normalize(b"5 \n6\t\n"), normalize(b"5\n6\n"));
    }

    #[test]
    fn ignores_trailing_blank_lines() {
        assert_eq!(normalize(b"5\n6\n\n\n"), normalize(b"5\n6\n"));
    }

    #[test]
    fn distinguishes_actually_different_output() {
        assert_ne!(normalize(b"5\n6\n"), normalize(b"5\n7\n"));
    }
}
