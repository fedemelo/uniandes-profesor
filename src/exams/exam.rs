//! Generates one exam per student from a question bank, as a single document ready to print.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::assignment::{ExamAssignment, ExamSpace, QuestionSlot};
use super::question_bank::{common_score, find_preamble, find_question_dirs};
use crate::course::{Offering, load_toml};
use crate::files::{file_name, has_extension, sorted_entries};
use crate::latex::{self, AnswerSpace};

const DEFAULT_TOTAL_SCORE: u32 = 50;

#[derive(Debug, Deserialize)]
struct ExamFile {
    exam: ExamConfig,
    /// The questions that must come before each question.
    #[serde(default)]
    prerequisites: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct ExamConfig {
    name: String,
    title: String,
    date: String,
    num_students: usize,
    seed: u64,
    #[serde(default = "default_total_score")]
    total_score: u32,
    #[serde(default)]
    grid: BTreeMap<String, AnswerSpace>,
}

fn default_total_score() -> u32 {
    DEFAULT_TOTAL_SCORE
}

#[derive(Debug, clap::Args)]
pub struct Options {
    /// The exam's config.toml
    config: PathBuf,
    /// Compile the .tex to PDF
    #[arg(long)]
    compile: bool,
    /// Write somewhere other than the exam's output/
    #[arg(long)]
    output_dir: Option<PathBuf>,
    /// Show which questions each exam gets, without writing files
    #[arg(long)]
    dry_run: bool,
}

pub fn run(options: &Options) -> Result<()> {
    let config_path = options
        .config
        .canonicalize()
        .with_context(|| format!("no such file: {}", options.config.display()))?;
    let exam_dir = config_path.parent().context("the config file has no directory")?;
    let ExamFile { exam, prerequisites } = load_toml(&config_path)?;
    if exam.num_students == 0 {
        bail!("num_students must be at least 1");
    }
    let offering = Offering::containing(exam_dir)?;
    let questions_dir = exam_dir.join("questions");
    let slots = scan_question_bank(&questions_dir, &offering)?;
    validate_scores(&slots, &offering, exam.total_score)?;

    println!("Exam: {} -- {}", exam.title, offering.course.semester);
    for slot in &slots {
        println!("  {}: {} variant(s)", slot.name, slot.variants.len());
    }
    let space = ExamSpace::new(&slots, &prerequisites)?;
    println!("Unique exams possible: {}", space.len());
    if space.len() < exam.num_students {
        println!("Warning: {} exams requested, so some will repeat", exam.num_students);
    }
    let assignments = space.assign(exam.num_students, exam.seed)?;

    if options.dry_run {
        print_assignments(&assignments, &slots);
        return Ok(());
    }

    let default_output_dir = exam_dir.join("output");
    let output_dir = options.output_dir.as_ref().unwrap_or(&default_output_dir);
    fs::create_dir_all(output_dir)?;
    let tex_path = output_dir.join(format!("{}-exams.tex", exam.name));
    let preamble = find_preamble(&questions_dir, &offering)?;
    let tex = render(&assignments, &exam, &offering, &slots, preamble.as_deref());
    fs::write(&tex_path, tex)?;
    println!("Written: {}", tex_path.display());
    if options.compile {
        latex::compile(&tex_path, &offering)?;
    }
    Ok(())
}

fn scan_question_bank(questions_dir: &Path, offering: &Offering) -> Result<Vec<QuestionSlot>> {
    let scan_slot = |directory: PathBuf| {
        let variants = sorted_entries(&directory)?
            .iter()
            .filter(|path| file_name(path).starts_with('v') && has_extension(path, "tex"))
            .map(|path| offering.tex_path(path))
            .collect::<Result<Vec<_>>>()?;
        if variants.is_empty() {
            bail!("no variant files (v*.tex) in {}", directory.display());
        }
        Ok(QuestionSlot { name: file_name(&directory), variants })
    };
    find_question_dirs(questions_dir)?.into_iter().map(scan_slot).collect()
}

fn validate_scores(slots: &[QuestionSlot], offering: &Offering, total_score: u32) -> Result<()> {
    let mut breakdown = Vec::new();
    let mut total = 0;
    for slot in slots {
        let score = common_score(&slot.name, &slot.variants, offering)?
            .with_context(|| format!("exam question {} needs a score", slot.name))?;
        total += score;
        breakdown.push(format!("{}={score}", slot.name));
    }
    if total != total_score {
        bail!(
            "the exam must add up to {total_score} décimas, got {total} ({})",
            breakdown.join(", ")
        );
    }
    Ok(())
}

fn print_assignments(assignments: &[ExamAssignment], slots: &[QuestionSlot]) {
    for (index, assignment) in assignments.iter().enumerate() {
        println!("\nexam {}:", exam_id(index));
        for (_, variant) in assignment.questions(slots) {
            println!("  {variant}");
        }
    }
}

fn exam_id(index: usize) -> String {
    format!("{:03}", index + 1)
}

fn render(
    assignments: &[ExamAssignment],
    exam: &ExamConfig,
    offering: &Offering,
    slots: &[QuestionSlot],
    preamble: Option<&str>,
) -> String {
    let title_line = |index| {
        let semester = &offering.course.semester;
        format!(r"\title{{{} {} -- {semester}}}", exam.title, exam_id(index))
    };
    let mut lines = vec![r"\documentclass{exam}".to_owned()];
    lines.extend(preamble.map(|path| format!(r"\input{{{path}}}")));
    lines.extend([
        String::new(),
        title_line(0),
        format!(r"\examdate{{{}}}", exam.date),
        String::new(),
        r"\begin{document}".to_owned(),
    ]);

    for (index, assignment) in assignments.iter().enumerate() {
        lines.extend([String::new(), format!("% ===== Exam {} =====", exam_id(index))]);
        if index > 0 {
            lines.extend([
                r"\cleartoeven".to_owned(),
                r"\setcounter{questioncounter}{0}".to_owned(),
                r"\setcounter{page}{1}".to_owned(),
                title_line(index),
            ]);
        }
        lines.extend([r"\makeexamheader".to_owned(), String::new()]);
        for (slot, variant) in assignment.questions(slots) {
            lines.push(format!(r"\input{{{variant}}}"));
            if let Some(space) = exam.grid.get(&slot.name) {
                lines.extend(space.tex_lines().iter().map(ToString::to_string));
            }
        }
    }

    let section = offering.course.section;
    lines.extend([
        String::new(),
        r"\cleartoeven".to_owned(),
        format!(r"\attendancesheet{{{}}}{{{section}}}", exam.title),
        String::new(),
        r"\end{document}".to_owned(),
        String::new(),
    ]);
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::course::base_root;

    #[test]
    fn scores_must_add_up_to_the_total() {
        let exam_dir = base_root().join("example/2030-10/exams/exam-1");
        let offering = Offering::containing(&exam_dir).unwrap();
        let questions_dir = offering.root.join("exams/exam-1/questions");
        let slots = scan_question_bank(&questions_dir, &offering).unwrap();

        assert!(validate_scores(&slots, &offering, 50).is_ok());
        assert!(validate_scores(&slots, &offering, 55).is_err());
    }
}
