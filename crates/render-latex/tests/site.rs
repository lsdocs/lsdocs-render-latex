//! The files of a book, its order, and what is found missing.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::{Built, Project, build, directory, item, nodes, page};
use insta::assert_snapshot;
use lsdocs_plugin_sdk::doctree::Value;
use serde_json::json;

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20"/>"#;

async fn book(name: &str, project: Project) -> Built {
    build(&project, &directory(name)).await.unwrap()
}

/// The main file, after the lines that say what it is.
fn document(text: &str) -> &str {
    text.split_once("\\mainmatter\n").unwrap().1
}

#[tokio::test]
async fn files_of_the_book() {
    let tree = json!({
        "home": item("Home", Some("index.md"), vec![]),
        "items": [
            item("Guide", Some("guide/a.md"), vec![item("B", Some("guide/b c.rst"), vec![])]),
            item("50% more", None, vec![item("FAQ", Some("faq.md"), vec![])]),
            item("Last", Some("last.md"), vec![]),
        ],
    });
    let built = book(
        "files_of_the_book",
        Project {
            documents: vec![
                page("index.md", "# Home\n\nSee [b](<guide/b c.rst>).\n"),
                page("guide/a.md", "# Guide\n\n## First\n\nText.\n"),
                page("guide/b c.rst", "# B\n"),
                page("faq.md", "# FAQ\n"),
                page("last.md", "# Last\n"),
            ],
            tree: Some(tree),
            settings: "author = \"A & B\"\n",
            title: Some("My docs"),
            ..Project::default()
        },
    )
    .await;
    assert!(built.problems().is_empty(), "{:?}", built.problems());
    let names: Vec<&str> = built.files.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "My-docs.tex",
            "lsdocs.sty",
            "pages/faq.md.tex",
            "pages/guide/a.md.tex",
            "pages/guide/b=20c.rst.tex",
            "pages/index.md.tex",
            "pages/last.md.tex",
        ]
    );
    assert_snapshot!("main", built.text("My-docs.tex"));
    assert_snapshot!("guide", built.text("pages/guide/a.md.tex"));
}

#[tokio::test]
async fn a_page_without_a_heading_gets_its_title() {
    let tree = json!({
        "home": null,
        "items": [
            item("From_nav", Some("a.md"), vec![]),
            {"title": "Folder", "source": null, "section": true,
             "children": [item("D", Some("d/x.md"), vec![])]},
        ],
    });
    let documents = vec![page("a.md", "Text.\n"), page("d/x.md", "# X\n")];
    let project = |tree| Project {
        documents: documents.clone(),
        tree,
        ..Project::default()
    };
    let built = book("without_heading", project(Some(tree))).await;
    assert_snapshot!(document(built.text("book.tex")));
    let built = book("without_heading_2", project(None)).await;
    assert!(
        document(built.text("book.tex")).starts_with("\\lsdpage{1}\\lsdheading{0}{}{a.md}{a.md}")
    );
}

#[tokio::test]
async fn a_link_to_nothing() {
    let text = "# A\n\n[x](x.md#gone) [x](x.md) [b](b.md#here) [b](b.md#b) [b](b.md)\n";
    let built = book(
        "a_link_to_nothing",
        Project {
            documents: vec![page("a.md", text), page("b.md", "(here)=\n\nB\n")],
            ..Project::default()
        },
    )
    .await;
    let missing: Vec<&str> = built
        .text("book.tex")
        .lines()
        .filter(|l| l.starts_with("\\lsdmissing"))
        .collect();
    assert_eq!(
        missing,
        [
            "\\lsdmissing{b.md:b}",
            "\\lsdmissing{x.md}",
            "\\lsdmissing{x.md:gone}"
        ]
    );
}

#[tokio::test]
async fn a_page_not_in_the_tree_warns() {
    let mut hidden = page("hidden.md", "# H\n");
    hidden.metadata.insert("nav_exclude".into(), json!(true));
    let built = book(
        "not_in_the_tree",
        Project {
            documents: vec![page("a.md", "# A\n"), hidden, page("lost.md", "# L\n")],
            tree: Some(json!({"home": null, "items": [item("A", Some("a.md"), vec![])]})),
            ..Project::default()
        },
    )
    .await;
    assert_eq!(
        built.problems(),
        ["lost.md: the page is not in the navigation: it comes last in the book"]
    );
    assert!(document(built.text("book.tex")).contains("pages/hidden.md.tex"));
}

#[tokio::test]
async fn options() {
    let with = async |name: &str, settings: &'static str| {
        let dir = directory(name);
        std::fs::write(dir.join("my.tex"), "\\setmainfont{X}\n").unwrap();
        let project = Project {
            documents: vec![page("a.md", "# A\n")],
            settings,
            title: Some("Site"),
            ..Project::default()
        };
        build(&project, &dir).await
    };
    let built = with(
        "options",
        "title = \"T\"\nfile = \"my-book\"\npaper = \"letter\"\ncontents_depth = 1\n\
         numbering = false\npreamble = \"my.tex\"\n",
    )
    .await
    .unwrap();
    let main = built.text("my-book.tex");
    assert_snapshot!("options", main);
    assert!(
        built.dependencies[0].ends_with("my.tex"),
        "{:?}",
        built.dependencies
    );

    let error = async |name: &str, settings| with(name, settings).await.unwrap_err();
    let missing = error("options_missing", "preamble = \"none.tex\"\n").await;
    assert!(missing.contains("none.tex"), "{missing}");
    let paper = error("options_paper", "paper = \"a9\"\n").await;
    assert!(paper.contains("`paper`") && paper.contains("a9"), "{paper}");
    for file in ["", "a/b", "a\\\\b", "book.tex", ".x"] {
        let settings: &'static str = format!("file = \"{file}\"\n").leak();
        let found = error("options_file", settings).await;
        assert!(found.contains("`file`"), "{file}: {found}");
    }
    let depth = error("options_depth", "contents_depth = 99\n").await;
    assert!(depth.contains("`contents_depth`"), "{depth}");
    let unknown = error("options_unknown", "papers = \"a4\"\n").await;
    assert!(unknown.contains("papers"), "{unknown}");
}

#[tokio::test]
async fn pages_with_one_stem() {
    let built = book(
        "one_stem",
        Project {
            documents: vec![page("a.md", "# A\n"), page("a.rst", "# A\n")],
            ..Project::default()
        },
    )
    .await;
    assert!(built.files.contains_key("pages/a.md.tex"));
    assert!(built.files.contains_key("pages/a.rst.tex"));
}

fn image(url: &str, start: u32) -> Value {
    json!({"type": "image", "url": url, "alt": "Alt", "span": {"start": start, "end": start + 1}})
}

const ON_DISK: &[u8] = b"\x89PNG\r\n\x1a\non disk";
const MADE: &[u8] = b"\x89PNG\r\n\x1a\nmade";

#[tokio::test]
async fn images() {
    let dir = directory("images");
    let docs = dir.join("docs");
    std::fs::create_dir_all(docs.join("pics")).unwrap();
    std::fs::write(docs.join("pics/a b.png"), ON_DISK).unwrap();
    std::fs::write(docs.join("made.png"), ON_DISK).unwrap();
    std::fs::write(docs.join("i.svg"), SVG).unwrap();
    std::fs::write(docs.join("bad.svg"), "no").unwrap();
    std::fs::write(docs.join("lfs.png"), "version https://git-lfs").unwrap();
    let outer = br##"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9">
<image href="inner.png" width="5" height="5"/><image href="none.png" width="5" height="5"/></svg>"##;
    std::fs::write(docs.join("outer.svg"), outer).unwrap();
    std::fs::write(docs.join("inner.png"), include_bytes!("dot.png")).unwrap();
    let paragraph = json!({"type": "paragraph", "children": [
        image("pics/a%20b.png", 1),
        image("made.png", 2),
        image("i.svg", 3),
        image("bad.svg", 4),
        image("gone.png", 5),
        image("x.gif", 6),
        image("https://x.y/z.png", 7),
        image("../outside.png", 8),
        image("gone.png", 9),
        image("lfs.png", 10),
        image("outer.svg", 11),
    ]});
    let project = Project {
        documents: vec![
            nodes("a.md", json!([paragraph])),
            nodes("b.md", json!([image("/pics/a b.png", 1)])),
        ],
        files: vec![("made.png", MADE.to_vec())],
        ..Project::default()
    };
    let built = build(&project, &dir).await.unwrap();
    let images: Vec<(&str, &[u8])> = built
        .files
        .iter()
        .filter_map(|(path, bytes)| Some((path.strip_prefix("images/")?, bytes.as_slice())))
        .collect();
    let names: Vec<&str> = images.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        ["i.svg=.png", "made.png", "outer.svg=.png", "pics/a=20b.png"]
    );
    assert_eq!(images[1].1, MADE);
    assert_eq!(images[3].1, ON_DISK);
    let main = built.text("book.tex");
    assert!(
        main.contains("\\lsdimagesize{i.svg=.png}{7.5bp}{15bp}\n"),
        "{main}"
    );

    let problems = built.problems();
    // Of `gone.png` lsdocs tells itself, as a broken link.
    assert_eq!(problems.len(), 6, "{problems:#?}");
    for (at, name) in [
        (6, "x.gif"),
        (7, "https://x.y/z.png"),
        (8, "../outside.png"),
        (4, "bad.svg"),
        (10, "lfs.png"),
        (11, "none.png"),
    ] {
        let found = |p: &String| p.starts_with(&format!("a.md:{at}: ")) && p.contains(name);
        assert!(problems.iter().any(found), "{name}: {problems:#?}");
    }
    for name in ["a b.png", "i.svg", "gone.png", "inner.png", "none.png"] {
        assert!(
            built.dependencies.iter().any(|d| d.ends_with(name)),
            "{name}"
        );
    }
}
