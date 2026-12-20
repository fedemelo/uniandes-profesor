//! Answer-space directives for exam questions, and LaTeX compilation.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::course::Offering;

/// How a question's answer space is laid out on paper. A question without one flows straight into
/// the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerSpace {
    /// A whole fresh page of grid, for a statement that already nearly fills its own page.
    OwnPage,
    /// The rest of the page, with no grid: for short prose or a trace.
    Blank,
    /// Like `Blank`, plus one more blank page: for prose that needs more room.
    BlankPlusPage,
    /// A grid on the rest of the same page, for a short statement.
    Inline,
}

impl AnswerSpace {
    #[must_use]
    pub fn tex_lines(self) -> &'static [&'static str] {
        match self {
            Self::OwnPage => &[r"\newpage", r"\programmingGrid", r"\newpage"],
            Self::Blank => &[r"\newpage"],
            Self::BlankPlusPage => &[r"\newpage", r"\null", r"\newpage"],
            Self::Inline => &[r"\programmingGrid"],
        }
    }
}

/// Compiles a `.tex` file to PDF next to it, leaving only the PDF.
pub fn compile(tex_path: &Path, offering: &Offering) -> Result<()> {
    let file_name = tex_path.file_name().context("no .tex file given")?;
    let shown_name = file_name.to_string_lossy();
    let output_dir = tex_path.parent().context("the .tex file has no directory")?;
    offering.write_latex_config()?;
    let mut pdflatex = Command::new("pdflatex");
    pdflatex
        .args(["-shell-escape", "-interaction=nonstopmode"])
        .arg(file_name)
        .current_dir(output_dir)
        .env("TEXINPUTS", offering.tex_inputs()?);

    // minted writes its highlighted code on the first pass and reads it on the second, so only the
    // second one has to succeed.
    run_pass(&mut pdflatex)?;
    let last = run_pass(&mut pdflatex)?;
    if !last.status.success() {
        let log_path = tex_path.with_extension("compile.log");
        fs::write(&log_path, [last.stdout, last.stderr].concat())?;
        bail!("{shown_name} didn't compile, see {}", log_path.display());
    }
    println!("Compiled: {}", tex_path.with_extension("pdf").display());

    for extension in ["aux", "log", "out"] {
        let byproduct = tex_path.with_extension(extension);
        if byproduct.is_file() {
            fs::remove_file(byproduct)?;
        }
    }
    let stem = Path::new(file_name).with_extension("");
    let minted_dir = output_dir.join(format!("_minted-{}", stem.display()));
    if minted_dir.is_dir() {
        fs::remove_dir_all(minted_dir)?;
    }
    Ok(())
}

fn run_pass(pdflatex: &mut Command) -> Result<std::process::Output> {
    pdflatex.output().map_err(|error| match error.kind() {
        ErrorKind::NotFound => anyhow::anyhow!("pdflatex not found in PATH"),
        _ => error.into(),
    })
}
