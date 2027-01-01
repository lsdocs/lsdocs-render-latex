//! The hook `book`: the pages in their order, and the files around them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use lsdocs_plugin_sdk::hooks::{FILES, RunProject};
use lsdocs_plugin_sdk::print::{Entry, NAV_TREE, outline};
use lsdocs_plugin_sdk::protocol::{Diagnostic, FileContent, FileEntry, Severity};
use lsdocs_plugin_sdk::shape::File;
use lsdocs_plugin_sdk::{Context, PluginError, PluginResult, ProjectOutput};

use crate::escape::{name, text};
use crate::page::{Page, Place};
use crate::{DRAWN_FILES, Options, PAGE_TEXTS, images};

/// The package with the commands that the pages use.
const PACKAGE: &str = include_str!("lsdocs.sty");

pub(crate) struct Book;

impl RunProject for Book {
    async fn run(&self, out: &mut ProjectOutput, ctx: &Context) -> PluginResult<()> {
        let options = Options::from_value(ctx.settings());
        let entries = ctx.entries(&PAGE_TEXTS)?;
        let pages: BTreeMap<&str, &Page> = entries
            .iter()
            .filter_map(|e| Some((e.source.as_deref()?, &e.value)))
            .collect();

        let tree = ctx.entries(&NAV_TREE)?;
        let sources: Vec<String> = pages.keys().map(|s| (*s).to_owned()).collect();
        let plan = outline(tree.first().map(|e| &e.value), &sources);
        for source in &plan.loose {
            if !pages.get(source.as_str()).is_some_and(|p| p.excluded) {
                out.diagnostic(Diagnostic {
                    severity: Severity::Warning,
                    message: "the page is not in the navigation: it comes last in the book".into(),
                    source: Some(source.clone()),
                    code: Some("page-order".into()),
                    ..Diagnostic::default()
                });
            }
        }

        let root = ctx.project().root.as_deref().map(PathBuf::from);
        let preamble = match &options.preamble {
            Some(path) => {
                let path = root.unwrap_or_default().join(path);
                out.depends_on(path.to_string_lossy());
                std::fs::read_to_string(&path).map_err(|e| {
                    PluginError::new(format!("cannot read the preamble {}: {e}", path.display()))
                })?
            }
            None => String::new(),
        };

        let sizes = show_images(&pages, out, ctx)?;
        let site = ctx.site().title.clone();
        let title = options.title.clone().or(site).unwrap_or_default();
        let main = Main {
            options: &options,
            title: &title,
            preamble: &preamble,
            pages: &pages,
            sizes: &sizes,
        };
        let file = options.file.clone().unwrap_or_else(|| file_name(&title));
        write(ctx, out, format!("{file}.tex"), main.text(&plan).as_bytes())?;
        write(ctx, out, "lsdocs.sty".into(), PACKAGE.as_bytes())?;
        for (source, page) in &pages {
            write(ctx, out, page_file(source), page.text.as_bytes())?;
        }
        drawn_files(out, ctx)
    }
}

fn write(ctx: &Context, out: &mut ProjectOutput, path: String, bytes: &[u8]) -> PluginResult<()> {
    let content = ctx.stash().write(&path, bytes)?;
    out.add(&FILES, FileEntry::new(path, content.0))
}

/// The file of the document `source`. Its extension stays: `a.md` may be
/// beside `a.rst`.
fn page_file(source: &str) -> String {
    format!("pages/{}.tex", name(source))
}

/// The name of the main file, from the book's title, with `-` for what is
/// no letter or digit. A title with letters other than ASCII is not used:
/// not every system hands such a name to TeX.
fn file_name(title: &str) -> String {
    if title.chars().any(|c| c.is_alphanumeric() && !c.is_ascii()) {
        return "book".into();
    }
    let words = title
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .map(|word| word.trim_matches('.'))
        .filter(|word| !word.is_empty());
    let name = words.collect::<Vec<_>>().join("-");
    if name.is_empty() { "book".into() } else { name }
}

/// Writes the files that drawings on the pages name, each once.
fn drawn_files(out: &mut ProjectOutput, ctx: &Context) -> PluginResult<()> {
    let drawn = ctx.entries(&DRAWN_FILES)?;
    // Two that differ stay, for the host to tell of.
    let mut written: HashMap<&str, &FileContent> = HashMap::new();
    for file in drawn.iter().map(|e| &e.value) {
        if let Some(earlier) = written.get(file.path.as_str())
            && (**earlier == file.content || read(ctx, earlier)? == read(ctx, &file.content)?)
        {
            continue;
        }
        written.insert(&file.path, &file.content);
        out.add(&FILES, file.clone())?;
    }
    Ok(())
}

fn read(ctx: &Context, content: &FileContent) -> PluginResult<Vec<u8>> {
    ctx.stash().read(&File(content.clone()))
}

/// Writes the images that pages show to `images/`. Returns the sizes, in
/// CSS pixels, of those that do not say it themselves, by their names
/// there.
fn show_images(
    pages: &BTreeMap<&str, &Page>,
    out: &mut ProjectOutput,
    ctx: &Context,
) -> PluginResult<BTreeMap<String, (f32, f32)>> {
    let mut sizes = BTreeMap::new();
    let files = ctx.entries(&FILES)?;
    let drawn = ctx.entries(&DRAWN_FILES)?;
    let made: HashMap<&str, &FileContent> = drawn
        .iter()
        .chain(files.iter())
        .filter(|e| e.value.base.is_none())
        .map(|e| (e.value.path.as_str(), &e.value.content))
        .collect();
    let source_dir = PathBuf::from(ctx.project().source_dir.as_deref().unwrap_or_default());
    let mut seen = HashSet::new();
    for place in pages.values().flat_map(|page| &page.images) {
        let path = place.name.as_str();
        if !seen.insert(path) {
            continue;
        }
        let Some(file) = images::file(path) else {
            continue;
        };
        let on_disk = source_dir.join(path);
        let bytes = match made.get(path) {
            Some(content) => read(ctx, content)?,
            None => {
                out.depends_on(on_disk.to_string_lossy());
                match std::fs::read(&on_disk) {
                    Ok(bytes) => bytes,
                    // lsdocs tells of it itself, as a broken link.
                    Err(e) if e.kind() == ErrorKind::NotFound => continue,
                    Err(e) => {
                        out.diagnostic(problem(place, format!("cannot read `{path}`: {e}")));
                        continue;
                    }
                }
            }
        };
        let bytes = if images::is_svg(path) {
            let dir = on_disk.parent().unwrap_or(Path::new(""));
            match images::rasterize(&bytes, dir) {
                Ok(drawn) => {
                    for shown in &drawn.files {
                        out.depends_on(shown.to_string_lossy());
                        if !shown.is_file() {
                            let shown = shown.strip_prefix(dir).unwrap_or(shown).display();
                            let mut missing = problem(place, String::new());
                            missing.message =
                                format!("`{path}` shows the image `{shown}`, which is no file");
                            out.diagnostic(missing);
                        }
                    }
                    sizes.insert(file.clone(), (drawn.width, drawn.height));
                    drawn.png
                }
                Err(e) => {
                    out.diagnostic(problem(place, format!("cannot draw `{path}`: {e}")));
                    continue;
                }
            }
        } else if images::is_image(path, &bytes) {
            bytes
        } else {
            let wrong = format!("`{path}` is not the kind of image that its name says");
            out.diagnostic(problem(place, wrong));
            continue;
        };
        write(ctx, out, format!("images/{file}"), &bytes)?;
    }
    Ok(sizes)
}

fn problem(place: &Place, message: String) -> Diagnostic {
    Diagnostic {
        severity: Severity::Warning,
        message: format!("{message}: its alternative text is shown"),
        source: Some(place.source.clone()),
        span: place.span(),
        code: Some("image".into()),
        ..Diagnostic::default()
    }
}

/// What the main file is made of.
struct Main<'a> {
    options: &'a Options,
    title: &'a str,
    preamble: &'a str,
    pages: &'a BTreeMap<&'a str, &'a Page>,
    sizes: &'a BTreeMap<String, (f32, f32)>,
}

impl Main<'_> {
    fn text(&self, plan: &lsdocs_plugin_sdk::print::Outline) -> String {
        let options = self.options;
        let title = text(self.title);
        let author = text(options.author.as_deref().unwrap_or_default());
        let mut out = format!(
            "% Written by lsdocs, for XeLaTeX and LuaLaTeX.\n\
             \\documentclass[{}paper,oneside]{{book}}\n\
             \\usepackage{{lsdocs}}\n\
             \\title{{{title}}}\n\
             \\author{{{author}}}\n\
             \\date{{}}\n\
             \\hypersetup{{pdftitle={{{title}}},pdfauthor={{{author}}}}}\n\
             \\setcounter{{tocdepth}}{{{}}}\n\
             \\setcounter{{secnumdepth}}{{{}}}\n",
            options.paper,
            i16::from(options.contents_depth) - 1,
            if options.numbering { 3 } else { -2 },
        );
        for (file, (width, height)) in self.sizes {
            let points = |pixels: &f32| images::decimal(f64::from(*pixels) * 0.75);
            out.push_str(&format!(
                "\\lsdimagesize{{{file}}}{{{}bp}}{{{}bp}}\n",
                points(width),
                points(height)
            ));
        }
        for name in self.missing() {
            out.push_str(&format!("\\lsdmissing{{{name}}}\n"));
        }
        if !self.preamble.trim().is_empty() {
            out.push_str(self.preamble.trim_end());
            out.push('\n');
        }
        out.push_str("\\begin{document}\n\\frontmatter\n\\maketitle\n");
        out.push_str("\\tableofcontents\n\\mainmatter\n");
        if let Some(home) = &plan.home {
            out.push_str(&format!("\\lsdintro{{{}}}\n", self.page(home, 1, None)));
        }
        for entry in &plan.entries {
            out.push_str(&match entry {
                Entry::Part { title } => format!("\\lsdpart{{{}}}", text(title)),
                Entry::EndPart => "\\lsdendpart".into(),
                Entry::Heading { title, depth } => heading(title, *depth),
                Entry::Page {
                    source,
                    depth,
                    title,
                } => self.page(source, *depth, title.as_deref()),
            });
            out.push('\n');
        }
        out.push_str("\\end{document}\n");
        out
    }

    /// The command that reads a page, after a heading if it has none.
    fn page(&self, source: &str, depth: u8, title: Option<&str>) -> String {
        let input = |depth: u8| format!("\\lsdpage{{{depth}}}\\input{{{}}}", page_file(source));
        let page = self.pages.get(source);
        if page.is_some_and(|page| page.starts_with_heading) {
            return input(depth);
        }
        let own = page.and_then(|page| page.title.as_deref());
        let title = title.or(own).filter(|title| !title.trim().is_empty());
        let title = title.unwrap_or(source);
        format!(
            "{}{}",
            heading(title, depth),
            input(depth.saturating_add(1))
        )
    }

    /// The destinations that pages link to and no page has.
    fn missing(&self) -> Vec<&str> {
        let anchors: HashSet<&str> = self
            .pages
            .values()
            .flat_map(|page| page.anchors.iter().map(String::as_str))
            .collect();
        let links = self.pages.values().flat_map(|page| &page.links);
        let mut missing: Vec<&str> = links
            .map(|link| link.name.as_str())
            .filter(|name| !anchors.contains(name))
            .collect();
        missing.sort_unstable();
        missing.dedup();
        missing
    }
}

/// A heading that is on no page.
fn heading(title: &str, depth: u8) -> String {
    let title = text(title);
    format!("\\lsdpage{{{depth}}}\\lsdheading{{0}}{{}}{{{title}}}{{{title}}}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        assert_eq!(file_name("A/B: \"c\""), "A-B-c");
        assert_eq!(file_name("lsdocs 1.2"), "lsdocs-1.2");
        // Not every system hands such a name to TeX.
        assert_eq!(file_name("T\u{e9} x"), "book");
        assert_eq!(file_name("a \u{2013} b"), "a-b");
        assert_eq!(file_name("...?"), "book");
        assert_eq!(file_name(""), "book");
    }
}
