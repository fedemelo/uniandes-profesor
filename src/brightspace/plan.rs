//! What an offering publishes in Brightspace, as written in its `bloque-neon/curso.toml`.

use jiff::civil::DateTime;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// Hides everything from students, whatever each item says.
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub modules: Vec<Module>,
    #[serde(default)]
    pub grade_categories: Vec<GradeCategory>,
    #[serde(default)]
    pub assignments: Vec<Assignment>,
    /// Surveys exported from Brightspace, as `survey_d2l_*.xml` files.
    #[serde(default)]
    pub surveys: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Module {
    pub title: String,
    /// HTML.
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub hidden: bool,
    pub items: Vec<Item>,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "RawItem")]
pub struct Item {
    pub title: String,
    pub description: String,
    pub hidden: bool,
    pub content: Content,
}

#[derive(Debug)]
pub enum Content {
    /// A path from the offering, its course or the repository, whichever has it first.
    File(String),
    Link(String),
    Module(Vec<Item>),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawItem {
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    hidden: bool,
    file: Option<String>,
    link: Option<String>,
    items: Option<Vec<Item>>,
}

impl TryFrom<RawItem> for Item {
    type Error = String;

    fn try_from(raw: RawItem) -> Result<Self, String> {
        let RawItem { title, description, hidden, file, link, items } = raw;
        let content = match (file, link, items) {
            (Some(file), None, None) => Content::File(file),
            (None, Some(link), None) => Content::Link(link),
            (None, None, Some(items)) => Content::Module(items),
            _ => return Err(format!("'{title}' needs exactly one of file, link or items")),
        };
        Ok(Self { title, description, hidden, content })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GradeCategory {
    pub name: String,
    /// Percentage of the final grade, split evenly among its grades.
    pub weight: f64,
    pub grades: Vec<Grade>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grade {
    pub name: String,
    pub out_of: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    pub name: String,
    /// The name of the grade it feeds.
    pub grade: Option<String>,
    /// Missing when it isn't graded.
    pub out_of: Option<f64>,
    #[serde(default)]
    pub group: bool,
    #[serde(default)]
    pub hidden: bool,
    /// HTML.
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub attachments: Vec<String>,
    /// Bogotá time.
    pub opens: Option<DateTime>,
    /// Bogotá time.
    pub closes: Option<DateTime>,
}

impl Plan {
    /// Marks every module, item and assignment as hidden.
    pub fn hide_everything(&mut self) {
        fn hide(items: &mut [Item]) {
            for item in items {
                item.hidden = true;
                if let Content::Module(items) = &mut item.content {
                    hide(items);
                }
            }
        }
        self.hidden = true;
        for module in &mut self.modules {
            module.hidden = true;
            hide(&mut module.items);
        }
        for assignment in &mut self.assignments {
            assignment.hidden = true;
        }
    }

    /// Every file the plan publishes.
    pub fn files(&self) -> Vec<&str> {
        fn collect<'plan>(items: &'plan [Item], files: &mut Vec<&'plan str>) {
            for item in items {
                match &item.content {
                    Content::File(file) => files.push(file),
                    Content::Module(items) => collect(items, files),
                    Content::Link(_) => {}
                }
            }
        }
        let mut files = Vec::new();
        for module in &self.modules {
            collect(&module.items, &mut files);
        }
        files.extend(self.assignments.iter().flat_map(|a| &a.attachments).map(String::as_str));
        files.extend(self.surveys.iter().map(String::as_str));
        files
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_a_file_a_link_or_a_module() {
        let parse = |item: &str| {
            toml::from_str::<Plan>(&format!("[[modules]]\ntitle = \"M\"\nitems = [{item}]"))
        };

        assert!(parse(r#"{ title = "T", link = "https://example.com" }"#).is_ok());
        assert!(parse(r#"{ title = "T" }"#).is_err());
        assert!(parse(r#"{ title = "T", file = "a", link = "b" }"#).is_err());
    }
}
