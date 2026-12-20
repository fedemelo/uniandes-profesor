use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Submission {
    pub student_id: String,
    pub name: String,
    /// When it was handed in, in Brightspace's own wording; empty for other sources.
    pub timestamp: String,
    pub code_file: Option<PathBuf>,
    /// What the professor should know about how this submission was read.
    pub notes: Vec<String>,
}
