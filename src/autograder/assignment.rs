//! A graded assignment: its folder, reference solution, and the shape of its input.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::Deserialize;

use crate::course::load_toml;
use crate::files::PRIVATE_DIR;

static HOMEWORK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d+)-").expect("the homework pattern is valid"));
static PROJECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^parte-(\d+)$").expect("the project pattern is valid"));

#[derive(Debug, Clone)]
pub struct Assignment {
    pub slug: String,
    directory: PathBuf,
    reference_solution: PathBuf,
    pub grading: Grading,
}

/// An assignment's optional `grading.toml`, which describes its input to the autograder.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grading {
    /// Set only when the assignment states a complexity requirement.
    pub complexity: Option<ComplexityInput>,
    pub cases: Option<CaseShape>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComplexityInput {
    /// A large test case, scaled down to build inputs of every size.
    seed_case: String,
    scaler: Scaler,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Scaler {
    /// For cases of three lines, `n`, `n` values and a line of bounds: keeps the first values.
    TruncateArray,
    /// For cases of one line, a permutation: keeps the values up to the size, in order. A size
    /// beyond the seed's gives the whole seed.
    RestrictPermutation,
}

/// How many lines one case spans in a file with several.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseShape {
    lines: usize,
    /// The position, from 0, of a number in the case's first line that says how many more follow.
    extra_lines_field: Option<usize>,
}

impl CaseShape {
    pub fn line_count(&self, first_line: &str) -> Result<usize> {
        let Some(field) = self.extra_lines_field else {
            return Ok(self.lines);
        };
        let extra: usize = first_line
            .split_whitespace()
            .nth(field)
            .and_then(|number| number.parse().ok())
            .with_context(|| format!("no line count in field {field} of '{first_line}'"))?;
        Ok(self.lines + extra)
    }
}

impl Scaler {
    fn scale(self, seed: &str, size: usize) -> Result<String> {
        let mut lines = seed.lines().skip(1);
        let mut next_line = || lines.next().context("the seed case is too short");
        match self {
            Self::TruncateArray => {
                next_line()?;
                let values: Vec<&str> = next_line()?.split_whitespace().collect();
                let bounds = next_line()?;
                let kept = values.get(..size).with_context(|| {
                    format!("size {size} exceeds the seed case's {}", values.len())
                })?;
                Ok(format!("1\n{size}\n{}\n{bounds}\n", kept.join(" ")))
            }
            Self::RestrictPermutation => {
                let mut kept = Vec::new();
                for value in next_line()?.split_whitespace() {
                    if value.parse::<usize>()? <= size {
                        kept.push(value);
                    }
                }
                Ok(format!("1\n{}\n", kept.join(" ")))
            }
        }
    }
}

impl Assignment {
    /// Finds an assignment: `parte-N` is a project part under `proyectos/`, `N-nombre` a homework.
    pub fn find(slug: &str, offering_root: &Path) -> Result<Self> {
        let (directory, reference_solution) = if let Some(part) = PROJECT.captures(slug) {
            let solution = format!("solucion/ProblemaP{}.py", &part[1]);
            (offering_root.join("proyectos").join(slug), solution)
        } else if let Some(homework) = HOMEWORK.captures(slug) {
            let solution = format!("solucion_tarea_{}.py", &homework[1]);
            (offering_root.join("homework").join(slug), solution)
        } else {
            bail!("'{slug}' is neither a homework (N-nombre) nor a project part (parte-N)");
        };
        if !directory.is_dir() {
            bail!("no such assignment: {}", directory.display());
        }
        let grading_path = directory.join("grading.toml");
        let grading =
            if grading_path.is_file() { load_toml(&grading_path)? } else { Grading::default() };
        Ok(Self {
            slug: slug.to_owned(),
            reference_solution: directory.join(reference_solution),
            directory,
            grading,
        })
    }

    /// Where everything about the students' work goes, which offerings must keep out of git.
    pub fn students_dir(&self) -> PathBuf {
        self.directory.join(PRIVATE_DIR)
    }

    pub fn tests_dir(&self) -> PathBuf {
        self.directory.join("tests")
    }

    pub fn reference_solution(&self) -> Result<&Path> {
        if !self.reference_solution.is_file() {
            bail!("no reference solution at {}", self.reference_solution.display());
        }
        Ok(&self.reference_solution)
    }

    /// Builds the assignment's input at each size.
    pub fn scaled_inputs(
        &self,
        input: &ComplexityInput,
        sizes: &[usize],
    ) -> Result<Vec<(usize, Vec<u8>)>> {
        let seed_path = self.tests_dir().join(&input.seed_case);
        let seed = fs::read_to_string(&seed_path)
            .with_context(|| format!("can't read seed case {}", seed_path.display()))?;
        sizes
            .iter()
            .map(|&size| Ok((size, input.scaler.scale(&seed, size)?.into_bytes())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_homework_and_project_parts() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("homework/2-x")).unwrap();
        fs::create_dir_all(root.path().join("proyectos/parte-1")).unwrap();

        let homework = Assignment::find("2-x", root.path()).unwrap();
        let part = Assignment::find("parte-1", root.path()).unwrap();

        assert!(homework.reference_solution.ends_with("homework/2-x/solucion_tarea_2.py"));
        assert!(part.reference_solution.ends_with("parte-1/solucion/ProblemaP1.py"));
        assert!(homework.grading.complexity.is_none());
        assert!(Assignment::find("x", root.path()).is_err());
        assert!(Assignment::find("3-missing", root.path()).is_err());
    }

    #[test]
    fn reads_the_input_shape_from_grading_toml() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("homework/2-x");
        fs::create_dir_all(&directory).unwrap();
        let toml = "[complexity]\nseed_case = \"case_1.in\"\nscaler = \"truncate-array\"\n";
        fs::write(directory.join("grading.toml"), toml).unwrap();

        let assignment = Assignment::find("2-x", root.path()).unwrap();

        assert!(assignment.grading.complexity.is_some());
        assert!(assignment.grading.cases.is_none());
    }

    #[test]
    fn truncating_an_array_keeps_its_first_values() {
        let seed = "1\n5\n1 2 3 4 5\n0 10\n";

        let scaled = Scaler::TruncateArray.scale(seed, 3).unwrap();

        assert_eq!(scaled, "1\n3\n1 2 3\n0 10\n");
        assert!(Scaler::TruncateArray.scale(seed, 10).is_err());
    }

    #[test]
    fn restricting_a_permutation_keeps_the_seed_order() {
        let seed = "1\n3 5 1 4 2\n";
        let scale = |size| Scaler::RestrictPermutation.scale(seed, size).unwrap();

        assert_eq!(scale(3), "1\n3 1 2\n");
        assert_eq!(scale(10), seed);
    }
}
