//! Grades code submissions inside sandboxed Docker containers. See `docs/autograder.md`.

mod assignment;
mod calibrate;
pub mod commands;
mod complexity;
mod extract;
mod grade;
mod language;
mod provenance;
mod report;
mod safe_zip;
mod sandbox;
mod split_cases;
mod submission;
mod test_case;
