//! Generates pre-parciales: ungraded practice exams.
//!
//! Unlike an exam, nothing is shuffled. Each question has one file per version letter, and every
//! version becomes one static document.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::question_bank::{common_score, find_preamble, find_question_dirs};
use crate::course::{Offering, load_toml};
use crate::files::file_name;
use crate::latex::{self, AnswerSpace};

#[derive(Debug, Deserialize)]
struct PreParcialFile {
    pre_parcial: PreParcialConfig,
}

#[derive(Debug, Deserialize)]
struct PreParcialConfig {
    name: String,
    title: String,
    date: String,
    versions: Vec<String>,
    /// Replaces the default "Ejemplo de examen N".
    document_title: Option<String>,
    /// Whether to print the reference to the exam policies and the name line.
    #[serde(default = "default_exam_rules")]
    exam_rules: bool,
    #[serde(default)]
    grid: BTreeMap<String, AnswerSpace>,
}

fn default_exam_rules() -> bool {
    true
}

#[derive(Debug, clap::Args)]
pub struct Options {
    /// The pre-parcial's config.toml
    config: PathBuf,
    /// Compile each version's .tex to PDF
    #[arg(long)]
    compile: bool,
    /// Write somewhere other than the pre-parcial's output/
    #[arg(long)]
    output_dir: Option<PathBuf>,
}

struct Question {
    name: String,
    /// Each version's file, as an `\input` path.
    files: BTreeMap<String, String>,
}

pub fn run(options: &Options) -> Result<()> {
    let config_path = options
        .config
        .canonicalize()
        .with_context(|| format!("no such file: {}", options.config.display()))?;
    let directory = config_path.parent().context("the config file has no directory")?;
    let PreParcialFile { pre_parcial } = load_toml(&config_path)?;
    if pre_parcial.versions.is_empty() {
        bail!("versions must list at least one version letter");
    }
    let offering = Offering::containing(directory)?;
    let questions_dir = directory.join("questions");
    let questions = scan_question_bank(&questions_dir, &offering, &pre_parcial.versions)?;
    for question in &questions {
        common_score(&question.name, question.files.values(), &offering)?;
    }
    let preamble = find_preamble(&questions_dir, &offering)?;
    println!("Pre-parcial: {} -- {}", pre_parcial.title, offering.course.semester);

    let default_output_dir = directory.join("output");
    let output_dir = options.output_dir.as_ref().unwrap_or(&default_output_dir);
    fs::create_dir_all(output_dir)?;
    for version in &pre_parcial.versions {
        let title = pre_parcial.version_title(version, &offering.course.semester);
        let suffix = pre_parcial.version_suffix(version, "-");
        let tex_path = output_dir.join(format!("{}-pre-parcial{suffix}.tex", pre_parcial.name));
        let tex = render(&pre_parcial, &questions, version, &title, preamble.as_deref());
        fs::write(&tex_path, tex)?;
        println!("Written: {}", tex_path.display());
        if options.compile {
            latex::compile(&tex_path, &offering)?;
            let renamed = output_dir.join(format!("{title}.pdf"));
            fs::rename(tex_path.with_extension("pdf"), &renamed)?;
            println!("Renamed: {}", renamed.display());
        }
    }
    Ok(())
}

impl PreParcialConfig {
    /// The version letter as titles and file names show it: nothing when there is only one version
    /// and no other to tell it apart from.
    fn version_suffix(&self, version: &str, separator: &str) -> String {
        if self.versions.len() == 1 { String::new() } else { format!("{separator}{version}") }
    }

    /// The document's title, also its PDF's name. It names the exam the document is practice for.
    fn version_title(&self, version: &str, semester: &str) -> String {
        let suffix = self.version_suffix(version, " ");
        match &self.document_title {
            Some(title) => format!("{title}{suffix}"),
            None => format!("Ejemplo{suffix} de examen {} -- {semester}", self.name),
        }
    }
}

fn scan_question_bank(
    questions_dir: &Path,
    offering: &Offering,
    versions: &[String],
) -> Result<Vec<Question>> {
    let scan_question = |directory: PathBuf| {
        let find_version = |version: &String| {
            let file = directory.join(format!("v{version}.tex"));
            if !file.is_file() {
                bail!("missing {} for version {version}", file.display());
            }
            Ok((version.clone(), offering.tex_path(&file)?))
        };
        Ok(Question {
            name: file_name(&directory),
            files: versions.iter().map(find_version).collect::<Result<_>>()?,
        })
    };
    find_question_dirs(questions_dir)?.into_iter().map(scan_question).collect()
}

fn render(
    config: &PreParcialConfig,
    questions: &[Question],
    version: &str,
    title: &str,
    preamble: Option<&str>,
) -> String {
    let mut lines = vec![r"\documentclass{exam}".to_owned()];
    lines.extend(preamble.map(|path| format!(r"\input{{{path}}}")));
    lines.extend([
        String::new(),
        format!(r"\title{{{title}}}"),
        format!(r"\examdate{{{}}}", config.date),
    ]);
    if !config.exam_rules {
        lines.push(r"\noexamrules".to_owned());
    }
    lines.extend([
        String::new(),
        r"\begin{document}".to_owned(),
        r"\makeexamheader".to_owned(),
        String::new(),
    ]);
    for question in questions {
        lines.push(format!(r"\input{{{}}}", question.files[version]));
        if let Some(space) = config.grid.get(&question.name) {
            lines.extend(space.tex_lines().iter().map(ToString::to_string));
        }
    }
    lines.extend([String::new(), r"\end{document}".to_owned(), String::new()]);
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(versions: &[&str], document_title: Option<&str>) -> PreParcialConfig {
        PreParcialConfig {
            name: "2".to_owned(),
            title: "Pre-parcial 2".to_owned(),
            date: String::new(),
            versions: versions.iter().map(ToString::to_string).collect(),
            document_title: document_title.map(ToOwned::to_owned),
            exam_rules: true,
            grid: BTreeMap::new(),
        }
    }

    #[test]
    fn the_title_names_the_version_only_when_there_are_several() {
        let title = |config: PreParcialConfig| config.version_title("A", "2030-10");

        assert_eq!(title(config(&["A"], None)), "Ejemplo de examen 2 -- 2030-10");
        assert_eq!(title(config(&["A", "B"], None)), "Ejemplo A de examen 2 -- 2030-10");
        assert_eq!(title(config(&["A"], Some("Repaso"))), "Repaso");
    }
}
