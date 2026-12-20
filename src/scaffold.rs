//! Scaffolds a homework's or quiz's file tree, per `docs/homework.md` and `docs/quizzes.md`.
//!
//! Writes only skeleton `.tex` files; no problem content.

use std::fs;
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;

use crate::course::Offering;

static SLUG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\d+(?:v\d+)?)-[a-z0-9-]+$").expect("the slug pattern is valid")
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Kind {
    Homework,
    Quiz,
}

/// Creates the tree for `slug` (`<N>-<slug-kebab>`) in the offering.
pub fn scaffold(offering: &Offering, kind: Kind, slug: &str, name: &str) -> Result<()> {
    let number = match SLUG.captures(slug) {
        Some(parts) => parts[1].to_owned(),
        None => bail!("'{slug}' must look like '<N>-<slug-kebab>', e.g. '6-ruta-optima'"),
    };
    let (folder, files) = match kind {
        Kind::Homework => ("homework", homework_files(offering, slug, &number, name)),
        Kind::Quiz => ("quizzes", quiz_files(offering, slug, &number, name)),
    };
    let target = offering.root.join(folder).join(slug);
    if target.exists() {
        bail!("{} already exists", target.display());
    }
    for (path, content) in files {
        let path = target.join("tex").join(path);
        let parent = path.parent().context("every scaffolded file has a directory")?;
        fs::create_dir_all(parent)?;
        fs::write(path, content)?;
    }
    println!("Created {}", target.display());
    Ok(())
}

/// A document that only sets up the header and inputs its content.
struct Driver<'a> {
    title: String,
    packages: &'a [&'a str],
    settings: &'a str,
    body: String,
}

impl Driver<'_> {
    fn render(&self, offering: &Offering) -> String {
        let own_packages = offering.course.packages.iter().map(String::as_str);
        let packages: Vec<String> = own_packages
            .chain(self.packages.iter().copied())
            .map(|package| format!("\\usepackage{{{package}}}\n"))
            .collect();
        let packages = packages.concat();
        format!(
            "% !TeX spellcheck = es_ANY\n\\documentclass{{doc}}\n\n{packages}\n\
             \\title{{{}}}\n\\professor{{{}}}\n{}\n\
             \\begin{{document}}\n\\makedocheader\n{}\n\\end{{document}}\n",
            self.title, offering.course.professor, self.settings, self.body
        )
    }
}

fn solution_driver(offering: &Offering, title: String, tex: &str) -> String {
    let driver = Driver {
        title,
        packages: &[],
        settings: "",
        body: format!("\\soluciontrue\n\\input{{{tex}/solucion/solucion}}\n"),
    };
    driver.render(offering)
}

fn homework_files(
    offering: &Offering,
    slug: &str,
    number: &str,
    name: &str,
) -> Vec<(String, String)> {
    let tex = format!("homework/{slug}/tex");
    let assignment = Driver {
        title: format!("Tarea semana {number}: {name}"),
        packages: &[],
        settings: "\\dateout{TODO}\n\\duedate{TODO}\n",
        body: ["problema", "tarea/entrada-salida", "tarea/entregables"]
            .map(|input| format!("\\input{{{tex}/{input}}}\n"))
            .concat(),
    };
    let solution_title = format!("Solución tarea semana {number}: {name}");
    vec![
        ("problema.tex".to_owned(), "\\section{Problema}\n".to_owned()),
        ("tarea/entrada-salida.tex".to_owned(), "\\subsection{Entrada y salida}\n".to_owned()),
        ("tarea/entregables.tex".to_owned(), "\\subsection{Entregables}\n".to_owned()),
        (format!("tarea/{slug}.tex"), assignment.render(offering)),
        ("solucion/solucion.tex".to_owned(), String::new()),
        (format!("solucion/{slug}-solucion.tex"), solution_driver(offering, solution_title, &tex)),
    ]
}

fn quiz_files(offering: &Offering, slug: &str, number: &str, name: &str) -> Vec<(String, String)> {
    let tex = format!("quizzes/{slug}/tex");
    let quiz = Driver {
        title: format!("Quiz {number}: {name}"),
        packages: &["quiz"],
        settings: "\\presentationdate{TODO}\n",
        body: format!("\\quizidentification\n\\input{{{tex}/quiz/problema}}\n\\quizback\n"),
    };
    let solution_title = format!("Solución quiz {number}: {name}");
    vec![
        ("quiz/problema.tex".to_owned(), "\\section{Problema}\n".to_owned()),
        (format!("quiz/{slug}.tex"), quiz.render(offering)),
        ("solucion/solucion.tex".to_owned(), String::new()),
        (format!("solucion/{slug}-solucion.tex"), solution_driver(offering, solution_title, &tex)),
    ]
}
