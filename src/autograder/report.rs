//! Prints results and saves them as CSV and JSON.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use jiff::Timestamp;
use serde::Serialize;

use super::complexity::{Check, RUN_TIMEOUT, SAFETY_FACTOR};
use super::grade::{Grade, GradedSubmission};

/// Where the files of one run go. They share a timestamp.
#[derive(Debug)]
pub struct RunFiles {
    directory: PathBuf,
    stamp: String,
}

impl RunFiles {
    pub fn new(results_dir: &Path, slug: &str) -> Result<Self> {
        let directory = results_dir.join(slug);
        fs::create_dir_all(&directory)?;
        let stamp = Timestamp::now().strftime("%Y%m%dT%H%M%SZ").to_string();
        Ok(Self { directory, stamp })
    }

    fn path(&self, suffix: &str) -> PathBuf {
        self.directory.join(format!("{}{suffix}", self.stamp))
    }

    pub fn save_json(&self, suffix: &str, value: &impl Serialize) -> Result<()> {
        let path = self.path(suffix);
        fs::write(&path, serde_json::to_string_pretty(value)?)?;
        println!("Saved: {}", path.display());
        Ok(())
    }

    fn save_csv(&self, suffix: &str, header: &[&str], rows: Vec<Vec<String>>) -> Result<()> {
        let path = self.path(suffix);
        let mut writer =
            csv::WriterBuilder::new().terminator(csv::Terminator::CRLF).from_path(&path)?;
        writer.write_record(header)?;
        for row in rows {
            writer.write_record(row)?;
        }
        writer.flush()?;
        println!("Saved: {}", path.display());
        Ok(())
    }

    pub fn save_grades(&self, results: &[GradedSubmission]) -> Result<()> {
        let header = ["student_id", "name", "status", "language", "passed", "total", "notes"];
        let row = |GradedSubmission { submission, grade }: &GradedSubmission| {
            vec![
                submission.student_id.clone(),
                submission.name.clone(),
                grade.status().to_owned(),
                language_name(grade).unwrap_or_default().to_owned(),
                grade.passed().to_string(),
                grade.cases().len().to_string(),
                submission.notes.join("; "),
            ]
        };
        self.save_csv(".csv", &header, results.iter().map(row).collect())?;
        let entries: Vec<GradeEntry> = results.iter().map(GradeEntry::from).collect();
        self.save_json(".json", &entries)
    }

    pub fn save_complexity(&self, check: &Check) -> Result<()> {
        let header = [
            "student_id",
            "name",
            "status",
            "threshold_seconds",
            "largest_n",
            "largest_n_seconds",
            "points",
        ];
        let threshold = format!("{:.3}", check.threshold.as_secs_f64());
        let mut rows = Vec::new();
        for result in &check.results {
            let largest = result.points.last();
            let points: Vec<String> = result
                .points
                .iter()
                .map(|point| format!("n={}:{:.4}s", point.size, point.elapsed.as_secs_f64()))
                .collect();
            rows.push(vec![
                result.submission.student_id.clone(),
                result.submission.name.clone(),
                result.verdict.status().to_owned(),
                threshold.clone(),
                largest.map(|point| point.size.to_string()).unwrap_or_default(),
                largest
                    .map(|point| format!("{:.4}", point.elapsed.as_secs_f64()))
                    .unwrap_or_default(),
                result.error.clone().unwrap_or_else(|| points.join("; ")),
            ]);
        }
        self.save_csv("-complexity.csv", &header, rows)
    }
}

#[derive(Serialize)]
struct GradeEntry<'a> {
    student_id: &'a str,
    name: &'a str,
    status: &'static str,
    language: Option<&'static str>,
    notes: &'a [String],
    cases: Vec<CaseEntry<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    compile_stderr: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a str>,
}

#[derive(Serialize)]
struct CaseEntry<'a> {
    name: &'a str,
    passed: bool,
    elapsed: f64,
    timed_out: bool,
    returncode: Option<i32>,
}

impl<'a> From<&'a GradedSubmission> for GradeEntry<'a> {
    fn from(GradedSubmission { submission, grade }: &'a GradedSubmission) -> Self {
        let cases = grade.cases().iter().map(|case| CaseEntry {
            name: &case.name,
            passed: case.passed,
            elapsed: case.elapsed.as_secs_f64(),
            timed_out: case.exit.was_stopped(),
            returncode: case.exit.code(),
        });
        let (compile_stderr, error) = match grade {
            Grade::CompileError { stderr, .. } => (Some(stderr.as_str()), None),
            Grade::Error(error) => (None, Some(error.as_str())),
            _ => (None, None),
        };
        Self {
            student_id: &submission.student_id,
            name: &submission.name,
            status: grade.status(),
            language: language_name(grade),
            notes: &submission.notes,
            cases: cases.collect(),
            compile_stderr,
            error,
        }
    }
}

fn language_name(grade: &Grade) -> Option<&'static str> {
    grade.language().map(|language| language.name())
}

pub fn print_grades(results: &[GradedSubmission]) {
    for GradedSubmission { submission, grade } in results {
        let summary = match grade {
            Grade::Graded { language, cases } => {
                format!("{}/{} ({})", grade.passed(), cases.len(), language.name())
            }
            _ => grade.status().to_owned(),
        };
        println!("{:35} {summary}", submission.name);
        for note in &submission.notes {
            println!("  ! {note}");
        }
    }
}

pub fn print_complexity(check: &Check) {
    println!(
        "Reference reached n={} in {:.3}s -> flag threshold {:.2}s ({SAFETY_FACTOR}x)\n",
        check.reference.size,
        check.reference.elapsed.as_secs_f64(),
        check.threshold.as_secs_f64()
    );
    let max_size = check.sizes.last().copied();
    for result in &check.results {
        let (name, status) = (&result.submission.name, result.verdict.status());
        let Some(largest) = result.points.last() else {
            println!("{name:35} {status}");
            continue;
        };
        let elapsed = largest.elapsed.as_secs_f64();
        print!("{name:35} {status}: n={} took {elapsed:.3}s", largest.size);
        if Some(largest.size) != max_size {
            print!(" (only reached n={} within {RUN_TIMEOUT:?})", largest.size);
        }
        println!();
        let reached: Vec<String> = result
            .points
            .iter()
            .map(|point| format!("n={}:{:.3}s", point.size, point.elapsed.as_secs_f64()))
            .collect();
        println!("  {}", reached.join(", "));
    }
}
