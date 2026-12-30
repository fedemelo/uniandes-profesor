//! A course offering: the directory holding one semester of one course, marked by its `course.toml`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;

const CONFIG_NAME: &str = "course.toml";

/// This repository's root, where the shared LaTeX styles and guides live.
#[must_use]
pub fn base_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// Reads and validates a TOML file.
pub fn load_toml<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text =
        fs::read_to_string(path).with_context(|| format!("can't read {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("invalid config {}", path.display()))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Course {
    pub code: String,
    pub name: String,
    pub section: u32,
    pub semester: String,
    pub department: String,
    pub professor: String,
    /// Replaces the document header built from the code, section and name.
    header: Option<String>,
    /// LaTeX packages that every scaffolded homework and quiz loads.
    #[serde(default)]
    pub packages: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Offering {
    pub root: PathBuf,
    pub course: Course,
}

#[derive(Deserialize)]
struct CourseFile {
    course: Course,
}

/// The closest directory at or above `start` that holds a `course.toml`.
pub fn find_root(start: &Path) -> Result<PathBuf> {
    let start =
        start.canonicalize().with_context(|| format!("no such path: {}", start.display()))?;
    let root = start.ancestors().find(|directory| directory.join(CONFIG_NAME).is_file());
    match root {
        Some(root) => Ok(root.to_path_buf()),
        None => {
            bail!("{} is not inside a course offering (no {CONFIG_NAME} above it)", start.display())
        }
    }
}

impl Offering {
    /// Loads the offering that contains `start`.
    pub fn containing(start: &Path) -> Result<Self> {
        let root = find_root(start)?;
        let CourseFile { course } = load_toml(&root.join(CONFIG_NAME))?;
        Ok(Self { root, course })
    }

    /// Loads the offering that contains the current directory.
    pub fn current() -> Result<Self> {
        Self::containing(&env::current_dir()?)
    }

    #[must_use]
    pub fn header_text(&self) -> String {
        let Course { code, section, name, header, .. } = &self.course;
        header.clone().unwrap_or_else(|| format!("{code}, {section} -- {name}"))
    }

    fn build_dir(&self) -> PathBuf {
        self.root.join(".build")
    }

    /// This offering, its course (for material every semester shares) and the repository holding
    /// every course (so one course can reuse another's).
    fn material_roots(&self) -> impl Iterator<Item = &Path> {
        self.root.ancestors().take(3)
    }

    /// Where an `\input` path may start: any place with material, or this base repository. The first
    /// match wins, so an offering can replace shared material without changing it for past semesters.
    fn tex_roots(&self) -> Vec<PathBuf> {
        self.material_roots().chain([base_root()]).map(Path::to_path_buf).collect()
    }

    #[must_use]
    pub fn find_tex(&self, name: &str) -> Option<PathBuf> {
        self.tex_roots().into_iter().map(|root| root.join(name)).find(|path| path.is_file())
    }

    /// A file of this offering, its course or the repository holding every course. The first match
    /// wins, so an offering can replace shared material without changing it for past semesters.
    #[must_use]
    pub fn find_material(&self, name: &str) -> Option<PathBuf> {
        self.material_roots().map(|root| root.join(name)).find(|path| path.is_file())
    }

    /// The offering's path to a file inside it, as written in an `\input`.
    pub fn tex_path(&self, path: &Path) -> Result<String> {
        let relative = path
            .strip_prefix(&self.root)
            .with_context(|| format!("{} is outside {}", path.display(), self.root.display()))?;
        let text = relative
            .to_str()
            .with_context(|| format!("{} is not valid UTF-8", relative.display()))?;
        Ok(text.to_owned())
    }

    /// The search path TeX needs to find styles, inputs and figures.
    pub fn tex_inputs(&self) -> Result<String> {
        let mut paths = vec![PathBuf::from("."), self.build_dir()];
        paths.extend(self.root.parent().map(|course| course.join("latex")));
        paths.push(base_root().join("latex"));
        paths.extend(self.tex_roots());
        search_path(paths)
    }

    /// The search path biber needs to find bibliographies.
    pub fn bib_inputs(&self) -> Result<String> {
        let mut paths = vec![PathBuf::from(".")];
        paths.extend(self.tex_roots());
        search_path(paths)
    }

    /// Writes the `course-config` package, which the LaTeX classes read the header from.
    pub fn write_latex_config(&self) -> Result<()> {
        fs::create_dir_all(self.build_dir())?;
        let package = format!(
            "\\ProvidesPackage{{course-config}}[Generated from course.toml]\n\
             \\newcommand{{\\department}}{{{}}}\n\
             \\newcommand{{\\@course}}{{{}}}\n\
             \\endinput\n",
            self.course.department,
            self.header_text()
        );
        fs::write(self.build_dir().join("course-config.sty"), package)?;
        Ok(())
    }
}

fn search_path(mut paths: Vec<PathBuf>) -> Result<String> {
    // A trailing empty entry keeps TeX's own search path.
    paths.push(PathBuf::new());
    env::join_paths(paths)?
        .into_string()
        .map_err(|path| anyhow::anyhow!("search path is not valid UTF-8: {path:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_comes_from_the_course_config() {
        let root = base_root().join("example/2030-10");

        let offering = Offering::containing(&root.join("exams/exam-1")).unwrap();

        assert_eq!(offering.root, root.canonicalize().unwrap());
        assert_eq!(offering.header_text(), "ISIS-0000, 1 -- Curso de ejemplo");
    }

    #[test]
    fn an_offering_can_replace_material_its_course_shares() {
        let tmp = tempfile::tempdir().unwrap();
        let course = tmp.path().join("algorithms");
        let offering_root = course.join("2030-10");
        fs::create_dir_all(&offering_root).unwrap();
        fs::copy(
            base_root().join("example/2030-10").join(CONFIG_NAME),
            offering_root.join(CONFIG_NAME),
        )
        .unwrap();
        fs::write(course.join("guide.tex"), "shared").unwrap();
        let offering = Offering::containing(&offering_root).unwrap();
        let found = || fs::read_to_string(offering.find_tex("guide.tex").unwrap()).unwrap();

        assert_eq!(found(), "shared");
        fs::write(offering_root.join("guide.tex"), "this semester's").unwrap();
        assert_eq!(found(), "this semester's");
    }

    #[test]
    fn a_path_outside_any_offering_is_an_error() {
        assert!(find_root(Path::new("/")).is_err());
    }
}
