//! What exams and pre-parciales share: finding question files and reading their scores.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;

use crate::course::Offering;
use crate::files::{file_name, sorted_entries};

/// `\question{N}`, `\gridquestion{N}` or `\namedgridquestion{N}`; N is empty for an unscored question.
static SCORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:named)?(?:grid)?question\{(\d*)\}").expect("the score pattern is valid")
});
static INPUT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\input\{([^}]+)\}").expect("the input pattern is valid"));

/// The `\input` path of the question bank's optional `preamble.tex`.
pub fn find_preamble(questions_dir: &Path, offering: &Offering) -> Result<Option<String>> {
    let preamble = questions_dir.join("preamble.tex");
    if preamble.is_file() { offering.tex_path(&preamble).map(Some) } else { Ok(None) }
}

/// The question directories (`q1`, `q2`, ...) of a bank, sorted by name.
pub fn find_question_dirs(questions_dir: &Path) -> Result<Vec<PathBuf>> {
    let found: Vec<PathBuf> = sorted_entries(questions_dir)?
        .into_iter()
        .filter(|path| path.is_dir() && file_name(path).starts_with('q'))
        .collect();
    if found.is_empty() {
        bail!("no question directories (q*/) in {}", questions_dir.display());
    }
    Ok(found)
}

/// The score (décimas) every variant of a question shares, or `None` for an unscored question.
/// Students must not get different point values for the same question.
pub fn common_score<'a>(
    slot_name: &str,
    variants: impl IntoIterator<Item = &'a String>,
    offering: &Offering,
) -> Result<Option<u32>> {
    let scores = variants
        .into_iter()
        .map(|path| Ok((path, extract_score(path, offering)?)))
        .collect::<Result<Vec<_>>>()?;
    let first = scores.first().and_then(|(_, score)| *score);
    if scores.iter().any(|(_, score)| *score != first) {
        let details: Vec<String> = scores
            .iter()
            .map(|(path, score)| {
                let score = score.map_or_else(|| "unscored".to_owned(), |score| score.to_string());
                format!("{path}={score}")
            })
            .collect();
        bail!(
            "all variants of {slot_name} must have the same score, found: {}",
            details.join(", ")
        );
    }
    Ok(first)
}

/// Reads a question file's score, following one `\input` if the variant delegates to another file.
fn extract_score(variant: &str, offering: &Offering) -> Result<Option<u32>> {
    let path = offering.root.join(variant);
    let content =
        fs::read_to_string(&path).with_context(|| format!("can't read {}", path.display()))?;
    if let Some(score) = find_score(&content) {
        return score;
    }
    let delegated = INPUT.captures(&content).and_then(|input| {
        let name = input[1].strip_suffix(".tex").unwrap_or(&input[1]);
        offering.find_tex(&format!("{name}.tex"))
    });
    if let Some(path) = delegated {
        if let Some(score) = find_score(&fs::read_to_string(path)?) {
            return score;
        }
    }
    bail!("no \\question{{N}}, \\gridquestion{{N}} or \\namedgridquestion{{N}} in {variant}")
}

fn find_score(content: &str) -> Option<Result<Option<u32>>> {
    let digits = &SCORE.captures(content)?[1];
    if digits.is_empty() {
        return Some(Ok(None));
    }
    Some(digits.parse().map(Some).context("invalid score"))
}
