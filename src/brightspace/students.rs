//! Keeps past students out of what gets published.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::course::Offering;
use crate::files::{PRIVATE_DIR, sorted_entries};

#[derive(Debug, Deserialize)]
struct Student {
    #[serde(rename = "codigo")]
    code: String,
    #[serde(rename = "usuario")]
    username: String,
    #[serde(rename = "nombre")]
    name: String,
}

#[derive(Debug, Default)]
pub struct Students {
    count: usize,
    /// Codes, usernames and names, normalized.
    identifiers: Vec<String>,
}

impl Students {
    /// The students of every semester of every course in the repository.
    pub fn of_every_offering(offering: &Offering) -> Result<Self> {
        let repository =
            offering.root.ancestors().nth(2).context("an offering is <course>/<semester>/")?;
        let mut students = Self::default();
        for course in sorted_entries(repository)?.iter().filter(|path| path.is_dir()) {
            for semester in sorted_entries(course)?.iter().filter(|path| path.is_dir()) {
                let roster = semester.join(PRIVATE_DIR).join("estudiantes.csv");
                if roster.is_file() {
                    students.add(&roster)?;
                }
            }
        }
        Ok(students)
    }

    pub fn count(&self) -> usize {
        self.count
    }

    fn add(&mut self, roster: &Path) -> Result<()> {
        let text = fs::read_to_string(roster)?;
        for student in csv::Reader::from_reader(text.as_bytes()).deserialize() {
            let Student { code, username, name } =
                student.with_context(|| format!("invalid roster {}", roster.display()))?;
            self.count += 1;
            let identifiers = [code, username, name].map(|text| normalize(&text));
            self.identifiers.extend(identifiers.into_iter().filter(|text| !text.is_empty()));
        }
        Ok(())
    }

    /// Fails if `text`, found in `source`, identifies a student.
    pub fn ensure_unmentioned(&self, text: &str, source: &str) -> Result<()> {
        let text = normalize(text);
        match self.identifiers.iter().find(|identifier| has_word(&text, identifier)) {
            Some(identifier) => bail!("{source} mentions a past student: {identifier}"),
            None => Ok(()),
        }
    }
}

/// Fails if a file is inside a students' directory, even through a symbolic link.
pub fn ensure_public(path: &Path) -> Result<()> {
    let real = path.canonicalize().with_context(|| format!("no such file: {}", path.display()))?;
    if real.components().any(|component| component.as_os_str() == PRIVATE_DIR) {
        bail!("{} is student data: it is inside a {PRIVATE_DIR}/ folder", path.display());
    }
    Ok(())
}

/// Lowercase, without accents, and with single spaces, so a name matches however it is typed.
fn normalize(text: &str) -> String {
    let unaccented: String = text
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'ï' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            'ñ' => 'n',
            other => other,
        })
        .collect();
    unaccented.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `word` appears in `text` without being part of a longer word or number.
fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + word.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_matches_however_it_is_typed() {
        for text in ["ANA PÉREZ  GÓMEZ", "ana pe\u{301}rez go\u{301}mez", "Ana Perez\nGomez."] {
            assert!(has_word(&normalize(text), "ana perez gomez"), "{text:?}");
        }
    }

    #[test]
    fn a_code_inside_a_longer_number_is_not_a_student() {
        assert!(has_word("nota de 203012345: 5", "203012345"));
        assert!(!has_word("12030123456", "203012345"));
    }
}
