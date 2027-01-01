//! Pages and tables.
#![allow(clippy::unwrap_used, clippy::panic)]

use insta::assert_snapshot;
use lsdocs_plugin_sdk::doctree::{
    Admonition, Align, CodeBlock, Collapsible, Custom, Directive, Document, FootnoteDefinition,
    FootnoteReference, Heading, Image, ImageAlign, Link, LinkTarget, Math, Node, ObjectTarget,
    Paragraph, Raw, Section, Table, TableCell, TableRow, Value, text,
};
use lsdocs_plugin_sdk::protocol::{Diagnostic, FileContent, FileEntry, SiteInfo};
use serde_json::json;

use crate::table::{Columns, columns};
use crate::{Options, Page, page};

fn draw(children: Vec<Node>) -> (Page, Vec<Diagnostic>) {
    let doc = Document {
        children,
        ..Document::new("a.md")
    };
    page::page(&doc, &Options::default(), &SiteInfo::default(), &[])
}

/// The LaTeX of `children`, without the anchor of the page's start.
fn latex(children: Vec<Node>) -> String {
    let (page, diagnostics) = draw(children);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let text = page.text.replacen("\\lsdmark{a.md}\n", "", 1);
    text.replacen("\\lsdanchor{a.md}", "", 1)
}

fn markdown(source: &str) -> String {
    let (doc, diagnostics) = lsdocs_parser_markdown::myst::parse("a.md", source);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    latex(doc.children)
}

fn p(children: Vec<Node>) -> Node {
    Paragraph {
        children,
        ..Paragraph::default()
    }
    .into()
}

fn line(s: &str) -> Node {
    p(vec![text(s)])
}

fn custom(kind: &str, attrs: Value, children: Vec<Node>) -> Node {
    Custom {
        kind: kind.into(),
        attrs: serde_json::from_value(attrs).unwrap(),
        children,
        ..Custom::default()
    }
    .into()
}

fn code(value: &str, info: &str) -> Node {
    CodeBlock {
        info: Some(info.into()),
        value: value.into(),
        ..CodeBlock::default()
    }
    .into()
}

fn link(url: &str, children: Vec<Node>) -> Node {
    Link {
        url: url.into(),
        children,
        ..Link::default()
    }
    .into()
}

fn mark(label: &str) -> Node {
    FootnoteReference {
        label: label.into(),
        ..FootnoteReference::default()
    }
    .into()
}

fn note(label: &str, children: Vec<Node>) -> Node {
    FootnoteDefinition {
        label: label.into(),
        children,
        ..FootnoteDefinition::default()
    }
    .into()
}

fn heading(level: u8, title: &str) -> Node {
    Heading {
        level,
        children: vec![text(title)],
        ..Heading::default()
    }
    .into()
}

fn section(id: &str, level: u8, mut rest: Vec<Node>) -> Node {
    rest.insert(0, heading(level, id));
    Section {
        id: Some(id.into()),
        children: rest,
        ..Section::default()
    }
    .into()
}

fn cell(children: Vec<Node>) -> TableCell {
    TableCell {
        children,
        ..TableCell::default()
    }
}

fn row(header: bool, cells: Vec<TableCell>) -> Node {
    TableRow {
        header,
        children: cells.into_iter().map(Node::from).collect(),
        ..TableRow::default()
    }
    .into()
}

fn table(rows: Vec<Node>) -> Table {
    Table {
        children: rows,
        ..Table::default()
    }
}

#[test]
fn text_and_blocks() {
    assert_snapshot!(markdown(
        "One *em* **strong** `a_b  c` 50%\\\nnext\n\n> A quote.\n>\n> More.\n\n---\n\n\
         - a\n\n  more\n  - b\n- [x] done\n- [ ] open\n\n4. four\n5. [five]\n"
    ));
}

#[test]
fn definitions() {
    assert_snapshot!(markdown("term *a*\n: What it is.\n\n  More.\n\nb\n: B.\n"));
}

#[test]
fn links() {
    let resolved = Link {
        target: Some(LinkTarget {
            document: Some("guide/b c.md".into()),
            anchor: Some("x_y".into()),
            ..LinkTarget::default()
        }),
        children: vec![text("book")],
        ..Link::default()
    };
    let (page, _) = draw(vec![p(vec![
        link("https://x.y/?a=1&b=%20#c", vec![text("out")]),
        text(" "),
        resolved.into(),
        text(" "),
        link("files/x.zip", vec![text("nowhere")]),
        text(" "),
        link(
            "#here",
            vec![text("here "), link("b.md", vec![text("inner")])],
        ),
    ])]);
    assert_snapshot!(page.text);
    let links: Vec<&str> = page.links.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(links, ["guide/b=20c.md:x=5Fy", "a.md:here"]);
}

#[test]
fn levels_follow_sections() {
    let deep = section("c", 5, vec![line("C.")]);
    let out = latex(vec![section(
        "a",
        1,
        vec![line("A."), section("b", 3, vec![deep])],
    )]);
    assert_snapshot!(out);
    let (page, _) = draw(vec![section("a", 1, vec![])]);
    assert!(page.starts_with_heading);
    assert_eq!(page.anchors, ["a.md", "a.md:a"]);
    assert_eq!(page.title.as_deref(), Some("a"));
}

#[test]
fn a_heading_has_a_plain_title() {
    let heading = Heading {
        level: 1,
        children: vec![
            text("The "),
            lsdocs_plugin_sdk::doctree::InlineCode {
                value: "a_b".into(),
                ..Default::default()
            }
            .into(),
            mark("1"),
        ],
        ..Heading::default()
    };
    assert_snapshot!(latex(vec![heading.into(), note("1", vec![line("Why.")])]));
}

#[test]
fn a_heading_in_a_block_is_a_line() {
    let admonition = Admonition {
        kind: "note".into(),
        children: vec![heading(2, "H"), line("x")],
        ..Admonition::default()
    };
    assert_snapshot!(latex(vec![admonition.into()]));
}

#[test]
fn anchors_wait_for_what_they_name() {
    let target = |id: &str| {
        Node::from(ObjectTarget {
            id: id.into(),
            ..ObjectTarget::default()
        })
    };
    let out = latex(vec![
        line("before"),
        target("label"),
        section(
            "s",
            1,
            vec![target("s"), target("t"), line("x"), target("u")],
        ),
    ]);
    assert_snapshot!(out);
}

#[test]
fn formulas() {
    let math = |value: &str, display| {
        latex(vec![p(vec![
            Math {
                value: value.into(),
                display,
                ..Math::default()
            }
            .into(),
        ])])
    };
    assert_eq!(math("a_b", false), "\\(a_b\\)\n");
    assert_eq!(math("a % b", false), "\\(a % b\n\\)\n");
    assert_eq!(math("a\n\n+ b", true), "\\[\na\n+ b\n\\]\n");
    for name in ["align", "gather*", "equation", "multline*"] {
        let own = format!("\\begin{{{name}}}\na\n\\end{{{name}}}");
        assert_eq!(math(&own, true), format!("{own}\n"));
    }
    let aligned = |v: &str| format!("\\[\n\\begin{{aligned}}\n{v}\n\\end{{aligned}}\n\\]\n");
    for rows in ["a &= b \\\\ c &= d", "a \\\\ b", "a\\&&b"] {
        assert_eq!(math(rows, true), aligned(rows));
    }
    for none in [
        "\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}",
        "\\sum_{\\substack{a \\\\ b}} x",
        "a \\& b % c & d",
        "\\begin{cases}1&\u{e9}\\\\&x\\end{cases}",
    ] {
        assert_eq!(math(none, true), format!("\\[\n{none}\n\\]\n"));
    }
    assert_eq!(math(" \n", true), "");
    // A `\ ` at the end stays one.
    assert_eq!(math("a\\ ", false), "\\(a\\ \\)\n");
    assert_eq!(math("a \\\\ ", false), "\\(a \\\\\\)\n");
    // The number that sphinx-addons gives a formula.
    assert_eq!(math("a \\tag{1}", true), "\\[\na\n\\tag{1}\n\\]\n");
    assert_eq!(
        math("a &= b \\\\\nc &= d \\tag{1}", true),
        "\\[\n\\begin{aligned}\na &= b \\\\\nc &= d\n\\end{aligned}\n\\tag{1}\n\\]\n"
    );
    assert_eq!(
        math("\\begin{align}\na\n\\end{align} \\tag{1}", true),
        "\\begin{align}\na\n\\tag{1}\n\\end{align}\n"
    );
    // One in a row is that row's.
    assert_eq!(
        math("\\begin{align}\na \\tag{1} \\\\\nb\n\\end{align}", true),
        "\\begin{align}\na \\tag{1} \\\\\nb\n\\end{align}\n"
    );
}

#[test]
fn a_formula_in_a_title() {
    let heading = Heading {
        level: 1,
        children: vec![
            text("The "),
            Math {
                value: "\\alpha_1".into(),
                ..Math::default()
            }
            .into(),
            text(" case"),
        ],
        ..Heading::default()
    };
    let plain = "The \\texorpdfstring{\\(\\alpha_1\\)}{\\textbackslash{}alpha\\_1} case";
    let out = latex(vec![heading.into()]);
    assert!(
        out.starts_with(&format!("\\lsdheading{{0}}{{}}{{{plain}}}")),
        "{out}"
    );
}

#[test]
fn what_prints_nothing_before_a_heading() {
    let starts = |source: &str| {
        let (doc, _) = lsdocs_parser_markdown::myst::parse("a.md", source);
        draw(doc.children).0.starts_with_heading
    };
    assert!(starts("# A\n"));
    assert!(starts("<!-- x -->\n\n# A\n"));
    assert!(starts("<div align=\"center\">\n\n# A\n\n</div>\n"));
    assert!(starts("(label)=\n# A\n"));
    assert!(!starts("Text.\n\n# A\n"));
    assert!(!starts(""));
}

#[test]
fn long_tables_in_boxes_are_in_rows() {
    let rows = |count: usize| {
        let cells = |i: usize| vec![cell(vec![text(format!("r{i}"))]), cell(vec![text("x")])];
        let children = (0..count).map(|i| row(i == 0, cells(i))).collect();
        let note = Admonition {
            kind: "note".into(),
            children: vec![table(children).into()],
            ..Admonition::default()
        };
        latex(vec![note.into()])
    };
    assert_eq!(rows(10).matches("\\begin{tabular}").count(), 1);
    let long = rows(12);
    // The header is with the first row.
    assert_eq!(long.matches("\\lsdrow\\begin{tabular}").count(), 11);
    assert_eq!(long.matches("\\toprule").count(), 1);
    assert_eq!(long.matches("\\midrule").count(), 1);
    assert_eq!(long.matches("\\bottomrule").count(), 1);
}

#[test]
fn raw_text() {
    let raw = |format: &str, value: &str| {
        Node::from(Raw {
            format: format.into(),
            value: value.into(),
            ..Raw::default()
        })
    };
    assert_eq!(latex(vec![raw("latex", "\\LaTeX{}")]), "\\LaTeX{}\n");
    // What comes after it is not in its comment.
    let row = row(false, vec![cell(vec![raw("latex", "x % c")])]);
    assert!(latex(vec![table(vec![row]).into()]).contains("{x % c\n{}}"));
    assert_eq!(
        latex(vec![raw("html", "<!-- x -->"), raw("typst", "#x")]),
        ""
    );
    let html = vec![p(vec![raw("html", "<b>"), text("x"), raw("html", "</b>")])];
    let (page, diagnostics) = draw(html.clone());
    assert_eq!(page.text, "\\lsdanchor{a.md}x\n");
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code.as_deref(), Some("raw-html"));
    let options = Options {
        warn_raw: false,
        ..Options::default()
    };
    let doc = Document {
        children: html,
        ..Document::new("a.md")
    };
    let (_, diagnostics) = page::page(&doc, &options, &SiteInfo::default(), &[]);
    assert!(diagnostics.is_empty());
}

#[test]
fn nothing_in_it() {
    let empty: [Node; 4] = [
        lsdocs_plugin_sdk::doctree::List::default().into(),
        p(vec![]),
        table(vec![]).into(),
        table(vec![row(false, vec![])]).into(),
    ];
    assert_eq!(latex(empty.into()), "");
    let (page, _) = draw(vec![]);
    assert_eq!(page.text, "\\lsdmark{a.md}\n");
    assert!(!page.starts_with_heading);
}

#[test]
fn lists_do_not_get_too_deep() {
    let mut node = line("x");
    for _ in 0..40 {
        node = lsdocs_plugin_sdk::doctree::List {
            children: vec![
                lsdocs_plugin_sdk::doctree::ListItem {
                    children: vec![node],
                    ..Default::default()
                }
                .into(),
            ],
            ..Default::default()
        }
        .into();
    }
    let out = latex(vec![node]);
    assert_eq!(out.matches("\\begin{itemize}").count(), 18);
    assert!(out.contains('x'));
}

// Tables and footnotes

#[test]
fn column_widths() {
    let of = |rows: Vec<Vec<Vec<Node>>>| {
        let rows = rows
            .into_iter()
            .map(|cells| row(false, cells.into_iter().map(cell).collect()));
        columns(&table(rows.collect()), false)
    };
    let long = |n: usize| vec![text("x".repeat(n))];
    assert_eq!(
        of(vec![vec![long(30), long(30)], vec![long(1)]]),
        Columns::Natural
    );
    assert_eq!(
        of(vec![vec![long(31), long(30)]]),
        Columns::Shares(vec![31.0 / 61.0, 30.0 / 61.0])
    );
    assert_eq!(
        of(vec![vec![long(100), long(2)]]),
        Columns::Shares(vec![40.0 / 46.0, 6.0 / 46.0])
    );
    assert_eq!(
        of(vec![vec![vec![code("x", "")]]]),
        Columns::Shares(vec![1.0])
    );
}

#[test]
fn tables() {
    let plain = |s: &str| cell(vec![text(s)]);
    let stub = TableCell {
        header: true,
        ..plain("stub")
    };
    let wide = TableCell {
        colspan: Some(2),
        ..plain("[wide]")
    };
    let tall = TableCell {
        rowspan: Some(2),
        ..plain("tall")
    };
    let rows = vec![
        row(true, vec![plain("A"), plain("B"), plain("C")]),
        row(false, vec![stub, wide]),
        row(false, vec![plain("[x]"), tall, plain("c")]),
        row(false, vec![plain("y"), plain("z")]),
        row(false, vec![plain("only")]),
    ];
    let natural = Table {
        align: vec![Align::Left, Align::Center, Align::Right],
        ..table(rows)
    };
    let list = lsdocs_parser_markdown::myst::parse("a.md", "- a\n- b").0;
    let blocks = table(vec![row(
        false,
        vec![cell(list.children), cell(vec![code("x = 1", "")])],
    )]);
    let boxed = Admonition {
        kind: "tip".into(),
        children: vec![table(vec![row(true, vec![plain("h")])]).into()],
        ..Admonition::default()
    };
    assert_snapshot!(latex(vec![natural.into(), blocks.into(), boxed.into()]));
}

#[test]
fn footnotes() {
    let boxed = Admonition {
        kind: "note".into(),
        children: vec![p(vec![text("In"), mark("box")])],
        ..Admonition::default()
    };
    let rows = vec![row(true, vec![cell(vec![text("H"), mark("table")])])];
    assert_snapshot!(latex(vec![
        p(vec![text("One"), mark("1"), text(" again"), mark("1")]),
        boxed.into(),
        table(rows).into(),
        p(vec![text("Gone"), mark("no_def")]),
        note("1", vec![line("First."), p(vec![text("See"), mark("2")])]),
        note("2", vec![line("Second.")]),
        note("box", vec![line("Box.")]),
        note("table", vec![line("Table.")]),
        note("unused", vec![line("Unused.")]),
    ]));
}

// Code, admonitions, API items and plugins' nodes

#[test]
fn code_blocks() {
    let colored = custom(
        "highlight",
        json!({"tokens": [["keyword", ["fn"]], " a_b()", "\n\n", ["comment", ["// x"]]]}),
        vec![code("fn a_b()\n\n// x", "")],
    );
    let titled = code(
        "\ta\nb\n",
        "linenos lineno-start=9 emphasize-lines=2 title=\"a_b.rs\"",
    );
    let figure = lsdocs_plugin_sdk::doctree::Figure {
        children: vec![
            code("x", "title=T"),
            lsdocs_plugin_sdk::doctree::Caption {
                children: vec![text("About "), link("https://x.y", vec![text("it")])],
                ..Default::default()
            }
            .into(),
        ],
        ..Default::default()
    };
    assert_snapshot!(latex(vec![colored, titled, figure.into(), code("", "")]));
}

#[test]
fn admonitions() {
    let of = |kind: &str, title: Option<&str>, collapsible| {
        Node::from(Admonition {
            kind: kind.into(),
            title: title.map(Into::into),
            collapsible,
            children: vec![line("Text."), code("x", "")],
            ..Admonition::default()
        })
    };
    assert_snapshot!(latex(vec![
        of("note", None, None),
        of("seealso", None, Some(Collapsible::Closed)),
        of("my-own", Some("50%"), None),
    ]));
}

fn api_item(id: &str, signature: &str, name: [usize; 2], body: Vec<Node>) -> Node {
    let target = ObjectTarget {
        id: id.into(),
        ..ObjectTarget::default()
    };
    let linked = CodeBlock {
        value: signature.into(),
        children: vec![
            text(signature.split_once("Vec").map_or(signature, |s| s.0)),
            link("https://d.rs/Vec", vec![text("Vec")]),
            text(signature.split_once("Vec").map_or("", |s| s.1)),
        ],
        ..CodeBlock::default()
    };
    custom(
        "api-item",
        json!({"name": id}),
        vec![
            target.into(),
            custom(
                "api-signature",
                json!({"names": [name]}),
                vec![linked.into()],
            ),
            custom("api-body", json!({}), body),
        ],
    )
}

#[test]
fn api_items() {
    let member = api_item("A::b", "fn b(v: Vec)", [3, 4], vec![line("Member.")]);
    let title = lsdocs_plugin_sdk::doctree::Strong {
        children: vec![text("Returns")],
        ..Default::default()
    };
    let field = custom(
        "api-field",
        json!({"name": "returns"}),
        vec![p(vec![title.into()]), line("Something.")],
    );
    assert_snapshot!(latex(vec![
        line("before"),
        api_item(
            "A",
            "class A(Vec)",
            [6, 7],
            vec![line("Doc."), field, member]
        ),
    ]));
}

#[test]
fn what_a_book_has_itself() {
    let list = vec![
        link("b.md", vec![text("B")]),
        link("https://x.y", vec![text("X")]),
    ];
    let list = vec![p(list)];
    assert_eq!(
        latex(vec![
            custom("toc", json!({}), vec![]),
            custom("backlinks", json!({}), vec![line("x")]),
            custom("toctree", json!({}), vec![line("x")]),
        ]),
        ""
    );
    assert_snapshot!(latex(vec![custom(
        "toctree",
        json!({"caption": "More"}),
        list
    )]));
}

#[test]
fn nodes_by_their_tag() {
    let inline = |tag: &str| {
        custom(
            "x",
            json!({"inline": true, "html_tag": tag}),
            vec![text("a_b")],
        )
    };
    let tags = [
        "strong", "b", "em", "cite", "dfn", "code", "kbd", "samp", "span",
    ];
    let production = custom(
        "productions",
        json!({"inline": true, "html_tag": "code"}),
        vec![
            text("a ::= "),
            link("#b", vec![text("b")]),
            text("\nb ::= \"x\""),
        ],
    );
    assert_snapshot!(latex(vec![
        p(tags.map(inline).into()),
        custom(
            "productionlist",
            json!({"html_tag": "pre"}),
            vec![production]
        ),
        custom(
            "rubric",
            json!({"html_tag": "h3", "id": "r"}),
            vec![text("Rubric")]
        ),
        custom("rubric", json!({"html_tag": "p"}), vec![text("Plain")]),
        custom("centered", json!({}), vec![line("Middle")]),
        custom(
            "tab-set",
            json!({}),
            vec![custom(
                "tab-item",
                json!({"label": "Tab"}),
                vec![line("In it.")]
            )]
        ),
        custom("container", json!({}), vec![text("inline "), text("only")]),
    ]));
}

#[test]
fn what_nobody_handled() {
    let directive = Directive {
        name: "who".into(),
        argument: Some("x".into()),
        options: [("a".to_owned(), json!("b"))].into(),
        content: Some("Text_1\nText".into()),
        ..Directive::default()
    };
    assert_snapshot!(latex(vec![directive.into()]));
    let lost = || custom("lost", json!({}), vec![]);
    let (_, diagnostics) = draw(vec![lost(), lost(), p(vec![text("x")])]);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].message.contains("`custom:lost`"));
}

// Images

#[test]
fn image_sizes_and_sides() {
    let image = |url: &str, width: Option<&str>, align| {
        Node::from(Image {
            url: url.into(),
            alt: "An_image".into(),
            width: width.map(Into::into),
            align,
            ..Image::default()
        })
    };
    let caption = lsdocs_plugin_sdk::doctree::Caption {
        children: vec![line("A caption."), line("A legend.")],
        ..Default::default()
    };
    let figure = lsdocs_plugin_sdk::doctree::Figure {
        id: Some("fig".into()),
        width: Some("50%".into()),
        align: Some(Align::Center),
        children: vec![image("b.png", None, None), caption.into()],
        ..Default::default()
    };
    let children = vec![
        p(vec![text("See "), image("my pic.svg", Some("20px"), None)]),
        image("/x.png", None, Some(ImageAlign::Center)),
        figure.into(),
    ];
    let (page, diagnostics) = draw(children);
    assert!(diagnostics.is_empty());
    assert_snapshot!(page.text);
    let images: Vec<&str> = page.images.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(images, ["my pic.svg", "x.png", "b.png"]);
    let (page, diagnostics) = draw(vec![image("https://x.y/a.png", None, None)]);
    assert_eq!(page.text, "\\lsdanchor{a.md}\\lsdnoimage{An\\_image}\n");
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn a_drawn_node_names_its_file_by_its_path() {
    let doc = Document {
        children: vec![
            Image {
                url: "_icons/a.svg".into(),
                height: Some("1em".into()),
                ..Image::default()
            }
            .into(),
        ],
        ..Document::new("guide/a.md")
    };
    let of = |drawn: &[FileEntry]| {
        let (page, _) = page::page(&doc, &Options::default(), &SiteInfo::default(), drawn);
        page.images[0].name.clone()
    };
    let file = FileEntry::new("_icons/a.svg", FileContent::Bytes(Vec::new()));
    assert_eq!(of(&[file]), "_icons/a.svg");
    assert_eq!(of(&[]), "guide/_icons/a.svg");
}

#[test]
fn a_column_holds_its_longest_word() {
    let of = |cells: [&str; 3]| {
        let cells = cells.map(|s| cell(vec![text(s)])).into();
        let Columns::Shares(shares) = columns(&table(vec![row(false, cells)]), false) else {
            panic!("natural");
        };
        assert!((shares.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        shares
    };
    let long = "a long text ".repeat(20);
    let shares = of(["output_dir", &long, &long]);
    assert!((shares[0] - 12.0 / 80.0).abs() < 1e-9, "{shares:?}");
    assert!((shares[1] - shares[2]).abs() < 1e-9);
    // No room for all: as their lengths say.
    let word = "x".repeat(90);
    assert_eq!(of([&word, &word, &word]), [1.0 / 3.0; 3]);
}
