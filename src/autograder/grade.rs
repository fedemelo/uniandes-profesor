//! Grades submissions against test cases.

use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use anyhow::Result;

use super::language::{Language, Preparation};
use super::sandbox::{Exit, Sandbox};
use super::submission::Submission;
use super::test_case::TestCase;

/// The exit code of a container killed for running out of memory.
const SIGKILL_EXIT: Exit = Exit::Code(137);

#[derive(Debug, Clone)]
pub struct CaseResult {
    pub name: String,
    pub passed: bool,
    pub elapsed: Duration,
    pub exit: Exit,
}

#[derive(Debug)]
pub enum Grade {
    Graded {
        language: Language,
        cases: Vec<CaseResult>,
    },
    NoCodeFile,
    UnsupportedLanguage,
    CompileError {
        language: Language,
        stderr: String,
    },
    /// Grading itself failed, e.g. on a Docker hiccup.
    Error(String),
}

#[derive(Debug)]
pub struct GradedSubmission {
    pub submission: Submission,
    pub grade: Grade,
}

impl Grade {
    pub fn status(&self) -> &'static str {
        match self {
            Self::Graded { .. } => "graded",
            Self::NoCodeFile => "no_code_file",
            Self::UnsupportedLanguage => "unsupported_language",
            Self::CompileError { .. } => "compile_error",
            Self::Error(_) => "error",
        }
    }

    pub fn language(&self) -> Option<Language> {
        match self {
            Self::Graded { language, .. } | Self::CompileError { language, .. } => Some(*language),
            Self::NoCodeFile | Self::UnsupportedLanguage | Self::Error(_) => None,
        }
    }

    pub fn cases(&self) -> &[CaseResult] {
        match self {
            Self::Graded { cases, .. } => cases,
            _ => &[],
        }
    }

    pub fn passed(&self) -> usize {
        self.cases().iter().filter(|case| case.passed).count()
    }
}

/// Grades every submission, at most `workers` at once, and returns them sorted by name.
pub fn grade_all(
    submissions: Vec<Submission>,
    cases: &[TestCase],
    timeout: Duration,
    workers: usize,
    sandbox: &dyn Sandbox,
) -> Vec<GradedSubmission> {
    let all_cases: Vec<&TestCase> = cases.iter().collect();
    let pending = Mutex::new(submissions.into_iter());
    let graded = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for _ in 0..workers.max(1) {
            scope.spawn(|| {
                loop {
                    let next = pending.lock().expect("no worker panics").next();
                    let Some(submission) = next else { break };
                    let grade = grade_submission(&submission, &all_cases, timeout, sandbox);
                    let result = GradedSubmission { submission, grade };
                    graded.lock().expect("no worker panics").push(result);
                }
            });
        }
    });

    let mut graded = graded.into_inner().expect("no worker panics");
    for result in &mut graded {
        rerun_killed_cases_alone(result, cases, timeout, sandbox);
    }
    graded.sort_by(|a, b| a.submission.name.cmp(&b.submission.name));
    graded
}

/// Grades one submission. A failure of the grading itself is a grade too, so that it doesn't lose
/// the other submissions' results.
pub fn grade_submission(
    submission: &Submission,
    cases: &[&TestCase],
    timeout: Duration,
    sandbox: &dyn Sandbox,
) -> Grade {
    try_grade(submission, cases, timeout, sandbox)
        .unwrap_or_else(|error| Grade::Error(format!("{error:#}")))
}

fn try_grade(
    submission: &Submission,
    cases: &[&TestCase],
    timeout: Duration,
    sandbox: &dyn Sandbox,
) -> Result<Grade> {
    let Some(code_file) = &submission.code_file else {
        return Ok(Grade::NoCodeFile);
    };
    let Some(language) = Language::detect(code_file) else {
        return Ok(Grade::UnsupportedLanguage);
    };
    let workdir = tempfile::tempdir()?;
    let command = match language.prepare(code_file, workdir.path(), sandbox)? {
        Preparation::Ready(command) => command,
        Preparation::CompileError(stderr) => return Ok(Grade::CompileError { language, stderr }),
    };
    let grade_case = |case: &&TestCase| {
        let outcome = sandbox.run(workdir.path(), &command, &case.input, timeout)?;
        Ok(CaseResult {
            name: case.name.clone(),
            passed: outcome.exit.is_success() && case.accepts(&outcome.stdout),
            elapsed: outcome.elapsed,
            exit: outcome.exit,
        })
    };
    let cases = cases.iter().map(grade_case).collect::<Result<_>>()?;
    Ok(Grade::Graded { language, cases })
}

/// Runs again the cases lost to a timeout or a kill while every submission ran at once. Under that
/// load a stall on the host can push a 0.3 s case past the deadline; a solution that is really too
/// slow or too big fails again on a quiet machine.
fn rerun_killed_cases_alone(
    result: &mut GradedSubmission,
    test_cases: &[TestCase],
    timeout: Duration,
    sandbox: &dyn Sandbox,
) {
    let Grade::Graded { cases, .. } = &mut result.grade else { return };
    let was_killed = |case: &CaseResult| case.exit.was_stopped() || case.exit == SIGKILL_EXIT;
    let killed: Vec<&TestCase> = test_cases
        .iter()
        .filter(|test| cases.iter().any(|case| case.name == test.name && was_killed(case)))
        .collect();
    if killed.is_empty() {
        return;
    }
    let rerun = grade_submission(&result.submission, &killed, timeout, sandbox);
    for case in cases {
        if let Some(again) = rerun.cases().iter().find(|again| again.name == case.name) {
            *case = again.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;
    use std::path::Path;
    use std::sync::atomic::Ordering;

    use super::super::sandbox::Outcome;
    use super::super::sandbox::test_support::{FakeSandbox, outcome};
    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(5);

    fn case(name: &str) -> TestCase {
        TestCase { name: name.to_owned(), input: b"2 3\n".to_vec(), expected: b"5\n".to_vec() }
    }

    fn submission(directory: &Path, id: &str, file_name: Option<&str>) -> Submission {
        let code_file = file_name.map(|name| directory.join(name));
        if let Some(path) = &code_file {
            fs::write(path, "print(5)\n").unwrap();
        }
        Submission {
            student_id: id.to_owned(),
            name: id.to_owned(),
            timestamp: String::new(),
            code_file,
            notes: Vec::new(),
        }
    }

    fn grade_file(file_name: Option<&str>, answer: Outcome) -> Grade {
        let tmp = tempfile::tempdir().unwrap();
        let submission = submission(tmp.path(), "1", file_name);
        grade_submission(&submission, &[&case("case_1")], TIMEOUT, &FakeSandbox::new([answer]))
    }

    #[test]
    fn submissions_without_code_to_run_are_reported() {
        let unused = || outcome("", Exit::Code(0));

        assert!(matches!(grade_file(None, unused()), Grade::NoCodeFile));
        assert!(matches!(grade_file(Some("sol.tex"), unused()), Grade::UnsupportedLanguage));
    }

    #[test]
    fn a_failed_or_stalled_compilation_is_a_compile_error() {
        for exit in [Exit::Code(1), Exit::TimedOut] {
            let grade = grade_file(Some("sol.c"), outcome("", exit));
            assert!(
                matches!(&grade, Grade::CompileError { stderr, .. } if stderr == "boom"),
                "{exit:?}: {grade:?}"
            );
        }
    }

    #[test]
    fn a_case_passes_only_with_the_right_output_and_a_clean_exit() {
        for (stdout, exit, passes) in [
            ("5\n", Exit::Code(0), true),
            ("6\n", Exit::Code(0), false),
            ("5\n", Exit::TimedOut, false),
            ("5\n", Exit::Code(1), false),
        ] {
            let grade = grade_file(Some("sol.py"), outcome(stdout, exit));
            assert_eq!(grade.cases()[0].passed, passes, "{stdout:?} {exit:?}");
        }
    }

    /// Fails to run the submission whose code says so.
    struct FlakySandbox;

    impl Sandbox for FlakySandbox {
        fn run(&self, workdir: &Path, _: &[String], _: &[u8], _: Duration) -> io::Result<Outcome> {
            if fs::read_to_string(workdir.join("main.py"))?.contains("flaky") {
                return Err(io::Error::other("docker hiccup"));
            }
            Ok(outcome("5\n", Exit::Code(0)))
        }
    }

    #[test]
    fn one_failing_submission_does_not_lose_the_others() {
        let tmp = tempfile::tempdir().unwrap();
        let submissions =
            ["1", "2", "3"].map(|id| submission(tmp.path(), id, Some(&format!("{id}.py"))));
        fs::write(tmp.path().join("2.py"), "# flaky").unwrap();

        let results = grade_all(submissions.to_vec(), &[case("case_1")], TIMEOUT, 8, &FlakySandbox);

        let statuses: Vec<_> = results.iter().map(|result| result.grade.status()).collect();
        assert_eq!(statuses, ["graded", "error", "graded"]);
        assert!(matches!(&results[1].grade, Grade::Error(error) if error.contains("hiccup")));
    }

    fn grade_two_cases(outcomes: &[Outcome]) -> (Grade, u64) {
        let tmp = tempfile::tempdir().unwrap();
        let submission = submission(tmp.path(), "1", Some("sol.py"));
        let sandbox = FakeSandbox::new(outcomes.to_vec());
        let cases = [case("case_1"), case("case_2")];
        let result = grade_all(vec![submission], &cases, TIMEOUT, 1, &sandbox).remove(0);
        (result.grade, sandbox.runs.load(Ordering::Relaxed))
    }

    #[test]
    fn a_case_killed_under_load_is_rerun_alone() {
        let ok = outcome("5\n", Exit::Code(0));
        for killed in [Exit::TimedOut, SIGKILL_EXIT] {
            let (grade, runs) = grade_two_cases(&[ok.clone(), outcome("", killed), ok.clone()]);

            assert_eq!((grade.passed(), runs), (2, 3), "{killed:?}");
            let names: Vec<_> = grade.cases().iter().map(|case| &case.name).collect();
            assert_eq!(names, ["case_1", "case_2"]);
        }
    }

    #[test]
    fn a_case_that_fails_again_alone_stays_failed() {
        let stalled = outcome("", Exit::TimedOut);
        let (grade, _) =
            grade_two_cases(&[outcome("5\n", Exit::Code(0)), stalled.clone(), stalled]);

        assert_eq!(grade.passed(), 1);
        assert_eq!(grade.cases()[1].exit, Exit::TimedOut);
    }

    #[test]
    fn a_wrong_answer_is_not_rerun() {
        let (grade, runs) =
            grade_two_cases(&[outcome("5\n", Exit::Code(0)), outcome("6\n", Exit::Code(0))]);

        assert_eq!((grade.passed(), runs), (1, 2));
    }
}
