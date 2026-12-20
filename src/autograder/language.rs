//! The languages students may submit, and how each is compiled and run.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

use super::sandbox::Sandbox;

const COMPILE_TIMEOUT: Duration = Duration::from_secs(30);

static PUBLIC_CLASS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bpublic\s+(?:(?:final|abstract|static|strictfp|sealed)\s+)*class\s+(\w+)")
        .expect("the public class pattern is valid")
});
static CLASS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bclass\s+(\w+)").expect("the class pattern is valid"));
static STRING_OR_CHAR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'"#).expect("the literal pattern is valid")
});
static COMMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)/\*.*?\*/|//[^\n]*").expect("the comment pattern is valid"));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Python,
    C,
    Java,
}

/// A submission's code, copied into a sandbox directory.
#[derive(Debug, PartialEq, Eq)]
struct Staged {
    compile: Option<Vec<String>>,
    run: Vec<String>,
}

/// What came of preparing a submission to run.
#[derive(Debug, PartialEq, Eq)]
pub enum Preparation {
    Ready(Vec<String>),
    CompileError(String),
}

fn command<const N: usize>(words: [&str; N]) -> Vec<String> {
    words.map(str::to_owned).to_vec()
}

impl Language {
    pub fn detect(code_file: &Path) -> Option<Self> {
        match code_file.extension()?.to_str()? {
            "py" => Some(Self::Python),
            "c" => Some(Self::C),
            "java" => Some(Self::Java),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Python => "Python",
            Self::C => "C",
            Self::Java => "Java",
        }
    }

    fn stage(self, source: &Path, workdir: &Path) -> io::Result<Staged> {
        let (file_name, staged) = match self {
            Self::Python => (
                "main.py".to_owned(),
                Staged { compile: None, run: command(["python3", "main.py"]) },
            ),
            Self::C => (
                "main.c".to_owned(),
                Staged {
                    compile: Some(command(["gcc", "-O2", "-o", "main", "main.c"])),
                    run: command(["./main"]),
                },
            ),
            Self::Java => {
                let class = java_main_class(&String::from_utf8_lossy(&fs::read(source)?));
                let file_name = format!("{class}.java");
                let staged = Staged {
                    compile: Some(command(["javac", &file_name])),
                    run: command(["java", &class]),
                };
                (file_name, staged)
            }
        };
        fs::copy(source, workdir.join(file_name))?;
        Ok(staged)
    }

    /// Copies the code into `workdir` and compiles it if the language needs it.
    pub fn prepare(
        self,
        source: &Path,
        workdir: &Path,
        sandbox: &dyn Sandbox,
    ) -> io::Result<Preparation> {
        let staged = self.stage(source, workdir)?;
        if let Some(compile) = staged.compile {
            let outcome = sandbox.run(workdir, &compile, b"", COMPILE_TIMEOUT)?;
            if !outcome.exit.is_success() {
                let stderr = String::from_utf8_lossy(&outcome.stderr).into_owned();
                return Ok(Preparation::CompileError(stderr));
            }
        }
        Ok(Preparation::Ready(staged.run))
    }
}

/// The class javac expects the file to be named after: the public one, which may come after a
/// helper class.
fn java_main_class(source: &str) -> String {
    // Literals go first, so that a comment marker inside a string isn't taken for a comment. Then
    // comments, so that a commented-out class isn't taken for the real one.
    let without_literals = STRING_OR_CHAR.replace_all(source, "\"\"");
    let code = COMMENT.replace_all(&without_literals, " ");
    PUBLIC_CLASS
        .captures(&code)
        .or_else(|| CLASS.captures(&code))
        .map_or_else(|| "Main".to_owned(), |class| class[1].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage(file_name: &str, content: &str) -> (tempfile::TempDir, Staged) {
        let source_dir = tempfile::tempdir().unwrap();
        let source = source_dir.path().join(file_name);
        fs::write(&source, content).unwrap();
        let workdir = tempfile::tempdir().unwrap();
        let language = Language::detect(&source).unwrap();
        let staged = language.stage(&source, workdir.path()).unwrap();
        (workdir, staged)
    }

    #[test]
    fn python_runs_without_compiling() {
        let (workdir, staged) = stage("weird_name.py", "print('hi')\n");

        assert_eq!(staged.compile, None);
        assert_eq!(staged.run, ["python3", "main.py"]);
        let copied = fs::read_to_string(workdir.path().join("main.py")).unwrap();
        assert_eq!(copied, "print('hi')\n");
    }

    #[test]
    fn c_is_compiled_with_gcc() {
        let (workdir, staged) = stage("sol.c", "int main() { return 0; }\n");

        assert_eq!(staged.compile.unwrap(), ["gcc", "-O2", "-o", "main", "main.c"]);
        assert_eq!(staged.run, ["./main"]);
        assert!(workdir.path().join("main.c").is_file());
    }

    #[test]
    fn java_files_are_named_after_their_class() {
        let (workdir, staged) = stage("anything.java", "public class Solution {}\n");

        assert!(workdir.path().join("Solution.java").is_file());
        assert_eq!(staged.compile.unwrap(), ["javac", "Solution.java"]);
        assert_eq!(staged.run, ["java", "Solution"]);
    }

    #[test]
    fn the_java_main_class_is_the_real_public_one() {
        for (reason, source, expected) in [
            ("helper first", "class Node {}\npublic class Main {}", "Main"),
            ("modifiers", "class Node {}\npublic final class Main {}", "Main"),
            ("no class", "// not really java\n", "Main"),
            ("no public class", "class Solution {}", "Solution"),
            (
                "commented out",
                "// public class Old {}\n/* public class AlsoOld {} */\npublic class Solution {}",
                "Solution",
            ),
            (
                "comment marker in a string",
                "class A { String s = \"/* not a comment */\"; }\npublic class Solution {}",
                "Solution",
            ),
        ] {
            assert_eq!(java_main_class(source), expected, "{reason}");
        }
    }

    #[test]
    fn detects_the_language_by_extension() {
        for (file, expected) in [
            ("sol.py", Some(Language::Python)),
            ("Sol.java", Some(Language::Java)),
            ("sol.c", Some(Language::C)),
            ("notes.tex", None),
        ] {
            assert_eq!(Language::detect(Path::new(file)), expected, "{file}");
        }
    }
}
