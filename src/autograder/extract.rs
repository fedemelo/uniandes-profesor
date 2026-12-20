//! Finds each student's code in a Brightspace export, in late submissions, or in plain folders.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;
use walkdir::WalkDir;

use super::language::Language;
use super::safe_zip::{self, ExtractError, Limits, MAX_TOTAL_BYTES};
use super::submission::Submission;
use crate::files::{file_name, has_extension, sorted_entries};

/// A student's folder in a Brightspace export, e.g.
/// "34561-465221 - Ana Pérez Gómez - 14 de agosto de 2026 2334".
static STUDENT_FOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?<student_id>\d+)-\d+ - (?<name>.+) - (?<timestamp>.+)$")
        .expect("the student folder pattern is valid")
});
static TIMESTAMP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\d{1,2}) de (\w+) de (\d{4}) (\d{3,4})").expect("the timestamp pattern is valid")
});
const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

/// Submissions that came some other way (e.g. by email) go in this folder next to the export: one
/// zip per student, named to a student by `mapping.csv`, since their names say nothing themselves.
const LATE_DIR: &str = "late-submissions";
const MAPPING_FILE: &str = "mapping.csv";
const MAX_NESTED_ZIP_DEPTH: usize = 3;

/// Loads submissions from a Brightspace export zip, or from a folder with one folder per submission.
pub fn load(source: &Path, extract_root: &Path) -> Result<Vec<Submission>> {
    if source.is_dir() {
        load_folders(source, extract_root)
    } else {
        load_export(source, extract_root)
    }
}

fn load_export(export_zip: &Path, extract_root: &Path) -> Result<Vec<Submission>> {
    fs::create_dir_all(extract_root)?;
    safe_zip::extract(export_zip, extract_root, &Limits::default())?;

    let mut latest: BTreeMap<String, Submission> = BTreeMap::new();
    for folder in sorted_entries(extract_root)? {
        if !folder.is_dir() {
            continue; // index.html and the like
        }
        let folder_name = file_name(&folder);
        let Some(parts) = STUDENT_FOLDER.captures(&folder_name) else {
            println!("! skipping '{folder_name}': not a Brightspace student folder");
            continue;
        };
        let mut notes = Vec::new();
        let submission = Submission {
            student_id: parts["student_id"].to_owned(),
            name: parts["name"].to_owned(),
            timestamp: parts["timestamp"].to_owned(),
            code_file: find_code_file(&folder, &mut notes)?,
            notes,
        };
        let is_superseded = latest.get(&submission.student_id).is_some_and(|existing| {
            timestamp_key(&existing.timestamp) > timestamp_key(&submission.timestamp)
        });
        if !is_superseded {
            latest.insert(submission.student_id.clone(), submission);
        }
    }

    let late_dir = export_zip.with_file_name(LATE_DIR);
    let mut late_submissions = load_late(&late_dir, extract_root)?;
    let normalized = |name: &str| name.trim().to_lowercase();
    for late in &mut late_submissions {
        let on_time =
            latest.values().find(|on_time| normalized(&on_time.name) == normalized(&late.name));
        if let Some(on_time) = on_time {
            late.notes.push(format!(
                "name matches an on-time Brightspace submission ({}); check for a duplicate",
                on_time.student_id
            ));
            println!("! '{}' appears both in the Brightspace export and in {LATE_DIR}/", late.name);
        }
    }

    let mut all: Vec<Submission> = latest.into_values().chain(late_submissions).collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(all)
}

/// A key that sorts Brightspace timestamps such as "15 de agosto de 2026 1300"; an unreadable one
/// sorts first.
fn timestamp_key(timestamp: &str) -> Option<(u32, usize, u32, u32)> {
    let parts = TIMESTAMP.captures(timestamp)?;
    let month = parts[2].to_lowercase();
    Some((
        parts[3].parse().ok()?,
        MONTHS.iter().position(|name| *name == month)?,
        parts[1].parse().ok()?,
        parts[4].parse().ok()?,
    ))
}

fn load_late(late_dir: &Path, extract_root: &Path) -> Result<Vec<Submission>> {
    if !late_dir.is_dir() {
        return Ok(Vec::new());
    }
    let zips = zips_in(late_dir)?;
    if zips.is_empty() {
        return Ok(Vec::new());
    }
    let mapping = read_mapping(&late_dir.join(MAPPING_FILE))?;
    let unmapped: Vec<String> =
        zips.iter().map(|zip| file_name(zip)).filter(|name| !mapping.contains_key(name)).collect();
    if !unmapped.is_empty() {
        bail!("{LATE_DIR}/{MAPPING_FILE} has no entry for: {}", unmapped.join(", "));
    }

    let mut submissions = Vec::new();
    for zip_path in zips {
        let zip_name = file_name(&zip_path);
        let name = &mapping[&zip_name];
        let student_id = format!("late-{}", slugify(name));
        let target = extract_root.join(&student_id);
        fs::create_dir_all(&target)?;
        let mut notes =
            vec![format!("late submission: collected outside Brightspace via {LATE_DIR}/")];
        let code_file = match safe_zip::extract(&zip_path, &target, &Limits::default()) {
            Ok(_) => find_code_file(&target, &mut notes)?,
            Err(ExtractError::Rejected(reason)) => {
                notes.push(format!("rejected {reason}"));
                None
            }
            Err(error) => return Err(error.into()),
        };
        submissions.push(Submission {
            student_id,
            name: name.clone(),
            timestamp: String::new(),
            code_file,
            notes,
        });
    }
    Ok(submissions)
}

fn read_mapping(path: &Path) -> Result<HashMap<String, String>> {
    let mut reader =
        csv::ReaderBuilder::new().has_headers(false).flexible(true).from_path(path).with_context(
            || {
                format!(
                    "{} must map each late zip to a student name, e.g. 'Tarea.zip,Full Name'",
                    path.display()
                )
            },
        )?;
    let mut mapping = HashMap::new();
    for row in reader.records() {
        let row = row?;
        let fields: Vec<&str> = row.iter().map(str::trim).collect();
        match fields.as_slice() {
            ["zip", "name"] => {}
            [zip, name] => {
                mapping.insert((*zip).to_owned(), (*name).to_owned());
            }
            _ => bail!("{}: malformed row {fields:?}, expected 'zip,name'", path.display()),
        }
    }
    Ok(mapping)
}

fn slugify(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Each folder is copied first: looking for the code unzips archives in place, and the originals
/// must stay untouched.
fn load_folders(source: &Path, extract_root: &Path) -> Result<Vec<Submission>> {
    let mut submissions = Vec::new();
    for folder in sorted_entries(source)? {
        let name = file_name(&folder);
        if !folder.is_dir() || name.starts_with('.') {
            continue;
        }
        let target = extract_root.join(&name);
        copy_directory(&folder, &target)?;
        let mut notes = Vec::new();
        submissions.push(Submission {
            student_id: name.clone(),
            name,
            timestamp: String::new(),
            code_file: find_code_file(&target, &mut notes)?,
            notes,
        });
    }
    Ok(submissions)
}

fn copy_directory(source: &Path, target: &Path) -> Result<()> {
    for entry in WalkDir::new(source).follow_links(true) {
        let entry = entry?;
        let destination = target.join(entry.path().strip_prefix(source)?);
        if entry.file_type().is_dir() {
            fs::create_dir_all(destination)?;
        } else {
            fs::copy(entry.path(), destination)?;
        }
    }
    Ok(())
}

fn find_code_file(folder: &Path, notes: &mut Vec<String>) -> Result<Option<PathBuf>> {
    NestedZips { notes, extracted_bytes: 0 }.unzip_all(folder, 0)?;

    let mut candidates = Vec::new();
    for entry in WalkDir::new(folder) {
        let entry = entry?;
        // Zips built on macOS carry a "._<name>" stub next to each file, with the same extension.
        let is_stub = entry.file_name().to_string_lossy().starts_with("._");
        if entry.file_type().is_file() && !is_stub && Language::detect(entry.path()).is_some() {
            candidates.push(entry.into_path());
        }
    }
    candidates.sort();

    let shown = |path: &PathBuf| {
        let relative = path.strip_prefix(folder).unwrap_or(path);
        relative.display().to_string()
    };
    match candidates.as_slice() {
        [] => notes.push("no code file found".to_owned()),
        [_] => {}
        [first, ..] => notes.push(format!(
            "multiple candidate code files found, picked {}: {}",
            shown(first),
            candidates.iter().map(shown).collect::<Vec<_>>().join(", ")
        )),
    }
    Ok(candidates.into_iter().next())
}

/// Unzips a student's own archives, which may hold more archives. Each zip has its own size cap, so
/// the total is capped too.
struct NestedZips<'a> {
    notes: &'a mut Vec<String>,
    extracted_bytes: u64,
}

impl NestedZips<'_> {
    fn unzip_all(&mut self, folder: &Path, depth: usize) -> Result<()> {
        let zips = zips_in(folder)?;
        if depth >= MAX_NESTED_ZIP_DEPTH {
            if !zips.is_empty() {
                self.notes.push(format!(
                    "stopped unzipping nested archives: more than {MAX_NESTED_ZIP_DEPTH} levels"
                ));
            }
            return Ok(());
        }
        for zip_path in zips {
            if self.extracted_bytes > MAX_TOTAL_BYTES {
                return Ok(());
            }
            let target = zip_path.with_extension("");
            fs::create_dir_all(&target)?;
            match safe_zip::extract(&zip_path, &target, &Limits::default()) {
                Ok(bytes) => self.extracted_bytes += bytes,
                Err(ExtractError::Rejected(reason)) => {
                    self.notes.push(format!("rejected nested archive {reason}"));
                    continue;
                }
                Err(error) => return Err(error.into()),
            }
            if self.extracted_bytes > MAX_TOTAL_BYTES {
                self.notes.push(format!(
                    "stopped unzipping nested archives: more than {MAX_TOTAL_BYTES} bytes in total"
                ));
                return Ok(());
            }
            self.unzip_all(&target, depth + 1)?;
        }
        Ok(())
    }
}

fn zips_in(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut entries = sorted_entries(folder)?;
    entries.retain(|path| path.is_file() && has_extension(path, "zip"));
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use zip::CompressionMethod::{Deflated, Stored};

    use super::super::safe_zip::test_support::write_zip;
    use super::*;

    const ON_TIME: (&str, &[u8]) =
        ("11111-465221 - On Time - 15 de agosto de 2026 1200/sol.py", b"print(1)");

    struct Export {
        tmp: tempfile::TempDir,
    }

    impl Export {
        fn new(files: &[(&str, &[u8])]) -> Self {
            let export = Self { tmp: tempfile::tempdir().unwrap() };
            // Stored, because compressing an already compressed nested zip can look like a bomb.
            let files = [&[("index.html", b"<html>".as_slice())], files].concat();
            write_zip(&export.path(), Stored, &files);
            export
        }

        fn path(&self) -> PathBuf {
            self.tmp.path().join("submissions/export.zip")
        }

        fn load(&self) -> Result<Vec<Submission>> {
            load(&self.path(), &self.tmp.path().join("work"))
        }

        fn add_late(&self, zip_name: &str, mapping: Option<&str>) {
            let late_dir = self.tmp.path().join("submissions").join(LATE_DIR);
            write_zip(&late_dir.join(zip_name), Deflated, &[("Tarea 2/solucion.py", b"late")]);
            if let Some(mapping) = mapping {
                fs::write(late_dir.join(MAPPING_FILE), mapping).unwrap();
            }
        }
    }

    fn code(submission: &Submission) -> Vec<u8> {
        fs::read(submission.code_file.as_ref().unwrap()).unwrap()
    }

    fn zip_bytes(files: &[(&str, &[u8])]) -> Vec<u8> {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("nested.zip");
        write_zip(&path, Deflated, files);
        fs::read(path).unwrap()
    }

    #[test]
    fn parses_the_folder_name_and_finds_only_code() {
        let folder = "11111-465221 - Legit Student - 15 de agosto de 2026 1200";
        let export = Export::new(&[
            (&format!("{folder}/sol.py"), b"print(1)"),
            (&format!("{folder}/writeup.pdf"), b"%PDF-fake"),
            (&format!("{folder}/stray.tex"), b"not code"),
            (&format!("{folder}/__MACOSX/._sol.py"), b"not real code"),
        ]);

        let submissions = export.load().unwrap();

        assert_eq!(submissions.len(), 1);
        assert_eq!(submissions[0].student_id, "11111");
        assert_eq!(submissions[0].name, "Legit Student");
        assert_eq!(code(&submissions[0]), b"print(1)");
        assert!(submissions[0].notes.is_empty());
    }

    #[test]
    fn keeps_the_latest_resubmission() {
        let export = Export::new(&[
            ("3-465221 - Again - 15 de agosto de 2026 1000/sol.py", b"old"),
            ("3-465221 - Again - 15 de agosto de 2026 1800/sol.py", b"new"),
            ("3-465221 - Again - 16 de julio de 2026 1900/sol.py", b"oldest"),
        ]);

        let submissions = export.load().unwrap();

        assert_eq!(submissions.len(), 1);
        assert_eq!(code(&submissions[0]), b"new");
    }

    #[test]
    fn unzips_a_nested_student_archive() {
        let nested = zip_bytes(&[("sol.py", b"nested")]);
        let export =
            Export::new(&[("4-465221 - Zipper - 15 de agosto de 2026 1000/Tarea.zip", &nested)]);

        assert_eq!(code(&export.load().unwrap()[0]), b"nested");
    }

    #[test]
    fn a_bad_student_zip_does_not_break_the_others() {
        let bomb = zip_bytes(&[("bomb.bin", &vec![0; 5_000_000])]);
        let export = Export::new(&[
            ("5-465221 - A Bomb - 15 de agosto de 2026 1000/Tarea.zip", &bomb),
            ("6-465221 - B Corrupt - 15 de agosto de 2026 1000/Tarea.zip", b"not a zip"),
            ("7-465221 - C Legit - 15 de agosto de 2026 1000/sol.py", b"print(1)"),
        ]);

        let submissions = export.load().unwrap();

        for bad in &submissions[..2] {
            assert!(bad.code_file.is_none());
            assert!(bad.notes[0].starts_with("rejected nested archive"), "{:?}", bad.notes);
        }
        assert_eq!(code(&submissions[2]), b"print(1)");
    }

    #[test]
    fn folds_in_a_late_submission_named_by_the_mapping() {
        let export = Export::new(&[ON_TIME]);
        export.add_late("Tarea 2.zip", Some("zip,name\nTarea 2.zip,Ana Pérez Gómez\n"));

        let submissions = export.load().unwrap();

        assert_eq!(submissions.len(), 2);
        assert_eq!(submissions[0].name, "Ana Pérez Gómez");
        assert_eq!(code(&submissions[0]), b"late");
        assert!(submissions[0].notes[0].contains("late submission"));
    }

    #[test]
    fn a_late_submission_with_an_on_time_name_is_flagged() {
        let export = Export::new(&[ON_TIME]);
        export.add_late("Tarea.zip", Some("Tarea.zip,on time\n"));

        let submissions = export.load().unwrap();

        assert_eq!(submissions.len(), 2);
        assert!(submissions[1].notes.iter().any(|note| note.contains("duplicate")));
    }

    #[test]
    fn a_late_zip_without_a_name_is_an_error() {
        for mapping in [None, Some("zip,name\nOther.zip,Someone Else\n")] {
            let export = Export::new(&[ON_TIME]);
            export.add_late("Unmapped.zip", mapping);

            assert!(export.load().is_err(), "{mapping:?}");
        }
    }

    #[test]
    fn each_folder_is_a_submission_and_the_originals_stay_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("student-submissions");
        write_zip(
            &source.join("group-1/entrega.zip"),
            Deflated,
            &[("ProblemaP1.java", b"class ProblemaP1 {}")],
        );
        fs::create_dir_all(source.join("group-2")).unwrap();

        let submissions = load(&source, &tmp.path().join("work")).unwrap();

        let names: Vec<_> = submissions.iter().map(|submission| &submission.name).collect();
        assert_eq!(names, ["group-1", "group-2"]);
        assert_eq!(code(&submissions[0]), b"class ProblemaP1 {}");
        assert_eq!(submissions[1].notes, ["no code file found"]);
        assert_eq!(sorted_entries(&source.join("group-1")).unwrap().len(), 1);
    }
}
