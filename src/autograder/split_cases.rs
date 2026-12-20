//! Splits a file with many cases into one fixture per case, so each passes or fails on its own.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};

use super::assignment::CaseShape;

/// Splits the input (a case count, then the cases) and its expected output, one line per case, into
/// standalone single-case pairs.
pub fn split(cases: &str, expected: &str, shape: &CaseShape) -> Result<Vec<(String, String)>> {
    let mut lines = cases.trim_matches('\n').lines();
    let total: usize = lines
        .next()
        .context("the input is empty")?
        .trim()
        .parse()
        .context("the input must start with its number of cases")?;
    let lines: Vec<&str> = lines.collect();
    let answers: Vec<&str> = expected.trim_matches('\n').lines().collect();
    ensure!(
        answers.len() == total,
        "the input declares {total} cases but the expected output has {} lines",
        answers.len()
    );

    let mut rest = lines.as_slice();
    let mut pairs = Vec::with_capacity(total);
    for (index, answer) in answers.iter().enumerate() {
        let past_end = || format!("case {} runs past the end of the input", index + 1);
        let length = shape.line_count(rest.first().with_context(past_end)?)?;
        let case = rest.get(..length).with_context(past_end)?;
        rest = &rest[length..];
        pairs.push((format!("1\n{}\n", case.join("\n")), format!("{answer}\n")));
    }
    ensure!(rest.is_empty(), "{} lines left over after the {total} declared cases", rest.len());
    Ok(pairs)
}

/// Writes the pairs as `case_<prefix>_NNNN.in` and `.out`.
pub fn write_fixtures(pairs: &[(String, String)], tests_dir: &Path, prefix: &str) -> Result<()> {
    fs::create_dir_all(tests_dir)?;
    let width = pairs.len().to_string().len();
    for (index, (input, expected)) in pairs.iter().enumerate() {
        let stem = format!("case_{prefix}_{:0width$}", index + 1);
        fs::write(tests_dir.join(format!("{stem}.in")), input)?;
        fs::write(tests_dir.join(format!("{stem}.out")), expected)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO_CASES: &str = "2\n2 2 1\n1 1\n1 1 2 2\n1 3 0\n5\n";

    fn header_declares_extra_lines() -> CaseShape {
        toml::from_str("lines = 2\nextra_lines_field = 2").unwrap()
    }

    fn pair(input: &str, expected: &str) -> (String, String) {
        (input.to_owned(), expected.to_owned())
    }

    #[test]
    fn each_case_becomes_a_standalone_input() {
        let pairs = split(TWO_CASES, "2\nNO EXISTE\n", &header_declares_extra_lines()).unwrap();

        assert_eq!(
            pairs,
            [pair("1\n2 2 1\n1 1\n1 1 2 2\n", "2\n"), pair("1\n1 3 0\n5\n", "NO EXISTE\n")]
        );
    }

    #[test]
    fn each_line_can_be_one_case() {
        let one_line: CaseShape = toml::from_str("lines = 1").unwrap();

        let pairs = split("2\n2 1 3\n1 2\n", "2\n2\n", &one_line).unwrap();

        assert_eq!(pairs, [pair("1\n2 1 3\n", "2\n"), pair("1\n1 2\n", "2\n")]);
    }

    #[test]
    fn inconsistent_files_are_rejected() {
        let leftover = format!("{TWO_CASES}1 1 0\n0\n");
        for (reason, cases, expected) in [
            ("different case counts", TWO_CASES, "2\n"),
            ("lines left over", &leftover, "2\nNO EXISTE\n"),
            ("a case past the end", "1\n2 2 3\n1 1\n1 1 2 2\n", "0\n"),
        ] {
            assert!(split(cases, expected, &header_declares_extra_lines()).is_err(), "{reason}");
        }
    }
}
