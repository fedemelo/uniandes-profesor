//! Builds the zip that creates a course in Brightspace, from the offering's list of what to publish.

mod package;
mod plan;
mod students;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};

use self::package::Package;
use self::plan::Plan;
use self::students::Students;
use crate::course::{Offering, load_toml};
use crate::files::PRIVATE_DIR;

const PLAN_PATH: &str = "bloque-neon/curso.toml";

/// Writes the offering's package into `.build/` and returns its path.
pub fn build(offering: &Offering) -> Result<PathBuf> {
    let mut plan: Plan = load_toml(&offering.root.join(PLAN_PATH))?;
    if plan.hidden {
        plan.hide_everything();
    }
    let students = Students::of_every_offering(offering)?;
    match students.count() {
        0 => println!(
            "WARNING: no {PRIVATE_DIR}/estudiantes.csv here, so nothing is checked for past students"
        ),
        count => println!("Checking against {count} past students..."),
    }
    let plan_text = fs::read_to_string(offering.root.join(PLAN_PATH))?;
    students.ensure_unmentioned(&plan_text, PLAN_PATH)?;

    let files = resolve_files(offering, &plan, &students)?;
    let package = Package::new(&offering.course, &plan, &files)?;
    let course = &offering.course;
    let path = offering.root.join(".build").join(format!(
        "bloque neon {} {}.zip",
        course.code.to_lowercase(),
        course.semester
    ));
    fs::create_dir_all(offering.root.join(".build"))?;
    package.write(&path)?;
    Ok(path)
}

/// The names of the assignments that Brightspace must be told are for groups, since a package can't
/// carry the groups themselves.
pub fn group_assignments(offering: &Offering) -> Result<Vec<String>> {
    let plan: Plan = load_toml(&offering.root.join(PLAN_PATH))?;
    let groups = plan.assignments.into_iter().filter(|assignment| assignment.group);
    Ok(groups.map(|assignment| assignment.name).collect())
}

/// Finds every file the plan names and rejects those with student data.
fn resolve_files(
    offering: &Offering,
    plan: &Plan,
    students: &Students,
) -> Result<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    let mut missing = Vec::new();
    for name in plan.files() {
        let Some(path) = offering.find_material(name) else {
            missing.push(name);
            continue;
        };
        students::ensure_public(&path)?;
        students.ensure_unmentioned(name, name)?;
        let content = fs::read(&path).with_context(|| format!("can't read {}", path.display()))?;
        if let Ok(text) = std::str::from_utf8(&content) {
            students.ensure_unmentioned(text, name)?;
        }
        files.insert(name.to_owned(), path);
    }
    if !missing.is_empty() {
        bail!("{PLAN_PATH} names files that don't exist:\n  {}", missing.join("\n  "));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::path::Path;

    use super::*;

    const COURSE: &str = r#"
[course]
code = "ISIS-0000"
name = "Curso"
section = 1
semester = "2031-10"
department = "D"
professor = "P"
"#;

    const SURVEY: &str = "<assessment title=\"Encuesta\" ident=\"res_survey_1\">\
        <is_active>yes</is_active></assessment>";

    /// A course whose previous semester had one student, and whose new one publishes `plan`.
    fn offering(root: &Path, plan: &str) -> Offering {
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write(
            "curso/2030-20/estudiantes/estudiantes.csv",
            "codigo,usuario,nombre\n203012345,a.perez,ana perez gomez\n",
        );
        write("curso/2031-10/course.toml", COURSE);
        write("curso/2031-10/bloque-neon/curso.toml", plan);
        write("curso/lecturas/grafos.txt", "Un grafo es un par.");
        write("curso/2031-10/notas.txt", "Ana Pérez Gómez sacó 5.");
        write("curso/2031-10/exams/exam-1/estudiantes/a.txt", "respuestas");
        Offering::containing(&root.join("curso/2031-10")).unwrap()
    }

    fn publishing(file: &str) -> String {
        format!("[[modules]]\ntitle = \"M\"\nitems = [{{ title = \"T\", file = \"{file}\" }}]\n")
    }

    #[test]
    fn publishes_material_that_the_course_shares() {
        let tmp = tempfile::tempdir().unwrap();
        let offering = offering(tmp.path(), &publishing("lecturas/grafos.txt"));

        let path = build(&offering).unwrap();

        let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        let mut text = String::new();
        zip.by_name("grafos.txt").unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, "Un grafo es un par.");
        assert!(zip.by_name("imsmanifest.xml").is_ok());
    }

    #[test]
    fn a_hidden_course_hides_every_part() {
        let tmp = tempfile::tempdir().unwrap();
        let plan = r#"
hidden = true
surveys = ["encuesta.xml"]

[[modules]]
title = "M"
items = [{ title = "S", items = [{ title = "T", file = "lecturas/grafos.txt" }] }]

[[assignments]]
name = "Tarea"
"#;
        let offering = offering(tmp.path(), plan);
        fs::write(offering.root.join("encuesta.xml"), SURVEY).unwrap();

        let path = build(&offering).unwrap();

        let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        let mut read = |name: &str| {
            let mut text = String::new();
            zip.by_name(name).unwrap().read_to_string(&mut text).unwrap();
            text
        };
        let manifest = read("imsmanifest.xml");
        assert!(manifest.contains("identifier=\"res_survey_1\""));
        assert_eq!(manifest.matches("<item ").count(), 3);
        assert_eq!(manifest.matches("isvisible=\"False\"").count(), 3);
        assert!(read("dropbox_d2l.xml").contains("is_hidden=\"true\""));
        assert!(read("survey_d2l_1.xml").contains("<is_active>no</is_active>"));
    }

    #[test]
    fn the_same_plan_always_builds_the_same_package() {
        let tmp = tempfile::tempdir().unwrap();
        let offering = offering(tmp.path(), &publishing("lecturas/grafos.txt"));
        let first = fs::read(build(&offering).unwrap()).unwrap();

        assert_eq!(fs::read(build(&offering).unwrap()).unwrap(), first);
    }

    #[test]
    fn rejects_student_data() {
        for file in ["exams/exam-1/estudiantes/a.txt", "notas.txt"] {
            let tmp = tempfile::tempdir().unwrap();
            let offering = offering(tmp.path(), &publishing(file));

            assert!(build(&offering).is_err(), "{file} was published");
        }
    }

    #[test]
    fn rejects_a_plan_that_mentions_a_past_student() {
        let tmp = tempfile::tempdir().unwrap();
        let plan = publishing("lecturas/grafos.txt").replace("\"T\"", "\"Notas de 203012345\"");

        assert!(build(&offering(tmp.path(), &plan)).is_err());
    }

    #[test]
    fn names_every_missing_file() {
        let tmp = tempfile::tempdir().unwrap();
        let offering = offering(tmp.path(), &publishing("lecturas/no-existe.pdf"));

        let error = build(&offering).unwrap_err().to_string();

        assert!(error.contains("lecturas/no-existe.pdf"), "{error}");
    }
}
