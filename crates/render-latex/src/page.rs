//! One document as LaTeX, wherever it is in the book.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::mem::take;
use std::ops::Range;

use lsdocs_plugin_sdk::Shape;
use lsdocs_plugin_sdk::doctree::{
    Align, CodeBlock, Custom, Document, FootnoteDefinition, Heading, Image, ImageAlign, Link, List,
    Math, Node, Span, Value, plain_text,
};
use lsdocs_plugin_sdk::print::{Code, Rgb, Run, Target, admonition_color, link_target};
use lsdocs_plugin_sdk::protocol::{Diagnostic, FileEntry, Severity, SiteInfo};
use serde::{Deserialize, Serialize};

use crate::escape::{self, destination};
use crate::{LATEX, Options, images};

/// How deep lists, quotes and API items indent: `lsdocs.sty` allows 20
/// levels, and TeX 255 groups.
const DEEPEST: usize = 18;

/// The custom kinds of which nothing is shown: the book has contents of its
/// own, and no page to go back to.
const LEFT_OUT: &[&str] = &["toc", "backlinks"];

/// What `render` makes of a document: an entry of `latex-pages`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Shape)]
pub struct Page {
    /// Its LaTeX.
    pub text: String,
    /// The document's title.
    pub title: Option<String>,
    /// Whether the text begins with a heading.
    pub starts_with_heading: bool,
    /// Whether it asks not to be in the navigation (`nav_exclude`).
    pub excluded: bool,
    /// The destinations it has.
    pub anchors: Vec<String>,
    /// The destinations it links to.
    pub links: Vec<Place>,
    /// The images it shows, by path in the source directory.
    pub images: Vec<Place>,
}

/// Something that a page names.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Shape)]
pub struct Place {
    /// The destination or path.
    pub name: String,
    /// The file that names it.
    pub source: String,
    /// Where in `source`: the first byte.
    pub start: Option<u32>,
    /// One past the last byte.
    pub end: Option<u32>,
}

impl Place {
    /// Where it is named.
    pub fn span(&self) -> Option<Span> {
        Some(Span::new(self.start?, self.end?))
    }
}

/// What something is in, which decides what TeX allows there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Within {
    /// The page: it may break anywhere.
    Page,
    /// An admonition or a footnote.
    Boxed,
    /// A table's cell.
    Cell,
}

/// `doc` as LaTeX, and the problems found.
///
/// `drawn` are the files that the nodes plugins drew name by their paths.
pub fn page(
    doc: &Document,
    options: &Options,
    site: &SiteInfo,
    drawn: &[FileEntry],
) -> (Page, Vec<Diagnostic>) {
    let mut notes = HashMap::new();
    for node in doc.descendants() {
        if let Node::FootnoteDefinition(n) = node {
            notes.entry(n.label.as_str()).or_insert(n);
        }
    }
    let mut writer = Writer {
        doc,
        site,
        drawn,
        page: Page {
            title: doc.title(),
            excluded: doc.metadata.get("nav_exclude") == Some(&Value::Bool(true)),
            ..Page::default()
        },
        diagnostics: Vec::new(),
        anchors: HashSet::new(),
        marks: Vec::new(),
        notes,
        noted: HashSet::new(),
        waiting: Vec::new(),
        held: 0,
        sections: 0,
        depth: 0,
        within: Within::Page,
        in_link: false,
        warn_raw: options.warn_raw,
        lost: BTreeSet::new(),
    };
    // The page's start, which its first heading takes.
    writer.mark(None);
    let mut text = writer.flow(&doc.children);
    let marks = writer.take_marks();
    if !marks.is_empty() {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(marks.trim_end());
    }
    writer.report_lost();
    writer.page.starts_with_heading = starts_with_heading(&text);
    text.push('\n');
    writer.page.text = text;
    (writer.page, writer.diagnostics)
}

/// Whether the first thing of a page's `text` that shows is a heading. What
/// prints nothing, such as a comment, is not in it.
fn starts_with_heading(text: &str) -> bool {
    let first = text.lines().find(|line| !line.starts_with("\\lsdmark{"));
    first.is_some_and(|line| line.starts_with("\\lsdheading{"))
}

/// `nodes` without their looks, for the contents and the bookmarks.
fn plain_title(nodes: &[Node]) -> String {
    let piece = |node: &Node| match node {
        Node::Math(n) if !n.display => {
            let formula = math(n);
            format!(
                "\\texorpdfstring{{{formula}}}{{{}}}",
                escape::text(&n.value)
            )
        }
        other if other.children().is_empty() => {
            escape::text(&plain_text(std::slice::from_ref(other)))
        }
        other => plain_title(other.children()),
    };
    nodes.iter().map(piece).collect()
}

/// LaTeX that a page has itself. What comes after it is not in a comment at
/// its end.
fn raw(latex: &str) -> String {
    let last = latex.lines().last().unwrap_or_default();
    let end = if last.contains('%') { "\n{}" } else { "" };
    format!("{}{end}", latex.trim_end_matches('\n'))
}

/// Whether `node` is part of a line of text.
fn is_inline(node: &Node) -> bool {
    match node {
        Node::Image(n) => !matches!(
            n.align,
            Some(ImageAlign::Left | ImageAlign::Center | ImageAlign::Right)
        ),
        Node::Text(_)
        | Node::Emphasis(_)
        | Node::Strong(_)
        | Node::Subscript(_)
        | Node::Superscript(_)
        | Node::InlineCode(_)
        | Node::Link(_)
        | Node::LineBreak(_)
        | Node::FootnoteReference(_)
        | Node::Math(_)
        | Node::Anchor(_)
        | Node::ObjectTarget(_)
        | Node::PendingReference(_)
        | Node::Role(_)
        | Node::Raw(_) => true,
        Node::Custom(n) => n.attrs.get("inline") == Some(&Value::Bool(true)),
        _ => false,
    }
}

fn attr<'a>(n: &'a Custom, name: &str) -> Option<&'a str> {
    n.attrs.get(name).and_then(Value::as_str)
}

/// The title of an admonition that has none: `note` becomes `Note`.
fn kind_title(kind: &str) -> String {
    if kind == "seealso" {
        return "See also".into();
    }
    let words = kind.replace(['-', '_'], " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn hex(Rgb(red, green, blue): Rgb) -> String {
    format!("{red:02X}{green:02X}{blue:02X}")
}

/// An environment around `content`, or nothing if there is none.
fn environment(name: &str, args: &str, content: &str) -> String {
    if content.is_empty() {
        return String::new();
    }
    format!("\\begin{{{name}}}{args}\n{content}\n\\end{{{name}}}")
}

pub(crate) struct Writer<'a> {
    doc: &'a Document,
    site: &'a SiteInfo,
    drawn: &'a [FileEntry],
    page: Page,
    diagnostics: Vec<Diagnostic>,
    /// The destinations the page has so far.
    anchors: HashSet<String>,
    /// Destinations that wait for what comes next, so that they are not on
    /// the page before it.
    marks: Vec<String>,
    /// The document's footnotes, by label.
    notes: HashMap<&'a str, &'a FootnoteDefinition>,
    /// Those with a mark.
    noted: HashSet<&'a str>,
    /// Those whose text is still to come.
    waiting: Vec<&'a str>,
    /// In how many things this is that a footnote's text has to come after.
    held: usize,
    /// How many sections this is in.
    sections: usize,
    /// How many things that indent this is in.
    depth: usize,
    pub(crate) within: Within,
    in_link: bool,
    warn_raw: bool,
    /// The kinds of the nodes of which nothing shows.
    lost: BTreeSet<String>,
}

impl<'a> Writer<'a> {
    /// Runs `f` for the content of something that footnotes come after.
    pub(crate) fn held<T>(&mut self, within: Within, f: impl FnOnce(&mut Self) -> T) -> T {
        let around = self.within;
        // What is in a box in a cell is still in the cell.
        if around != Within::Cell {
            self.within = within;
        }
        self.held += 1;
        let out = f(self);
        self.held -= 1;
        self.within = around;
        out
    }

    fn warn(&mut self, code: &str, span: Option<Span>, message: String) {
        self.diagnostics.push(Diagnostic {
            severity: Severity::Warning,
            message,
            source: Some(self.doc.source.clone()),
            span,
            code: Some(code.into()),
            ..Diagnostic::default()
        });
    }

    fn report_lost(&mut self) {
        for kind in take(&mut self.lost) {
            self.warn(
                "undrawn-node",
                None,
                format!(
                    "no plugin draws `custom:{kind}` nodes in `latex`, and one without children \
                     is not shown"
                ),
            );
        }
    }

    fn place(&self, name: String, span: Option<Span>) -> Place {
        let source = span.and_then(|span| self.doc.source_of(span));
        // Without the file, the offsets say nothing.
        let span = span.filter(|_| source.is_some());
        Place {
            name,
            source: source.unwrap_or(&self.doc.source).to_owned(),
            start: span.map(|s| s.start),
            end: span.map(|s| s.end),
        }
    }

    /// The destination of `id` in this document, if it is the first with it.
    fn anchor(&mut self, id: Option<&str>) -> Option<String> {
        let name = destination(&self.doc.source, id);
        if !self.anchors.insert(name.clone()) {
            return None;
        }
        self.page.anchors.push(name.clone());
        Some(name)
    }

    /// Has `id` lead to what comes next.
    fn mark(&mut self, id: Option<&str>) {
        if let Some(name) = self.anchor(id) {
            self.marks.push(name);
        }
    }

    /// The waiting destinations, for between two paragraphs.
    pub(crate) fn take_marks(&mut self) -> String {
        let marks = take(&mut self.marks).into_iter();
        marks.map(|name| format!("\\lsdmark{{{name}}}\n")).collect()
    }

    /// The waiting destinations, for the start of a line of text.
    fn take_anchors(&mut self) -> String {
        let marks = take(&mut self.marks).into_iter();
        marks.map(|name| format!("\\lsdanchor{{{name}}}")).collect()
    }

    /// The texts of the footnotes marked so far, unless this is in
    /// something that they come after.
    fn footnotes(&mut self) -> String {
        let mut out = String::new();
        if self.held > 0 {
            return out;
        }
        // The text of one may mark another.
        while !self.waiting.is_empty() {
            let label = self.waiting.remove(0);
            let Some(note) = self.notes.get(label).copied() else {
                continue;
            };
            let text = self.held(Within::Boxed, |w| w.flow(&note.children));
            let name = destination(&self.doc.source, Some(label));
            out.push_str(&format!("%\n\\lsdfoottext{{{name}}}{{{text}}}"));
        }
        out
    }

    /// Paragraphs and other blocks, a blank line between them.
    pub(crate) fn flow(&mut self, nodes: &'a [Node]) -> String {
        let mut parts: Vec<String> = Vec::new();
        let mut line = String::new();
        for node in nodes {
            if is_inline(node) {
                match node.anchor_id() {
                    Some(id) if line.trim().is_empty() => self.mark(Some(id)),
                    _ => self.inline(node, &mut line),
                }
                continue;
            }
            self.end_line(&mut line, &mut parts);
            let waiting = self.marks.clone();
            let block = self.block(node);
            // Those that are new name what comes after the block.
            let (old, new) = take(&mut self.marks)
                .into_iter()
                .partition(|mark| waiting.contains(mark));
            if block.is_empty() {
                self.marks = old;
                self.marks.extend::<Vec<String>>(new);
                continue;
            }
            self.marks = old;
            self.add(block, &mut parts);
            self.marks = new;
        }
        self.end_line(&mut line, &mut parts);
        parts.join("\n\n")
    }

    fn end_line(&mut self, line: &mut String, parts: &mut Vec<String>) {
        let line = take(line);
        let line = line.trim_matches([' ', '\n']);
        if !line.is_empty() {
            let anchors = self.take_anchors();
            self.add(format!("{anchors}{line}"), parts);
        }
    }

    /// Adds `block`, if there is one, with what belongs to it.
    fn add(&mut self, block: String, parts: &mut Vec<String>) {
        if block.is_empty() {
            return;
        }
        let marks = self.take_marks();
        let notes = self.footnotes();
        parts.push(format!("{marks}{block}{notes}"));
    }

    /// The content of something that indents it, with `f`. Too deep, it is
    /// not indented any more.
    fn indented(&mut self, f: impl FnOnce(&mut Self, bool) -> String) -> String {
        self.depth += 1;
        let out = f(self, self.depth <= DEEPEST);
        self.depth -= 1;
        out
    }

    /// `nodes` below and to the right of what comes before them.
    fn body(&mut self, name: &str, nodes: &'a [Node]) -> String {
        self.indented(|w, indent| {
            let content = w.flow(nodes);
            if !indent || content.is_empty() {
                return content;
            }
            environment(name, "", &format!("\\item\\relax\n{content}"))
        })
    }

    fn block(&mut self, node: &'a Node) -> String {
        match node {
            Node::Section(n) => self.section(n.id.as_deref(), &n.children),
            Node::Heading(n) => self.heading(n, n.id.as_deref()),
            Node::Paragraph(n) => self.flow(&n.children),
            Node::List(n) => self.list(n),
            Node::BlockQuote(n) => self.body("lsdquote", &n.children),
            Node::CodeBlock(_) => self.code(node, None),
            Node::Table(n) => self.table(n),
            Node::ThematicBreak(_) => "\\lsdrule".into(),
            Node::Admonition(n) => {
                let title = n.title.clone().unwrap_or_else(|| kind_title(&n.kind));
                let color = admonition_color(&n.kind);
                self.admonition(color, &title, |w| w.flow(&n.children))
            }
            Node::DefinitionTerm(n) => {
                let term = self.held(self.within, |w| w.line(&n.children));
                format!("\\lsdterm{{{term}}}")
            }
            Node::DefinitionDescription(n) => self.body("lsdbody", &n.children),
            // Its text is where its mark is.
            Node::FootnoteDefinition(_) => String::new(),
            Node::Image(n) => {
                let image = self.image(n);
                let name = match n.align {
                    Some(ImageAlign::Center) => "center",
                    Some(ImageAlign::Right) => "flushright",
                    _ => return image,
                };
                environment(name, "", &image)
            }
            Node::Figure(n) => {
                self.figure(n.id.as_deref(), n.align, n.width.as_deref(), &n.children)
            }
            Node::Caption(n) => {
                let caption = self.held(self.within, |w| w.flow(&n.children));
                format!("\\lsdcaption{{{caption}}}")
            }
            Node::Directive(n) => {
                let options = (!n.options.is_empty())
                    .then(|| serde_json::to_value(&n.options).unwrap_or_default());
                self.unknown(
                    &format!("Unknown directive \"{}\"", n.name),
                    n.argument.clone().map(Value::String),
                    options,
                    n.content.as_deref(),
                    &n.children,
                )
            }
            Node::Custom(n) => self.custom(node, n),
            // Out of their lists and tables, and inline ones, which `flow`
            // has in its lines.
            other => self.flow(other.children()),
        }
    }

    fn section(&mut self, id: Option<&str>, nodes: &'a [Node]) -> String {
        let mut parts = Vec::new();
        let rest = match nodes.split_first() {
            Some((Node::Heading(heading), rest)) => {
                let heading = self.heading(heading, id);
                self.add(heading, &mut parts);
                rest
            }
            _ => {
                if id.is_some() {
                    self.mark(id);
                }
                nodes
            }
        };
        self.sections += 1;
        let content = self.flow(rest);
        self.sections -= 1;
        if !content.is_empty() {
            parts.push(content);
        }
        parts.join("\n\n")
    }

    /// A heading. Its level is how many sections it is in, whatever it says
    /// itself. In anything but a section it is only a line in bold.
    fn heading(&mut self, n: &'a Heading, id: Option<&str>) -> String {
        if let Some(id) = n.id.as_deref().filter(|own| Some(*own) != id) {
            self.mark(Some(id));
        }
        if self.held > 0 || self.depth > 0 {
            if id.is_some() {
                self.mark(id);
            }
            return self.rubric(&n.children);
        }
        let anchors = self.take_anchors();
        let own = id.and_then(|id| self.anchor(Some(id))).unwrap_or_default();
        let title = self.held(self.within, |w| w.line(&n.children));
        let plain = plain_title(&n.children);
        let plain = plain.trim();
        let level = self.sections;
        format!("\\lsdheading{{{level}}}{{{own}}}{{{plain}}}{{{anchors}{title}}}")
    }

    fn rubric(&mut self, nodes: &'a [Node]) -> String {
        let anchors = self.take_anchors();
        let title = self.held(self.within, |w| w.line(nodes));
        format!("\\lsdrubric{{{anchors}{title}}}")
    }

    fn list(&mut self, n: &'a List) -> String {
        self.indented(|w, indent| {
            let mut items = Vec::new();
            for item in &n.children {
                let content = w.flow(item.children());
                let checked = match item {
                    Node::ListItem(item) => item.checked,
                    _ => None,
                };
                let label = match checked {
                    Some(checked) => format!("[\\lsdcheck{{{}}}]", u8::from(checked)),
                    None => String::new(),
                };
                items.push(if indent {
                    format!("\\item{label}\\relax\n{content}")
                } else {
                    content
                });
            }
            if !indent {
                return items.join("\n\n");
            }
            let (name, args) = match (n.ordered, n.start) {
                (true, Some(start)) => ("enumerate", format!("[start={start}]")),
                (true, None) => ("enumerate", String::new()),
                (false, _) => ("itemize", String::new()),
            };
            environment(name, &args, &items.join("\n"))
        })
    }

    fn admonition(
        &mut self,
        color: Rgb,
        title: &str,
        content: impl FnOnce(&mut Self) -> String,
    ) -> String {
        let marks = self.take_marks();
        let content = self.held(Within::Boxed, content);
        format!(
            "{marks}\\begin{{lsdadmonition}}{{{}}}{{{}}}\n{content}\n\\end{{lsdadmonition}}",
            hex(color),
            escape::text(title)
        )
    }

    fn figure(
        &mut self,
        id: Option<&str>,
        align: Option<Align>,
        width: Option<&str>,
        nodes: &'a [Node],
    ) -> String {
        if id.is_some() {
            self.mark(id);
        }
        let marks = self.take_marks();
        if let [code, Node::Caption(caption)] = nodes
            && Code::of(code, &[]).is_some()
        {
            let caption = self.held(self.within, |w| w.flow(&caption.children));
            return format!("{marks}{}", self.code(code, Some(caption)));
        }
        // A picture is set as the figure says. What breaks across pages, as
        // a table does, is not put into anything.
        let shows = |node: &Node| !matches!(node, Node::Caption(_));
        let picture = nodes.iter().filter(|n| shows(n)).all(|n| {
            matches!(n, Node::Image(_) | Node::Paragraph(_) | Node::Link(_))
                || n.anchor_id().is_some()
        });
        if !picture {
            return format!("{marks}{}", self.flow(nodes));
        }
        let content = self.held(self.within, |w| w.flow(nodes));
        let side = match align {
            Some(Align::Center) => "c",
            Some(Align::Right) => "r",
            _ => "l",
        };
        let width = width.and_then(images::length).unwrap_or_default();
        format!(
            "{marks}{}",
            environment("lsdfigure", &format!("{{{side}}}{{{width}}}"), &content)
        )
    }

    /// Code: a code block, or a `custom:highlight` around one.
    fn code(&mut self, node: &'a Node, caption: Option<String>) -> String {
        let Some(code) = Code::of(node, &[]) else {
            return String::new();
        };
        let title = code.title.as_deref().map(escape::text);
        let title = match (title, caption) {
            (Some(title), Some(caption)) => format!("\\textbf{{{title}}}\\par {caption}"),
            (title, caption) => title.or(caption).unwrap_or_default(),
        };
        let lines = self.code_lines(&code);
        if lines.is_empty() && title.is_empty() {
            return String::new();
        }
        // A box in a box does not break across pages.
        let name = match self.within {
            Within::Page => "lsdcode",
            Within::Boxed | Within::Cell => "lsdcodein",
        };
        format!("\\begin{{{name}}}{{{title}}}\n{lines}\\end{{{name}}}")
    }

    /// Code's lines, each ended by a line break.
    fn code_lines(&mut self, code: &Code<'a>) -> String {
        let count = u32::try_from(code.lines.len()).unwrap_or(u32::MAX);
        let last = code.first_number.map(|first| first.saturating_add(count));
        let digits = last.map(|last| last.saturating_sub(1).to_string().len());
        let mut out = String::new();
        for (i, line) in (1u32..).zip(&code.lines) {
            let mut text = String::new();
            if let (Some(first), Some(digits)) = (code.first_number, digits) {
                let number = first.saturating_add(i - 1);
                text.push_str(&format!("\\lsdnumber{{{digits}}}{{{number}}}"));
            }
            for run in line {
                text.push_str(&self.run(run));
            }
            let emphasized = code.emphasized.iter().any(|lines| lines.contains(&i));
            let name = if emphasized { "lsdemphline" } else { "lsdline" };
            out.push_str(&format!("\\{name}{{{text}}}\n"));
        }
        out
    }

    fn run(&mut self, run: &Run<'a>) -> String {
        let mut out = escape::code(&run.text);
        if run.style.italic {
            out = format!("\\textit{{{out}}}");
        }
        if run.style.bold || run.name {
            out = format!("\\textbf{{{out}}}");
        }
        if let Some(color) = run.style.color {
            out = format!("\\lsdtok{{{}}}{{{out}}}", hex(color));
        }
        match run.link {
            Some(link) => self.link(link, out),
            None => out,
        }
    }

    /// A line of text, for a heading, a term or a link.
    pub(crate) fn line(&mut self, nodes: &'a [Node]) -> String {
        let mut out = String::new();
        for node in nodes {
            if is_inline(node) {
                self.inline(node, &mut out);
            } else {
                let block = self.block(node);
                out.push_str(&block);
            }
        }
        out
    }

    fn wrapped(&mut self, command: &str, nodes: &'a [Node], out: &mut String) {
        let content = self.line(nodes);
        out.push_str(&format!("\\{command}{{{content}}}"));
    }

    fn inline(&mut self, node: &'a Node, out: &mut String) {
        match node {
            Node::Text(n) => out.push_str(&escape::text(&n.value)),
            Node::Emphasis(n) => self.wrapped("emph", &n.children, out),
            Node::Strong(n) => self.wrapped("textbf", &n.children, out),
            Node::Subscript(n) => self.wrapped("textsubscript", &n.children, out),
            Node::Superscript(n) => self.wrapped("textsuperscript", &n.children, out),
            Node::InlineCode(n) => {
                out.push_str(&format!("\\lsdinline{{{}}}", escape::code(&n.value)));
            }
            Node::Link(n) => {
                let in_link = self.in_link;
                self.in_link = true;
                let content = self.line(&n.children);
                self.in_link = in_link;
                let content = self.link(n, content);
                out.push_str(&content);
            }
            Node::Image(n) => {
                let image = self.image(n);
                out.push_str(&image);
            }
            Node::LineBreak(_) => out.push_str("\\lsdbreak{}"),
            Node::FootnoteReference(n) => match self.notes.get_key_value(n.label.as_str()) {
                Some((label, _)) => {
                    let label = *label;
                    if self.noted.insert(label) {
                        self.waiting.push(label);
                    }
                    let name = destination(&self.doc.source, Some(label));
                    out.push_str(&format!("\\lsdfootmark{{{name}}}"));
                }
                None => {
                    out.push_str(&format!("\\textsuperscript{{{}}}", escape::text(&n.label)));
                }
            },
            Node::Math(n) => out.push_str(&math(n)),
            Node::Anchor(_) | Node::ObjectTarget(_) => {
                if let Some(name) = self.anchor(node.anchor_id()) {
                    out.push_str(&format!("\\lsdanchor{{{name}}}"));
                }
            }
            Node::PendingReference(n) => out.push_str(&self.line(&n.children)),
            Node::Role(n) if n.children.is_empty() => out.push_str(&escape::text(&n.text)),
            Node::Role(n) => out.push_str(&self.line(&n.children)),
            Node::Raw(n) if n.format == LATEX => out.push_str(&raw(&n.value)),
            Node::Raw(n) => {
                let value = n.value.trim();
                let comment = value.starts_with("<!--") && value.ends_with("-->");
                if n.format == "html" && !comment && take(&mut self.warn_raw) {
                    self.warn(
                        "raw-html",
                        n.span,
                        "raw HTML is not in the LaTeX output (`warn_raw = false` turns this \
                         warning off)"
                            .into(),
                    );
                }
            }
            Node::Custom(n) => self.inline_custom(n, out),
            other => out.push_str(&self.line(other.children())),
        }
    }

    fn inline_custom(&mut self, n: &'a Custom, out: &mut String) {
        if let Some(name) = attr(n, "id").and_then(|id| self.anchor(Some(id))) {
            out.push_str(&format!("\\lsdanchor{{{name}}}"));
        }
        if n.children.is_empty() {
            self.lost.insert(n.kind.clone());
            return;
        }
        let command = match attr(n, "html_tag") {
            Some("strong" | "b") => "textbf",
            Some("em" | "i" | "cite" | "dfn" | "var") => "emph",
            Some("sub") => "textsubscript",
            Some("sup") => "textsuperscript",
            Some("code" | "kbd" | "samp") => "lsdinline",
            _ => {
                out.push_str(&self.line(&n.children));
                return;
            }
        };
        self.wrapped(command, &n.children, out);
    }

    /// `content` as the link `n`.
    fn link(&mut self, n: &Link, content: String) -> String {
        // A link in a link counts as the outer one.
        if self.in_link || content.is_empty() {
            return content;
        }
        match link_target(&self.doc.source, n, self.site) {
            Target::Book { document, anchor } => {
                let name = destination(&document, anchor.as_deref());
                let out = format!("\\lsdlink{{{name}}}{{{content}}}");
                let place = self.place(name, n.span);
                self.page.links.push(place);
                out
            }
            Target::Url(url) => format!("\\lsdhref{{{}}}{{{content}}}", escape::url(&url)),
            Target::Nowhere => content,
        }
    }

    fn image(&mut self, n: &Image) -> String {
        let alt = escape::text(&n.alt);
        let path = if self.drawn.iter().any(|file| file.path == n.url) {
            Some(n.url.clone())
        } else {
            images::path(&self.doc.source, &n.url)
        };
        let named = path.and_then(|path| Some((images::file(&path)?, path)));
        let Some((file, path)) = named else {
            // The whole of a `data:` URL says nothing.
            let url: String = n.url.chars().take(80).collect();
            self.warn(
                "image",
                n.span,
                format!(
                    "the image `{url}` is not in the LaTeX output, which takes PNG, JPEG, PDF and \
                     SVG files of the project: its alternative text is shown"
                ),
            );
            return format!("\\lsdnoimage{{{alt}}}");
        };
        let place = self.place(path, n.span);
        self.page.images.push(place);
        let length = |css: &Option<String>| css.as_deref().and_then(images::length);
        // A part of the height of what is around it is none.
        let height = length(&n.height).filter(|h| !h.ends_with("\\linewidth"));
        format!(
            "\\lsdimage{{{file}}}{{{}}}{{{}}}{{{alt}}}",
            length(&n.width).unwrap_or_default(),
            height.unwrap_or_default()
        )
    }

    fn custom(&mut self, node: &'a Node, n: &'a Custom) -> String {
        if let Some(id) = attr(n, "id").filter(|_| n.kind != "api-item") {
            self.mark(Some(id));
        }
        match n.kind.as_str() {
            kind if LEFT_OUT.contains(&kind) => return String::new(),
            "highlight" if Code::of(node, &[]).is_some() => return self.code(node, None),
            "toctree" => return self.toctree(n),
            "api-item" => return self.api_item(n),
            "api-signature" => return self.signature(n),
            "api-body" => return self.body("lsdbody", &n.children),
            "api-field" => {
                let Some((title, rest)) = n.children.split_first() else {
                    return String::new();
                };
                let title = self.rubric(title.children());
                let rest = self.flow(rest);
                return format!("{title}\n\n{rest}");
            }
            "centered" => {
                let content = self.flow(&n.children);
                return environment("center", "", &content);
            }
            "rubric" => return self.rubric(&n.children),
            "tab-item" => {
                let label = attr(n, "label").unwrap_or_default();
                let marks = self.take_marks();
                let body = self.body("lsdbody", &n.children);
                return format!("{marks}\\lsdterm{{{}}}\n\n{body}", escape::text(label));
            }
            _ => {}
        }
        if let Some(content) = attr(n, "content") {
            return self.unknown(
                &format!("Unknown doc tree node \"{}\"", n.kind),
                n.attrs.get("argument").cloned(),
                n.attrs.get("options").cloned(),
                Some(content),
                &n.children,
            );
        }
        match attr(n, "html_tag") {
            Some("pre") => self.preformatted(&n.children),
            Some("h1" | "h2" | "h3" | "h4" | "h5" | "h6") => self.rubric(&n.children),
            _ => {
                if n.children.is_empty() {
                    self.lost.insert(n.kind.clone());
                }
                self.flow(&n.children)
            }
        }
    }

    /// Text drawn like a code block, with its links.
    fn preformatted(&mut self, nodes: &'a [Node]) -> String {
        let mut links = Vec::new();
        let mut text = String::new();
        pieces(nodes, None, &mut text, &mut links);
        let mut out = String::new();
        let mut start = 0;
        for line in text.trim_end_matches('\n').split('\n') {
            let line = start..start + line.len();
            start = line.end + 1;
            let mut shown = String::new();
            for (range, link) in &links {
                let cut = range.start.max(line.start)..range.end.min(line.end);
                let Some(piece) = text.get(cut).filter(|piece| !piece.is_empty()) else {
                    continue;
                };
                let piece = escape::code(piece);
                shown.push_str(&match link {
                    Some(link) => self.link(link, piece),
                    None => piece,
                });
            }
            out.push_str(&format!("\\lsdline{{{shown}}}\n"));
        }
        let name = match self.within {
            Within::Page => "lsdcode",
            Within::Boxed | Within::Cell => "lsdcodein",
        };
        format!("\\begin{{{name}}}{{}}\n{out}\\end{{{name}}}")
    }

    /// Its pages are the book's chapters. What is left are its links to
    /// other sites.
    fn toctree(&mut self, n: &'a Custom) -> String {
        let links = n.children.iter().flat_map(Node::descendants);
        let mut items = Vec::new();
        for link in links {
            let Node::Link(link) = link else { continue };
            if matches!(
                link_target(&self.doc.source, link, self.site),
                Target::Url(_)
            ) {
                let content = self.line(&link.children);
                items.push(format!("\\item\\relax\n{}", self.link(link, content)));
            }
        }
        let list = environment("itemize", "", &items.join("\n"));
        match attr(n, "caption").filter(|_| !list.is_empty()) {
            Some(caption) => format!("\\lsdrubric{{{}}}\n\n{list}", escape::text(caption)),
            None => list,
        }
    }

    fn api_item(&mut self, n: &'a Custom) -> String {
        let has_target = n.children.iter().any(|c| c.anchor_id().is_some());
        if let Some(id) = attr(n, "id").filter(|_| !has_target) {
            self.mark(Some(id));
        }
        self.flow(&n.children)
    }

    fn signature(&mut self, n: &'a Custom) -> String {
        let names: Vec<Range<usize>> = n
            .attrs
            .get("names")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|range| match range.as_array()?.as_slice() {
                [start, end] => Some(
                    usize::try_from(start.as_u64()?).ok()?..usize::try_from(end.as_u64()?).ok()?,
                ),
                _ => None,
            })
            .filter(|range| !range.is_empty())
            .collect();
        let anchors = self.take_anchors();
        let mut content = String::new();
        for child in &n.children {
            match Code::of(child, &names) {
                Some(code) => content.push_str(&self.code_lines(&code)),
                None => {
                    let other = self.held(self.within, |w| w.flow(std::slice::from_ref(child)));
                    content.push_str(&other);
                    content.push('\n');
                }
            }
        }
        format!("\\begin{{lsdsignature}}{{{anchors}}}\n{content}\\end{{lsdsignature}}")
    }

    /// Something nobody handled, so that none of it is lost: a warning with
    /// its argument and options (as JSON) and its content, then its
    /// children.
    fn unknown(
        &mut self,
        title: &str,
        argument: Option<Value>,
        options: Option<Value>,
        content: Option<&str>,
        nodes: &'a [Node],
    ) -> String {
        let block = |title: &str, value: String| {
            let node = Node::CodeBlock(CodeBlock {
                info: Some(format!("title={title}")),
                value,
                ..CodeBlock::default()
            });
            code_without_links(&node)
        };
        let blocks: Vec<String> = [
            argument.map(|v| block("argument", v.to_string())),
            options.map(|v| block("options", v.to_string())),
            content
                .filter(|c| !c.is_empty())
                .map(|c| block("content", c.to_owned())),
        ]
        .into_iter()
        .flatten()
        .collect();
        let warning = self.admonition(admonition_color("warning"), title, |_| blocks.join("\n\n"));
        let children = self.flow(nodes);
        if children.is_empty() {
            return warning;
        }
        format!("{warning}\n\n{children}")
    }
}

/// Code in an admonition, of which no part is a link.
fn code_without_links(node: &Node) -> String {
    let Some(code) = Code::of(node, &[]) else {
        return String::new();
    };
    let title = code.title.as_deref().map(escape::text).unwrap_or_default();
    let lines: String = code
        .lines
        .iter()
        .map(|line| {
            let text: String = line.iter().map(|run| escape::code(&run.text)).collect();
            format!("\\lsdline{{{text}}}\n")
        })
        .collect();
    format!("\\begin{{lsdcodein}}{{{title}}}\n{lines}\\end{{lsdcodein}}")
}

/// The text of `nodes`, and its pieces with the link each is in.
fn pieces<'a>(
    nodes: &'a [Node],
    link: Option<&'a Link>,
    text: &mut String,
    out: &mut Vec<(Range<usize>, Option<&'a Link>)>,
) {
    for node in nodes {
        let own = match node {
            Node::Text(n) => &n.value,
            Node::InlineCode(n) => &n.value,
            Node::Link(n) => {
                pieces(&n.children, link.or(Some(n)), text, out);
                continue;
            }
            other => {
                pieces(other.children(), link, text, out);
                continue;
            }
        };
        let start = text.len();
        text.push_str(own);
        out.push((start..text.len(), link));
    }
}

/// The environments of amsmath that are a formula on their own lines.
const ALONE: &[&str] = &[
    "align", "alignat", "eqnarray", "equation", "flalign", "gather", "multline",
];

fn math(n: &Math) -> String {
    let lines = n.value.lines().map(str::trim_end);
    // A blank line would end the formula.
    let lines: Vec<&str> = lines.filter(|line| !line.trim().is_empty()).collect();
    let value = lines.join("\n");
    let mut value = value.trim().to_owned();
    if value.is_empty() {
        return String::new();
    }
    // The space of a `\ ` at the end.
    let slashes = value.len() - value.trim_end_matches('\\').len();
    if slashes % 2 == 1 {
        value.push(' ');
    }
    if !n.display {
        // After a comment, the end needs a line of its own.
        let end = if value.contains('%') { "\n" } else { "" };
        return format!("\\({value}{end}\\)");
    }
    // Its number has to be outside of `aligned`, and in an environment that
    // is a formula.
    let (value, tag) = split_tag(&value);
    let environment = value
        .strip_prefix("\\begin{")
        .and_then(|rest| Some(rest.split_once('}')?.0))
        .filter(|name| ALONE.contains(&name.trim_end_matches('*')));
    if let Some(name) = environment {
        let end = format!("\\end{{{name}}}");
        return match value.strip_suffix(&end) {
            Some(content) if !tag.is_empty() => {
                format!("\n{}\n{tag}{end}\n", content.trim_end())
            }
            _ => format!("\n{value}\n"),
        };
    }
    if has_rows(value) {
        return format!("\\[\n\\begin{{aligned}}\n{value}\n\\end{{aligned}}\n{tag}\\]");
    }
    format!("\\[\n{value}\n{tag}\\]")
}

/// `value` without a `\tag{...}` at its end, and that, as a line.
fn split_tag(value: &str) -> (&str, String) {
    let tag = value.rfind("\\tag").map(|at| value.split_at(at));
    let Some((before, tag)) = tag.filter(|(before, tag)| {
        let name = tag.trim_start_matches("\\tag").trim_start_matches('*');
        let inner = name.strip_prefix('{').and_then(|t| t.strip_suffix('}'));
        !before.ends_with('\\') && inner.is_some_and(|inner| !inner.contains(['{', '}']))
    }) else {
        return (value, String::new());
    };
    (before.trim_end(), format!("{tag}\n"))
}

/// Whether `value` has rows or columns that are in no environment.
fn has_rows(value: &str) -> bool {
    let mut depth = 0_usize;
    let mut rest = value;
    while let Some(at) = rest.find(['\\', '&', '{', '}', '%']) {
        rest = &rest[at..];
        if let Some(after) = rest.strip_prefix("\\begin") {
            depth += 1;
            rest = after;
        } else if let Some(after) = rest.strip_prefix("\\end") {
            depth = depth.saturating_sub(1);
            rest = after;
        } else if rest.starts_with("\\\\") || rest.starts_with('&') {
            if depth == 0 {
                return true;
            }
            let skip = if rest.starts_with('&') { 1 } else { 2 };
            rest = &rest[skip..];
        } else if rest.starts_with('\\') {
            // `\&`, `\{`, `\%`
            let mut chars = rest.chars();
            chars.next();
            chars.next();
            rest = chars.as_str();
        } else if rest.starts_with('%') {
            rest = rest.find('\n').map_or("", |end| &rest[end..]);
        } else {
            // `\substack{a \\ b}` has its own rows.
            if rest.starts_with('{') {
                depth += 1;
            } else {
                depth = depth.saturating_sub(1);
            }
            rest = &rest[1..];
        }
    }
    false
}
