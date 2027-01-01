//! Compiles a book with everything in it, with the TeX on `PATH`
//! (`nur test latex`).
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::path::Path;
use std::process::Command;

use common::{Project, build, directory, item, nodes, page};
use lsdocs_plugin_sdk::doctree::{Document, Value};
use serde_json::json;

/// The lines of a TeX log that say that something is wrong.
fn problems(log: &str) -> Vec<String> {
    let wrong = |line: &&str| {
        line.starts_with('!')
            || [
                "Missing character",
                "There were undefined references",
                "has been referenced but does not exist",
                "multiply defined",
                "same identifier",
                "Package lsdocs Warning",
                // Text below the end of a page.
                "Overfull \\vbox",
                "Token not allowed in a PDF string",
            ]
            .iter()
            .any(|sign| line.contains(sign))
            // Text that leaves the paper's margin: a little is TeX's choice.
            || line
                .strip_prefix("Overfull \\hbox (")
                .and_then(|rest| rest.split_once("pt")?.0.parse::<f64>().ok())
                .is_some_and(|wide| wide > 20.0)
    };
    log.lines().filter(wrong).map(str::to_owned).collect()
}

#[test]
fn reads_a_log() {
    for line in [
        "! Undefined control sequence.",
        "Missing character: There is no \u{2705} (U+2705) in font x!",
        "LaTeX Warning: There were undefined references.",
        "warning  (pdf backend): name{x} has been referenced but does not exist, replaced",
        "LaTeX Warning: Label `x' multiply defined.",
        "Overfull \\hbox (142.3pt too wide) in paragraph at lines 3--4",
        "Overfull \\vbox (252.9pt too high) has occurred while \\output is active []",
        "Package lsdocs Warning: No font has the character U+2705 on input line 3.",
    ] {
        assert_eq!(problems(&format!("fine\n{line}\nfine")), [line]);
    }
    assert!(problems("This is XeTeX\nOverfull \\hbox (3pt too wide)\n").is_empty());
}

const SPECIAL: &str = r#"\ { } $ & # ^ _ ~ % " ' ` -- --- << >> ,, [x] *y* \% é ß – — “q” …"#;

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40">
<rect width="120" height="40" fill="#c0d0ff"/><text x="10" y="25" font-size="16">In SVG</text></svg>"##;

fn text(s: &str) -> Value {
    json!({"type": "text", "value": s})
}

fn paragraph(s: &str) -> Value {
    json!({"type": "paragraph", "children": [text(s)]})
}

fn code(s: &str) -> Value {
    json!({"type": "code_block", "value": s})
}

fn mark(label: &str) -> Value {
    json!({"type": "footnote_reference", "label": label})
}

fn cell(children: Value) -> Value {
    json!({"type": "table_cell", "children": children})
}

fn table(rows: Vec<Vec<Value>>) -> Value {
    let rows = rows
        .into_iter()
        .enumerate()
        .map(|(i, cells)| json!({"type": "table_row", "header": i == 0, "children": cells}));
    json!({"type": "table", "align": [], "children": rows.collect::<Vec<_>>()})
}

fn custom(kind: &str, attrs: Value, children: Value) -> Value {
    json!({"type": "custom", "kind": kind, "attrs": attrs, "children": children})
}

fn section(id: &str, title: Value, mut rest: Vec<Value>) -> Value {
    rest.insert(0, json!({"type": "heading", "level": 1, "children": title}));
    json!({"type": "section", "id": id, "children": rest})
}

/// Each block that can be in others.
fn blocks() -> Vec<(&'static str, Value)> {
    vec![
        ("code", code("fn main() {\n\n    a_b::c(\"%\");\n}\n")),
        (
            "list",
            json!({"type": "list", "ordered": true, "start": 3, "children": [
                {"type": "list_item", "children": [paragraph("one")]},
                {"type": "list_item", "checked": true, "children": [paragraph("two")]},
                {"type": "list_item", "children": []},
            ]}),
        ),
        (
            "table",
            table(vec![
                vec![cell(json!([text("A")])), cell(json!([text("B")]))],
                vec![
                    cell(json!([text("[a]")])),
                    cell(json!([paragraph("x"), paragraph("y")])),
                ],
            ]),
        ),
        (
            "admonition",
            json!({"type": "admonition", "kind": "warning", "children": [paragraph("Careful.")]}),
        ),
        (
            "quote",
            json!({"type": "block_quote", "children": [paragraph("Quoted.")]}),
        ),
        (
            "definitions",
            json!({"type": "definition_list", "children": [
                {"type": "definition_term", "children": [text("term")]},
                {"type": "definition_description", "children": [paragraph("What it is.")]},
            ]}),
        ),
        (
            "math",
            json!({"type": "math", "display": true, "value": "a &= b \\\\ c &= d"}),
        ),
        (
            "figure",
            json!({"type": "figure", "align": "center", "width": "40%", "children": [
                {"type": "image", "url": "a%20b%231%25é.svg", "alt": "Alt_text"},
                {"type": "caption", "children": [paragraph("A caption, 50%")]},
            ]}),
        ),
        ("rule", json!({"type": "thematic_break"})),
        (
            "signature",
            custom(
                "api-signature",
                json!({"names": [[3, 4]]}),
                json!([code("fn f(a: A) -> B")]),
            ),
        ),
    ]
}

/// Every block in every other that can hold one.
fn nested() -> Document {
    let mut sections = Vec::new();
    for (name, block) in blocks() {
        let id = |place: &str| json!({"type": "anchor", "id": format!("{name}-{place}")});
        let label = format!("note-{name}");
        let inside = vec![
            paragraph("In a cell, a note and a list:"),
            table(vec![
                vec![cell(json!([text("head")])), cell(json!([text("other")]))],
                vec![
                    cell(json!([id("cell"), block])),
                    cell(json!([paragraph("beside it")])),
                ],
            ]),
            json!({"type": "admonition", "kind": "note", "children": [id("box"), block]}),
            json!({"type": "list", "ordered": false, "children": [
                {"type": "list_item", "children": [id("list"), block]},
            ]}),
            json!({"type": "block_quote", "children": [id("quote"), block]}),
            json!({"type": "paragraph", "children": [text("With a footnote"), mark(&label)]}),
            json!({"type": "footnote_definition", "label": label, "children": [block]}),
            block,
        ];
        sections.push(section(name, json!([text(name)]), inside));
    }
    nodes(
        "nested.md",
        json!([section("nested", json!([text("Nested")]), sections)]),
    )
}

/// API items in each other, each longer than a few lines.
fn api(depth: usize) -> Value {
    let name = format!("Level{depth}");
    let signature =
        format!("class {name}(first_argument, second_argument, third_argument, x_{depth})");
    let words = "Some documentation that goes on for a while. ".repeat(12);
    let mut body = vec![paragraph(&words)];
    body.push(custom(
        "api-field",
        json!({"name": "parameters"}),
        json!([paragraph("Parameters"), {"type": "definition_list", "children": [
            {"type": "definition_term", "children": [text("first_argument")]},
            {"type": "definition_description", "children": [paragraph(&words)]},
        ]}]),
    ));
    if depth < 10 {
        body.push(api(depth + 1));
    }
    body.push(code("x = 1\n"));
    body.push(blocks().remove(2).1);
    let target =
        json!({"type": "object_target", "id": name, "domain": "py", "kind": "class", "name": name});
    let end = 6 + name.len();
    custom(
        "api-item",
        json!({"name": name}),
        json!([
            target,
            custom(
                "api-signature",
                json!({"names": [[6, end]]}),
                json!([code(&signature)])
            ),
            custom("api-body", json!({}), json!(body)),
        ]),
    )
}

fn special() -> Document {
    let linked =
        json!({"type": "link", "url": "https://x.y/%20?a=1&b=~{c}#d", "children": [text(SPECIAL)]});
    let here =
        json!({"type": "link", "url": "#special", "children": [text("here"), mark("other")]});
    let gone = json!({"type": "link", "url": "gone.md#x", "children": [text("gone")]});
    let inline = json!({"type": "inline_code", "value": SPECIAL});
    let title = json!([text(SPECIAL), inline, mark("title"), here]);
    let blocks = vec![
        paragraph(SPECIAL),
        json!({"type": "paragraph", "children": [
            inline, {"type": "line_break"}, linked, {"type": "line_break"}, gone,
        ]}),
        code(SPECIAL),
        json!({"type": "admonition", "kind": "note", "title": SPECIAL, "children": [
            {"type": "paragraph", "children": [text(SPECIAL), mark("title"), mark("in box")]},
        ]}),
        table(vec![
            vec![cell(json!([text(SPECIAL), mark("cell_1")]))],
            vec![cell(json!([inline]))],
        ]),
        json!({"type": "paragraph", "children": [text("No such note"), mark("none")]}),
        // Nothing in them.
        json!({"type": "list", "ordered": false, "children": []}),
        json!({"type": "list", "ordered": false, "children": [{"type": "list_item", "children": []}]}),
        table(vec![vec![]]),
        table(vec![vec![cell(json!([]))]]),
        json!({"type": "block_quote", "children": []}),
        json!({"type": "admonition", "kind": "note", "children": []}),
        json!({"type": "paragraph", "children": []}),
        code(""),
        json!({"type": "footnote_definition", "label": "title", "children": [paragraph("Of a title.")]}),
        json!({"type": "footnote_definition", "label": "other", "children": [
            {"type": "paragraph", "children": [text("Names another"), mark("cell_1")]},
        ]}),
        json!({"type": "footnote_definition", "label": "cell_1", "children": [paragraph(SPECIAL)]}),
        json!({"type": "footnote_definition", "label": "in box", "children": [paragraph("x")]}),
    ];
    nodes(
        "special #1 50% é.md",
        json!([
            section("operator%", title, blocks),
            section(
                "special",
                json!([text("Here")]),
                vec![
                    // Letters that Latin Modern lacks.
                    paragraph("\u{166}\u{167} \u{18f} \u{186} \u{138} \u{149} \u{132}"),
                    paragraph(&format!(
                        "https://example.org/{}",
                        "a_long-path/".repeat(20)
                    )),
                    table(vec![vec![
                        cell(
                            json!([{"type": "raw", "format": "latex", "value": "\\textbf{x} % c"}])
                        ),
                        cell(json!([text("beside it")])),
                    ]]),
                ]
            )
        ]),
    )
}

const FORMULAS: &str = r"<!-- Not a word. -->

# Formulas of $\alpha_1$

$$
a &= b \\
c &= d \tag{1}
$$

$$
\begin{align}
a &= b \\
c &= d
\end{align} \tag{2}
$$

$$
a + b \tag{3}
$$

Inline $a_b^2 \le \mathbb{R}$ and $x % y$.

$$
\begin{align*}
a &= b \\
c &= d
\end{align*}
$$

$$
\begin{equation}
E = mc^2
\end{equation}
$$

$$
a + b
= \begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix}
$$

$$
f(x) = \begin{cases} 1 & x > 0 \\ 0 & \text{else} \end{cases}
$$
";

/// A table longer than a page, of which the first and the last row write in
/// the log on which page they are.
fn many_rows(name: &str) -> Value {
    let rows = (0..90).map(|i| {
        let mut last = vec![text("x")];
        if i == 0 || i == 89 {
            let value = format!("\\write-1{{{name} {i} on page \\thepage.}}");
            last.push(json!({"type": "raw", "format": "latex", "value": value}));
        }
        vec![cell(json!([text(&format!("row {i}"))])), cell(json!(last))]
    });
    table(rows.collect())
}

/// The pages that `log` has for the rows of `many_rows`.
fn pages(log: &str, name: &str) -> Vec<String> {
    let rows = [0, 89].map(|i| format!("{name} {i} on page "));
    rows.iter()
        .filter_map(|row| Some(log.split_once(row)?.1.split_once('.')?.0.to_owned()))
        .collect()
}

fn book() -> Project {
    let rows = (0..90).map(|i| {
        vec![
            cell(json!([text(&format!("row {i}"))])),
            cell(json!([text(&"words ".repeat(20))])),
        ]
    });
    let long = nodes(
        "long.md",
        json!([section(
            "long",
            json!([text("Long")]),
            vec![
                table(rows.collect()),
                code(&"a line of code that is too long for the paper and so goes on in the next one, a::b::c\n".repeat(70)),
                json!({"type": "image", "url": "a%20b%231%25é.svg", "alt": "x", "align": "right"}),
                json!({"type": "image", "url": "dot.png", "alt": "x"}),
                json!({"type": "image", "url": "dot.png", "alt": "x", "width": "50%"}),
                json!({"type": "image", "url": "dot.png", "alt": "x", "height": "1cm"}),
                json!({"type": "image", "url": "dot.png", "alt": "x", "width": "9000px"}),
                json!({"type": "math", "display": true, "value": "a\n\n+ b"}),
                json!({"type": "image", "url": "missing.png", "alt": "Not_there"}),
                json!({"type": "image", "url": "really a png.jpg", "alt": "x"}),
                json!({"type": "image", "url": "dot2.Png", "alt": "x"}),
                json!({"type": "admonition", "kind": "note", "children": [many_rows("boxed")]}),
                json!({"type": "paragraph", "children": [text("A table in a footnote"), mark("rows")]}),
                json!({"type": "footnote_definition", "label": "rows", "children": [many_rows("noted")]}),
            ],
        )]),
    );
    // More members without a word than a page holds.
    let bare = |i| {
        let code = json!([code(&format!("VALUE_{i} = {i}"))]);
        custom(
            "api-item",
            json!({}),
            json!([custom("api-signature", json!({}), code)]),
        )
    };
    let members: Vec<Value> = std::iter::once(api(1)).chain((0..60).map(bare)).collect();
    let levels = (0..9).rev().fold(Vec::new(), |rest, i| {
        let id = format!("level-{i}");
        let mut children = vec![paragraph("Text."), code("x")];
        children.extend(rest);
        vec![section(&id, json!([text(&id)]), children)]
    });
    Project {
        documents: vec![
            page(
                "index.md",
                "# Home\n\nWelcome, see [the API](api.md#Level7).\n\n## More\n\nText.\n",
            ),
            special(),
            nested(),
            nodes(
                "api.md",
                json!([section("api", json!([text("API")]), members)]),
            ),
            page("formulas.md", FORMULAS),
            long,
            nodes("levels.md", json!(levels)),
            Document::new("empty.md"),
            page("plain.md", "No heading.\n"),
        ],
        tree: Some(json!({
            "home": item("Home", Some("index.md"), vec![]),
            "items": [
                item("Special", Some("special #1 50% é.md"), vec![
                    item("Nested", Some("nested.md"), vec![]),
                ]),
                item("A part: 50%", None, vec![
                    item("API", Some("api.md"), vec![]),
                    item("Formulas", Some("formulas.md"), vec![]),
                ]),
                item("Long", Some("long.md"), vec![]),
                item("Levels", Some("levels.md"), vec![]),
                item("Empty", Some("empty.md"), vec![item("Plain", Some("plain.md"), vec![])]),
            ],
        })),
        settings: "title = \"50% of \\\"it\\\" & more_\"\nauthor = \"A_B\"\nfile = \"book\"\n",
        ..Project::default()
    }
}

/// Writes the book of `project` and compiles it with `engine`. Returns its
/// log.
fn compile(name: &str, engine: &str, project: &Project, preamble: &str) -> String {
    let dir = directory(name);
    std::fs::write(dir.join("docs/a b#1%é.svg"), SVG).unwrap();
    // One with its size in the file.
    for name in ["dot.png", "dot2.Png", "really a png.jpg"] {
        std::fs::write(dir.join("docs").join(name), include_bytes!("dot.png")).unwrap();
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let built = runtime.block_on(build(project, &dir)).unwrap();
    let problems = built.problems();
    assert!(problems.is_empty(), "{problems:#?}");
    let out = dir.join("tex");
    for (path, bytes) in &built.files {
        let path = out.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let main = built.text("book.tex").replacen(
        "\\begin{document}",
        &format!("{preamble}\n\\begin{{document}}"),
        1,
    );
    std::fs::write(out.join("book.tex"), main).unwrap();
    run(&out, engine)
}

fn run(out: &Path, engine: &str) -> String {
    let output = Command::new("latexmk")
        .args([engine, "-interaction=nonstopmode", "book.tex"])
        .current_dir(out)
        // So that no line of the log is cut.
        .env("max_print_line", "10000")
        .output()
        .unwrap_or_else(|e| {
            panic!("cannot run latexmk ({e}): install TinyTeX or TeX Live, see README.md")
        });
    let log = std::fs::read(out.join("book.log")).unwrap_or_default();
    let log = String::from_utf8_lossy(&log).into_owned();
    let found = problems(&log);
    assert!(
        output.status.success() && out.join("book.pdf").is_file(),
        "{engine} failed in {}:\n{}\n{}",
        out.display(),
        found.join("\n"),
        String::from_utf8_lossy(&output.stderr)
    );
    log
}

/// A font for what Latin Modern lacks, where `dejavu` is not installed.
fn fallback() -> String {
    std::env::var("LSDOCS_LATEX_FALLBACK")
        .map(|font| format!("\\lsdocsfallback{{{font}}}"))
        .unwrap_or_default()
}

fn compiles(engine: &str) {
    let name = format!("compile{engine}");
    // Two hyphens that TeX makes one dash of are not as wide as two.
    let dash = r"\AtBeginDocument{\sbox0{-\lsdsplit{}-}\sbox2{-}\ifdim\wd0=2\wd2 \else
        \PackageWarning{lsdocs}{-- is a dash}\fi}";
    let log = compile(&name, engine, &book(), &format!("{}\n{dash}", fallback()));
    assert_eq!(problems(&log), Vec::<String>::new());
    for name in ["boxed", "noted"] {
        let pages = pages(&log, name);
        assert!(
            pages.len() == 2 && pages[0] != pages[1],
            "{name}: {pages:?}"
        );
    }
}

#[test]
#[ignore = "needs TeX"]
fn compiles_with_xelatex() {
    compiles("-xelatex");
}

#[test]
#[ignore = "needs TeX"]
fn compiles_with_lualatex() {
    compiles("-lualatex");
}

#[test]
#[ignore = "needs TeX"]
fn an_unknown_character_compiles() {
    // No font has one of the private use area.
    let project = Project {
        documents: vec![page(
            "a.md",
            "# A \u{f8ff}\u{2705}\n\nText \u{f8ff} `\u{f8ff}`\n",
        )],
        ..Project::default()
    };
    let log = compile("unknown_character", "-xelatex", &project, "");
    let found = problems(&log);
    assert!(!found.is_empty());
    for line in &found {
        assert!(line.contains("No font has the character U+"), "{line}");
    }
}
