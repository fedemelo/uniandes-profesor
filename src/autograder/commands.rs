//! The autograder's commands.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::json;

use super::assignment::{Assignment, ComplexityInput};
use super::calibrate::{self, calibrate_timeout};
use super::complexity::{self, Check};
use super::extract;
use super::grade::{Grade, grade_all};
use super::language::Language;
use super::provenance::Provenance;
use super::report::{self, RunFiles};
use super::sandbox::Docker;
use super::split_cases::{split, write_fixtures};
use super::submission::Submission;
use super::test_case::{self, TestCase};
use crate::course::Offering;
use crate::files::{file_name, has_extension, sorted_entries};

#[derive(Debug, clap::Args)]
struct Target {
    /// A homework (e.g. 2-dividir-y-conquistar) or a project part (e.g. parte-1)
    assignment: String,
    /// A Brightspace export zip, or a folder with one unpacked folder per submission; defaults to
    /// the only zip in autograder/submissions/<assignment>/
    #[arg(long)]
    submissions: Option<PathBuf>,
}

#[derive(Debug, clap::Args)]
pub struct GradeOptions {
    #[command(flatten)]
    target: Target,
    /// Seconds each test case may take; by default, calibrated from the reference solution
    #[arg(long, value_parser = parse_seconds)]
    timeout: Option<Duration>,
    /// How many submissions to grade at once
    #[arg(long, default_value_t = 8)]
    workers: usize,
    /// Skip the complexity check that follows grading
    #[arg(long)]
    skip_complexity: bool,
}

#[derive(Debug, clap::Args)]
pub struct ComplexityOptions {
    #[command(flatten)]
    target: Target,
    /// Input sizes to time
    #[arg(long, num_args = 1.., default_values_t = complexity::DEFAULT_SIZES)]
    sizes: Vec<usize>,
}

#[derive(Debug, clap::Args)]
pub struct SplitOptions {
    /// The assignment whose tests/ gets the fixtures
    assignment: String,
    /// The input file with many cases
    cases: PathBuf,
    /// Its expected output, one line per case
    expected: PathBuf,
    /// Names the fixtures after their source, e.g. colega
    #[arg(long)]
    prefix: String,
}

#[derive(Debug, clap::Args)]
pub struct VerifyOptions {
    /// The solution's source file
    solution: PathBuf,
    /// A directory of case_*.in and .out files
    tests_dir: PathBuf,
    /// Seconds each test case may take; required unless the solution is in Python
    #[arg(long, value_parser = parse_seconds)]
    timeout: Option<Duration>,
}

fn parse_seconds(text: &str) -> Result<Duration, String> {
    let seconds: f64 = text.parse().map_err(|_| "not a number".to_owned())?;
    Duration::try_from_secs_f64(seconds).map_err(|error| error.to_string())
}

/// One assignment's submissions, and where its results go.
struct Session {
    assignment: Assignment,
    source: PathBuf,
    /// Holds student data, so offerings must keep it out of git.
    data_dir: PathBuf,
}

impl Session {
    fn open(target: &Target) -> Result<Self> {
        let offering = Offering::current()?;
        let assignment = Assignment::find(&target.assignment, &offering.root)?;
        let data_dir = offering.root.join("autograder");
        let source = match &target.submissions {
            Some(source) => source
                .canonicalize()
                .with_context(|| format!("no such submissions: {}", source.display()))?,
            None => only_zip_in(&data_dir.join("submissions").join(&assignment.slug))?,
        };
        Ok(Self { assignment, source, data_dir })
    }

    /// Unpacks the submissions into a fresh scratch directory.
    fn load_submissions(&self, work_name: &str) -> Result<Vec<Submission>> {
        let work_dir = self.data_dir.join("work").join(work_name);
        if work_dir.exists() {
            fs::remove_dir_all(&work_dir)?;
        }
        let submissions = extract::load(&self.source, &work_dir)?;
        if submissions.is_empty() {
            bail!("no submissions recognized in {}", self.source.display());
        }
        Ok(submissions)
    }

    fn run_files(&self) -> Result<RunFiles> {
        RunFiles::new(&self.data_dir.join("results"), &self.assignment.slug)
    }

    fn provenance(&self, params: serde_json::Value) -> Result<Provenance> {
        Provenance::collect(&self.assignment.slug, &self.source, params)
    }

    fn check_complexity(
        &self,
        input: &ComplexityInput,
        submissions: &[Submission],
        sizes: &[usize],
        files: &RunFiles,
    ) -> Result<()> {
        println!("\nChecking the complexity of {} submissions...", submissions.len());
        let check = complexity::check(&self.assignment, input, submissions, sizes, &Docker)?;
        report::print_complexity(&check);
        println!();
        files.save_complexity(&check)?;
        files.save_json("-complexity-meta.json", &self.provenance(complexity_params(&check))?)
    }
}

fn complexity_params(check: &Check) -> serde_json::Value {
    json!({
        "sizes": check.sizes,
        "repeats": complexity::REPEATS,
        "run_timeout": complexity::RUN_TIMEOUT.as_secs_f64(),
        "safety_factor": complexity::SAFETY_FACTOR,
        "threshold": check.threshold.as_secs_f64(),
        "reference_n": check.reference.size,
        "reference_elapsed": check.reference.elapsed.as_secs_f64(),
    })
}

fn only_zip_in(directory: &Path) -> Result<PathBuf> {
    let mut zips = if directory.is_dir() { sorted_entries(directory)? } else { Vec::new() };
    zips.retain(|path| has_extension(path, "zip"));
    match zips.as_slice() {
        [zip] => Ok(zip.clone()),
        [] => bail!(
            "no zip in {}: download the submissions from Brightspace into it, or pass --submissions",
            directory.display()
        ),
        _ => bail!("{} has several zips: keep one, or pass --submissions", directory.display()),
    }
}

fn load_cases(tests_dir: &Path) -> Result<Vec<TestCase>> {
    let cases = test_case::load(tests_dir)?;
    if cases.is_empty() {
        bail!("no case_*.in files in {}", tests_dir.display());
    }
    Ok(cases)
}

fn calibrate(reference: &Path, cases: &[TestCase]) -> Result<Duration> {
    println!("Calibrating the timeout from {}...", file_name(reference));
    let timeout = calibrate_timeout(reference, cases, &Docker)?;
    println!("Using {timeout:.2?} ({}x its slowest case)\n", calibrate::SAFETY_FACTOR);
    Ok(timeout)
}

/// Grades an assignment's submissions, then checks their complexity if the assignment asks for it.
pub fn grade(options: &GradeOptions) -> Result<()> {
    let session = Session::open(&options.target)?;
    let cases = load_cases(&session.assignment.tests_dir())?;
    Docker.warm_up()?;
    let timeout = match options.timeout {
        Some(timeout) => timeout,
        None => calibrate(session.assignment.reference_solution()?, &cases)?,
    };
    let submissions = session.load_submissions(&session.assignment.slug)?;

    println!("Grading {} submissions against {} cases...\n", submissions.len(), cases.len());
    let results = grade_all(submissions.clone(), &cases, timeout, options.workers, &Docker);
    report::print_grades(&results);
    println!();
    let files = session.run_files()?;
    files.save_grades(&results)?;
    let params = json!({ "timeout": timeout.as_secs_f64(), "workers": options.workers });
    files.save_json("-meta.json", &session.provenance(params)?)?;

    if options.skip_complexity {
        return Ok(());
    }
    let Some(input) = &session.assignment.grading.complexity else {
        println!("\n(No [complexity] in its grading.toml, so that check is skipped.)");
        return Ok(());
    };
    session
        .check_complexity(input, &submissions, &complexity::DEFAULT_SIZES, &files)
        .context("the complexity check failed; the grades above are not affected")
}

/// Runs only the complexity check.
pub fn check_complexity(options: &ComplexityOptions) -> Result<()> {
    let session = Session::open(&options.target)?;
    let input = session
        .assignment
        .grading
        .complexity
        .as_ref()
        .context("the assignment has no [complexity] in its grading.toml")?;
    let submissions =
        session.load_submissions(&format!("{}-complexity", session.assignment.slug))?;
    Docker.warm_up()?;
    session.check_complexity(input, &submissions, &options.sizes, &session.run_files()?)
}

/// Turns a file with many cases into one fixture per case.
pub fn split_cases(options: &SplitOptions) -> Result<()> {
    let assignment = Assignment::find(&options.assignment, &Offering::current()?.root)?;
    let shape =
        assignment.grading.cases.context("the assignment has no [cases] in its grading.toml")?;
    let cases = fs::read_to_string(&options.cases)?;
    let pairs = split(&cases, &fs::read_to_string(&options.expected)?, &shape)
        .with_context(|| format!("can't split {}", options.cases.display()))?;
    let tests_dir = assignment.tests_dir();
    write_fixtures(&pairs, &tests_dir, &options.prefix)?;
    println!("Wrote {} cases to {}", pairs.len(), tests_dir.display());
    Ok(())
}

/// Runs one solution against a directory of cases, and fails if any case does.
pub fn verify(options: &VerifyOptions) -> Result<()> {
    let solution = &options.solution;
    let cases = load_cases(&options.tests_dir)?;
    let language = Language::detect(solution).context("unsupported file extension")?;
    Docker.warm_up()?;
    let timeout = match options.timeout {
        Some(timeout) => timeout,
        None if language == Language::Python => calibrate(solution, &cases)?,
        None => bail!("--timeout is required for a solution that is not in Python"),
    };
    let submission = Submission {
        student_id: "candidate".to_owned(),
        name: file_name(solution),
        timestamp: String::new(),
        code_file: Some(solution.clone()),
        notes: Vec::new(),
    };
    let results = grade_all(vec![submission], &cases, timeout, 1, &Docker);
    report::print_grades(&results);

    let grade = results.first().map(|result| &result.grade);
    let Some(Grade::Graded { cases, .. }) = grade else {
        bail!("the solution could not be graded");
    };
    let failed: Vec<_> = cases.iter().filter(|case| !case.passed).collect();
    for case in &failed {
        println!("  {}: {:?} after {:.2?}", case.name, case.exit, case.elapsed);
    }
    if !failed.is_empty() {
        bail!("{} case(s) failed", failed.len());
    }
    println!("All cases passed.");
    Ok(())
}
