//! Brightspace's own package format: an IMS manifest, plus one XML file per tool.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::plan::{Assignment, Content, GradeCategory, Item, Plan};
use crate::course::Course;
use crate::files::file_name;

const XML_DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const NAMESPACES: &str = "xmlns:d2l_2p0=\"http://desire2learn.com/xsd/d2lcp_v2p0\" \
     xmlns:imsmd=\"http://www.imsglobal.org/xsd/imsmd_rootv1p2p1\" \
     xmlns=\"http://www.imsglobal.org/xsd/imscp_v1p1\"";
const TIME_ZONE: &str = "America/Bogota";

#[derive(Debug)]
enum Source {
    Text(String),
    File(PathBuf),
}

/// The files of a package, by their path in the zip.
#[derive(Debug, Default)]
pub struct Package {
    entries: BTreeMap<String, Source>,
}

impl Package {
    /// `files` says where each file the plan names is.
    pub fn new(course: &Course, plan: &Plan, files: &BTreeMap<String, PathBuf>) -> Result<Self> {
        let mut package = Self::default();
        let mut manifest = Manifest::default();
        for module in &plan.modules {
            manifest.open_item(&Entry {
                title: &module.title,
                description: &module.description,
                hidden: module.hidden,
                material: "contentmodule",
                href: "",
            });
            package.add_items(&module.items, files, &mut manifest)?;
            manifest.close_item();
        }

        let mut grades = GradeCodes::default();
        if !plan.grade_categories.is_empty() {
            let xml = grades_xml(&plan.grade_categories, &mut grades);
            package.add_tool("grades", xml, &mut manifest);
        }
        if !plan.assignments.is_empty() {
            let xml = package.assignments_xml(&plan.assignments, files, &grades)?;
            package.add_tool("dropbox", xml, &mut manifest);
        }
        for (position, survey) in (1..).zip(&plan.surveys) {
            let name = format!("survey_d2l_{position}.xml");
            let xml = survey_xml(&files[survey], plan.hidden)?;
            let identifier = survey_identifier(&xml)
                .with_context(|| format!("{survey} isn't a survey exported from Brightspace"))?;
            manifest.add_resource(identifier, "d2lsurvey", &name);
            package.add_text(&name, xml);
        }
        package.add_text("imsmanifest.xml", manifest.render(course));
        Ok(package)
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let file = File::create(path).with_context(|| format!("can't write {}", path.display()))?;
        let mut zip = ZipWriter::new(file);
        // The default timestamp is constant, which keeps the package reproducible.
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, source) in &self.entries {
            zip.start_file(name, options)?;
            match source {
                Source::Text(text) => zip.write_all(text.as_bytes())?,
                Source::File(path) => zip.write_all(&fs::read(path)?)?,
            }
        }
        zip.finish()?;
        Ok(())
    }

    fn add_text(&mut self, name: &str, text: String) {
        self.entries.insert(name.to_owned(), Source::Text(text));
    }

    fn add_tool(&mut self, tool: &str, xml: String, manifest: &mut Manifest) {
        let name = format!("{tool}_d2l.xml");
        manifest.add_resource(&format!("res_{tool}"), &format!("d2l{tool}"), &name);
        self.add_text(&name, format!("{XML_DECLARATION}{xml}"));
    }

    /// Adds a file to `directory` under its own name, which it returns with the directory.
    fn add_file(&mut self, directory: &str, path: &Path) -> Result<String> {
        let name = format!("{directory}{}", file_name(path));
        match self.entries.get(&name) {
            Some(Source::File(existing)) if existing != path => bail!(
                "{} and {} would have the same name in Brightspace",
                existing.display(),
                path.display()
            ),
            _ => self.entries.insert(name.clone(), Source::File(path.to_owned())),
        };
        Ok(name)
    }

    fn add_items(
        &mut self,
        items: &[Item],
        files: &BTreeMap<String, PathBuf>,
        manifest: &mut Manifest,
    ) -> Result<()> {
        for item in items {
            let (material, href) = match &item.content {
                Content::File(file) => ("content", self.add_file("", &files[file])?),
                Content::Link(link) => ("contentlink", link.clone()),
                Content::Module(_) => ("contentmodule", String::new()),
            };
            manifest.open_item(&Entry {
                title: &item.title,
                description: &item.description,
                hidden: item.hidden,
                material,
                href: &href,
            });
            if let Content::Module(items) = &item.content {
                self.add_items(items, files, manifest)?;
            }
            manifest.close_item();
        }
        Ok(())
    }

    fn assignments_xml(
        &mut self,
        assignments: &[Assignment],
        files: &BTreeMap<String, PathBuf>,
        grades: &GradeCodes,
    ) -> Result<String> {
        let mut xml =
            "<dropbox xmlns:d2l_2p0=\"http://desire2learn.com/xsd/d2lcp_v2p0\">".to_owned();
        for (position, assignment) in (1..).zip(assignments) {
            for attachment in &assignment.attachments {
                self.add_file(&format!("_attachment_dropbox/{position}/"), &files[attachment])?;
            }
            let grade = match &assignment.grade {
                Some(name) => format!(" grade_item=\"{}\"", grades.code(name, assignment)?),
                None => String::new(),
            };
            let out_of = match assignment.out_of {
                Some(points) => format!(" out_of=\"{points}\""),
                None => String::new(),
            };
            write!(
                xml,
                "<folder name=\"{}\" id=\"{position}\" submission_type=\"0\" \
                 completion_type=\"0\" allowable_file_type=\"0\" folder_type=\"2\" \
                 sort_order=\"{position}\"{out_of}{grade} folder_is_retricted=\"false\" \
                 files_per_submission=\"0\" submissions=\"2\" resource_code=\"{}\" \
                 is_hidden=\"{}\" is_anonymous=\"false\">\
                 <instructions text_type=\"text/html\"><text>{}</text></instructions>",
                escape(&assignment.name),
                resource_code(Kind::Assignment, position),
                assignment.hidden,
                escape(&assignment.instructions),
            )?;
            for (edge, date) in [("start", assignment.opens), ("end", assignment.closes)] {
                if let Some(date) = date {
                    write!(
                        xml,
                        "<availability_{edge}><availability_date>{}</availability_date>\
                         <availability_type>{}</availability_type></availability_{edge}>",
                        utc(date)?,
                        if edge == "start" { 2 } else { 1 },
                    )?;
                }
            }
            xml.push_str("<attachment_set><links /></attachment_set></folder>");
        }
        xml.push_str("</dropbox>");
        Ok(xml)
    }
}

/// A line of the content tree.
struct Entry<'a> {
    title: &'a str,
    /// HTML.
    description: &'a str,
    hidden: bool,
    material: &'a str,
    href: &'a str,
}

/// The content tree and the list of resources, as the manifest needs them.
#[derive(Debug, Default)]
struct Manifest {
    items: String,
    resources: String,
    next_id: usize,
}

impl Manifest {
    fn open_item(&mut self, entry: &Entry) {
        let Entry { title, description, hidden, material, href } = *entry;
        self.next_id += 1;
        let id = self.next_id;
        let visibility = if hidden { " isvisible=\"False\"" } else { "" };
        let resource = format!("RES_CONTENT_{id}");
        self.items += &format!(
            "<item identifier=\"{id}\" identifierref=\"{resource}\" d2l_2p0:id=\"{id}\" \
             d2l_2p0:resource_code=\"{}\" description=\"{}\" completion_type=\"2\"{visibility}>\
             <title>{}</title>\n",
            resource_code(Kind::Content, id),
            escape(description),
            escape(title),
        );
        self.add_resource(&resource, material, href);
    }

    fn close_item(&mut self) {
        self.items.push_str("</item>\n");
    }

    fn add_resource(&mut self, identifier: &str, material: &str, href: &str) {
        let target = if material == "contentlink" { "_blank" } else { "" };
        self.resources += &format!(
            "<resource identifier=\"{}\" type=\"webcontent\" d2l_2p0:material_type=\"{material}\" \
             d2l_2p0:link_target=\"{target}\" href=\"{}\" title=\"\" />\n",
            escape(identifier),
            escape(href),
        );
    }

    fn render(&self, course: &Course) -> String {
        let Self { items, resources, .. } = self;
        format!(
            "{XML_DECLARATION}<manifest identifier=\"D2L_1\" {NAMESPACES}>\n\
             <metadata><imsmd:lom><imsmd:general><imsmd:title>\
             <imsmd:langstring xml:lang=\"es-CO\">{}</imsmd:langstring>\
             </imsmd:title></imsmd:general></imsmd:lom></metadata>\n\
             <organizations default=\"d2l_orgs\"><organization identifier=\"d2l_org\">\n{items}\
             </organization></organizations>\n<resources>\n{resources}</resources>\n</manifest>\n",
            escape(&course.name),
        )
    }
}

/// The code of each grade, by name, so assignments can point to it.
#[derive(Debug, Default)]
struct GradeCodes(BTreeMap<String, String>);

impl GradeCodes {
    fn code(&self, name: &str, assignment: &Assignment) -> Result<&str> {
        let code = self.0.get(name).with_context(|| {
            format!("'{}' feeds the grade '{name}', which no category has", assignment.name)
        })?;
        Ok(code)
    }
}

/// The identifier a survey gives itself, which the manifest repeats.
fn survey_identifier(xml: &str) -> Option<&str> {
    let (_, assessment) = xml.split_once("<assessment ")?;
    let (attributes, _) = assessment.split_once('>')?;
    let (_, identifier) = attributes.split_once(" ident=\"")?;
    identifier.split_once('"').map(|(identifier, _)| identifier)
}

/// A survey's file, switched off if it has to be hidden.
fn survey_xml(path: &Path, hidden: bool) -> Result<String> {
    const ACTIVE: &str = "<is_active>yes</is_active>";
    const INACTIVE: &str = "<is_active>no</is_active>";
    let xml = fs::read_to_string(path).with_context(|| format!("can't read {}", path.display()))?;
    if !hidden {
        return Ok(xml);
    }
    let xml = xml.replace(ACTIVE, INACTIVE);
    if !xml.contains(INACTIVE) {
        bail!("{} doesn't say whether it is active, so it can't be hidden", path.display());
    }
    Ok(xml)
}

fn grades_xml(categories: &[GradeCategory], codes: &mut GradeCodes) -> String {
    let mut category_xml = String::new();
    let mut item_xml = String::new();
    let mut position = 0;
    let mut next_position = || {
        position += 1;
        position
    };
    for category in categories {
        let id = next_position();
        category_xml += &format!(
            "<category id=\"{id}\" identifier=\"{id}\" resource_code=\"{}\"><name>{}</name>\
             <short_name /><sort_order>{id}</sort_order><is_active>true</is_active><scoring>\
             <weight>{}</weight><can_exceed_weight>false</can_exceed_weight>\
             <WeightDistributionType>1</WeightDistributionType></scoring></category>",
            resource_code(Kind::Grade, id),
            escape(&category.name),
            category.weight,
        );
        for grade in &category.grades {
            let position = next_position();
            let code = resource_code(Kind::Grade, position);
            item_xml += &format!(
                "<item id=\"{position}\" identifier=\"{position}\" dates_in_calendar=\"false\" \
                 resource_code=\"{code}\"><category_id>{id}</category_id><name>{}</name>\
                 <short_name /><sort_order>{position}</sort_order><type_id>1</type_id>\
                 <is_active>true</is_active><scoring><can_exceed_weight>false</can_exceed_weight>\
                 <out_of>{out_of}</out_of><is_bonus>false</is_bonus>\
                 <max_grade>{out_of}</max_grade></scoring></item>",
                escape(&grade.name),
                out_of = grade.out_of,
            );
            codes.0.insert(grade.name.clone(), code);
        }
    }
    format!(
        "<grades xmlns:d2l_2p0=\"http://desire2learn.com/xsd/d2lcp_v2p0\"><schemes />\
         <configuration><calculation_options grading_system=\"1\" /></configuration>\
         <categories>{category_xml}</categories><items>{item_xml}</items></grades>"
    )
}

#[derive(Debug, Clone, Copy)]
enum Kind {
    Content = 1,
    Grade = 2,
    Assignment = 3,
}

/// Identifies something across the package's files. Brightspace writes these as a GUID that names
/// the site plus a number, so this keeps that shape.
fn resource_code(kind: Kind, number: usize) -> String {
    format!("00000000-0000-4000-8000-00000000000{}-{number}", kind as u8)
}

fn utc(date: DateTime) -> Result<String> {
    let time = date.in_tz(TIME_ZONE)?.with_time_zone(TimeZone::UTC);
    Ok(time.strftime("%Y-%m-%dT%H:%M:%S").to_string())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\n', "&#xA;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_written_in_utc() {
        assert_eq!(utc("2026-08-08T17:00:00".parse().unwrap()).unwrap(), "2026-08-08T22:00:00");
    }

    #[test]
    fn an_assignment_must_feed_a_grade_that_exists() {
        let plan: Plan =
            toml::from_str("[[assignments]]\nname = \"Tarea\"\ngrade = \"Otra\"\nout_of = 5.0")
                .unwrap();

        let error = Package::default()
            .assignments_xml(&plan.assignments, &BTreeMap::new(), &GradeCodes::default())
            .unwrap_err();

        assert!(error.to_string().contains("Otra"), "{error}");
    }
}
