use std::env;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use profesor::autograder::commands;
use profesor::brightspace;
use profesor::clean::clean;
use profesor::course::Offering;
use profesor::exams::{exam, pre_parcial};
use profesor::scaffold::{self, scaffold};

/// Tools for teaching university courses. Run them inside a course offering.
#[derive(Debug, Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Generate one exam per student from a question bank
    Exam(exam::Options),
    /// Generate a practice exam, one document per version
    PreParcial(pre_parcial::Options),
    /// Scaffold a homework or quiz
    New {
        kind: scaffold::Kind,
        /// <N>-<slug-kebab>, e.g. 6-ruta-optima
        slug: String,
        /// Readable name, e.g. "Ruta óptima"
        name: String,
    },
    /// Grade an assignment's submissions
    Grade(commands::GradeOptions),
    /// Run only the complexity check of an assignment
    Complexity(commands::ComplexityOptions),
    /// Turn a file with many test cases into one fixture per case
    SplitCases(commands::SplitOptions),
    /// Run one solution against a directory of test cases
    Verify(commands::VerifyOptions),
    /// Build the zip that creates this offering's course in Brightspace
    Brightspace,
    /// Delete the files LaTeX leaves behind
    Clean,
    /// Write the offering's LaTeX config and print a TeX search path
    TexPath { variable: TexVariable },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
#[value(rename_all = "UPPER")]
enum TexVariable {
    Texinputs,
    Bibinputs,
}

fn main() -> ExitCode {
    match run(&Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: &Command) -> Result<()> {
    match command {
        Command::Exam(options) => exam::run(options),
        Command::PreParcial(options) => pre_parcial::run(options),
        Command::New { kind, slug, name } => scaffold(&Offering::current()?, *kind, slug, name),
        Command::Grade(options) => commands::grade(options),
        Command::Complexity(options) => commands::check_complexity(options),
        Command::SplitCases(options) => commands::split_cases(options),
        Command::Verify(options) => commands::verify(options),
        Command::Brightspace => {
            let offering = Offering::current()?;
            let path = brightspace::build(&offering)?;
            println!("Wrote {}", path.display());
            for name in brightspace::group_assignments(&offering)? {
                println!("After importing, make '{name}' a group assignment");
            }
            Ok(())
        }
        Command::Clean => {
            let removed = clean(&env::current_dir()?)?;
            println!("Removed {removed} LaTeX byproducts");
            Ok(())
        }
        Command::TexPath { variable } => {
            let offering = Offering::current()?;
            offering.write_latex_config()?;
            let path = match variable {
                TexVariable::Texinputs => offering.tex_inputs()?,
                TexVariable::Bibinputs => offering.bib_inputs()?,
            };
            println!("{path}");
            Ok(())
        }
    }
}
