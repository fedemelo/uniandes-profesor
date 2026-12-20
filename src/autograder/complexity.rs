//! Flags submissions that pass the tests with the wrong asymptotic complexity.

use std::io;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};

use super::assignment::{Assignment, ComplexityInput};
use super::language::{Language, Preparation};
use super::sandbox::Sandbox;
use super::submission::Submission;

pub const DEFAULT_SIZES: [usize; 8] = [1_000, 2_000, 4_000, 8_000, 16_000, 32_000, 64_000, 100_000];
pub const RUN_TIMEOUT: Duration = Duration::from_secs(30);
/// Each size is timed this many times and the fastest counts, to remove noise.
pub const REPEATS: usize = 2;
/// How much slower than the reference, at the largest size it reaches, a submission may be.
pub const SAFETY_FACTOR: u32 = 15;
/// Keeps a very fast reference from setting an unrealistically tight threshold.
const MIN_THRESHOLD: Duration = Duration::from_secs(1);

type Inputs = [(usize, Vec<u8>)];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizePoint {
    pub size: usize,
    pub elapsed: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Flagged,
    NoCodeFile,
    UnsupportedLanguage,
    CompileError,
    /// It didn't complete even the smallest size.
    NoPoints,
    /// The check itself failed, e.g. on a Docker hiccup.
    Error,
}

impl Verdict {
    pub fn status(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Flagged => "flagged",
            Self::NoCodeFile => "no_code_file",
            Self::UnsupportedLanguage => "unsupported_language",
            Self::CompileError => "compile_error",
            Self::NoPoints => "no_points",
            Self::Error => "error",
        }
    }
}

#[derive(Debug)]
pub struct CheckedSubmission {
    pub submission: Submission,
    pub verdict: Verdict,
    pub points: Vec<SizePoint>,
    pub error: Option<String>,
}

#[derive(Debug)]
pub struct Check {
    pub sizes: Vec<usize>,
    pub threshold: Duration,
    /// The largest size the reference completed, and how long it took.
    pub reference: SizePoint,
    pub results: Vec<CheckedSubmission>,
}

/// Times the reference and every submission over growing inputs.
pub fn check(
    assignment: &Assignment,
    input: &ComplexityInput,
    submissions: &[Submission],
    sizes: &[usize],
    sandbox: &dyn Sandbox,
) -> Result<Check> {
    let mut sizes = sizes.to_vec();
    sizes.sort_unstable();
    let inputs = assignment.scaled_inputs(input, &sizes)?;
    let (_, points) = time_code(assignment.reference_solution()?, &inputs, sandbox)?;
    let reference = *points.last().context("the reference solution didn't complete any size")?;
    let limit = Limit {
        // What the reference itself reached: a submission as good as it shouldn't be flagged for
        // stopping at the same size.
        size: reference.size,
        elapsed: (reference.elapsed * SAFETY_FACTOR).max(MIN_THRESHOLD),
    };
    // One at a time, unlike grading: containers competing for the CPU would add noise to the very
    // timings this check judges.
    let results = submissions
        .iter()
        .map(|submission| check_submission(submission, &inputs, limit, sandbox))
        .collect();
    Ok(Check { sizes, threshold: limit.elapsed, reference, results })
}

#[derive(Debug, Clone, Copy)]
struct Limit {
    size: usize,
    elapsed: Duration,
}

fn check_submission(
    submission: &Submission,
    inputs: &Inputs,
    limit: Limit,
    sandbox: &dyn Sandbox,
) -> CheckedSubmission {
    let timed = match &submission.code_file {
        Some(code_file) => time_code(code_file, inputs, sandbox),
        None => Ok((Verdict::NoCodeFile, Vec::new())),
    };
    let (verdict, points, error) = match timed {
        Ok((Verdict::Ok, points)) => (judge(&points, limit), points, None),
        Ok((verdict, points)) => (verdict, points, None),
        Err(error) => (Verdict::Error, Vec::new(), Some(error.to_string())),
    };
    CheckedSubmission { submission: submission.clone(), verdict, points, error }
}

fn judge(points: &[SizePoint], limit: Limit) -> Verdict {
    match points.last() {
        None => Verdict::NoPoints,
        Some(largest) if largest.size < limit.size || largest.elapsed > limit.elapsed => {
            Verdict::Flagged
        }
        Some(_) => Verdict::Ok,
    }
}

/// Times a program at each size. The verdict is `Ok` when it could run at all.
fn time_code(
    code_file: &Path,
    inputs: &Inputs,
    sandbox: &dyn Sandbox,
) -> io::Result<(Verdict, Vec<SizePoint>)> {
    let Some(language) = Language::detect(code_file) else {
        return Ok((Verdict::UnsupportedLanguage, Vec::new()));
    };
    let workdir = tempfile::tempdir()?;
    match language.prepare(code_file, workdir.path(), sandbox)? {
        Preparation::CompileError(_) => Ok((Verdict::CompileError, Vec::new())),
        Preparation::Ready(command) => {
            let points = measure(&command, workdir.path(), inputs, sandbox)?;
            Ok((Verdict::Ok, points))
        }
    }
}

/// Stops at the first size that fails, since a larger one would only be slower.
fn measure(
    command: &[String],
    workdir: &Path,
    inputs: &Inputs,
    sandbox: &dyn Sandbox,
) -> io::Result<Vec<SizePoint>> {
    let mut points = Vec::new();
    for (size, input) in inputs {
        let mut fastest = Duration::MAX;
        for _ in 0..REPEATS {
            let outcome = sandbox.run(workdir, command, input, RUN_TIMEOUT)?;
            if !outcome.exit.is_success() {
                return Ok(points);
            }
            fastest = fastest.min(outcome.elapsed);
        }
        points.push(SizePoint { size: *size, elapsed: fastest });
    }
    Ok(points)
}

#[cfg(test)]
mod tests {
    use super::super::sandbox::test_support::{FakeSandbox, outcome};
    use super::super::sandbox::{Exit, Outcome};
    use super::*;

    const LIMIT: Limit = Limit { size: 32_000, elapsed: Duration::from_secs(10) };

    fn point(size: usize, seconds: f64) -> SizePoint {
        SizePoint { size, elapsed: Duration::from_secs_f64(seconds) }
    }

    fn took(seconds: f64, exit: Exit) -> Outcome {
        Outcome { elapsed: Duration::from_secs_f64(seconds), ..outcome("", exit) }
    }

    #[test]
    fn only_slower_than_the_reference_is_flagged() {
        for (reason, points, expected) in [
            ("reaches further", vec![point(100_000, 0.5)], Verdict::Ok),
            ("falls short", vec![point(16_000, 0.5)], Verdict::Flagged),
            ("too slow at the same size", vec![point(32_000, 20.0)], Verdict::Flagged),
            ("never finishes", vec![], Verdict::NoPoints),
        ] {
            assert_eq!(judge(&points, LIMIT), expected, "{reason}");
        }
    }

    #[test]
    fn the_fastest_repeat_counts() {
        let sandbox = FakeSandbox::new([took(5.0, Exit::Code(0)), took(0.1, Exit::Code(0))]);

        let points = measure(&[], Path::new("."), &[(10, Vec::new())], &sandbox).unwrap();

        assert_eq!(points, [point(10, 0.1)]);
    }

    #[test]
    fn measuring_stops_at_the_first_size_that_times_out() {
        let ok = took(0.1, Exit::Code(0));
        let sandbox = FakeSandbox::new([ok.clone(), ok, took(30.0, Exit::TimedOut)]);
        let inputs = [10, 20, 30].map(|size| (size, Vec::new()));

        let points = measure(&[], Path::new("."), &inputs, &sandbox).unwrap();

        assert_eq!(points, [point(10, 0.1)]);
    }

    #[test]
    fn a_failure_of_the_check_is_reported_as_an_error() {
        let submission = Submission {
            student_id: "1".to_owned(),
            name: "Someone".to_owned(),
            timestamp: String::new(),
            code_file: Some("/missing/sol.py".into()),
            notes: Vec::new(),
        };
        let sandbox = FakeSandbox::new([took(0.1, Exit::Code(0))]);

        let result = check_submission(&submission, &[], LIMIT, &sandbox);

        assert_eq!(result.verdict, Verdict::Error);
        assert!(result.error.is_some());
    }
}
