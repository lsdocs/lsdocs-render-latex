//! Makes the book of a list of documents, as the host does.
#![allow(clippy::unwrap_used, dead_code)]

use std::collections::BTreeMap;
use std::path::Path;

use lsdocs_plugin_sdk::doctree::{Document, Node, Value};
use lsdocs_plugin_sdk::protocol::{
    CollectionParams, ConfigInfo, Diagnostic, Entry, FileEntry, FormatInfo, HookProjectParams,
    InitializeParams, ProjectInfo, RenderParams, RenderResult, SiteInfo,
};
use lsdocs_plugin_sdk::shape::File;
use lsdocs_plugin_sdk::{Context, testing};
use serde_json::json;

/// What a book is made of.
#[derive(Default)]
pub struct Project {
    pub documents: Vec<Document>,
    /// transform-nav's tree.
    pub tree: Option<Value>,
    /// The text of `settings.toml`.
    pub settings: &'static str,
    pub title: Option<&'static str>,
    /// Files that other plugins write.
    pub files: Vec<(&'static str, Vec<u8>)>,
}

/// The book.
#[derive(Debug, Default)]
pub struct Built {
    pub files: BTreeMap<String, Vec<u8>>,
    /// The problems found in the pages, then those in the book.
    pub diagnostics: Vec<Diagnostic>,
    /// What the hook depends on.
    pub dependencies: Vec<String>,
}

impl Built {
    pub fn text(&self, path: &str) -> &str {
        let bytes = self.files.get(path).unwrap_or_else(|| {
            panic!("no {path} in {:?}", self.files.keys());
        });
        std::str::from_utf8(bytes).unwrap()
    }

    /// The codes and messages.
    pub fn problems(&self) -> Vec<String> {
        let line = |d: &Diagnostic| {
            let source = d.source.as_deref().unwrap_or_default();
            let span = d.span.map(|s| format!(":{}", s.start)).unwrap_or_default();
            format!("{source}{span}: {}", d.message)
        };
        self.diagnostics.iter().map(line).collect()
    }
}

fn format() -> FormatInfo {
    FormatInfo {
        name: "latex".into(),
        markup: "latex".into(),
    }
}

/// Makes the book of `project`, whose directory is `root`, with the sources
/// in `docs`.
pub async fn build(project: &Project, root: &Path) -> Result<Built, String> {
    let config = root.join(".config");
    std::fs::create_dir_all(config.join("lsdocs/latex")).unwrap();
    std::fs::write(config.join("lsdocs/latex/settings.toml"), project.settings).unwrap();
    let slashes = |path: &Path| path.to_str().unwrap().replace('\\', "/");
    let params = InitializeParams {
        project: ProjectInfo {
            root: Some(slashes(root)),
            source_dir: Some(slashes(&root.join("docs"))),
            ..ProjectInfo::default()
        },
        site: SiteInfo {
            title: project.title.map(Into::into),
            ..SiteInfo::default()
        },
        config: ConfigInfo {
            dir: slashes(&config),
            name: "latex".into(),
            ..ConfigInfo::default()
        },
        stash: slashes(&root.join("stash")),
        ..InitializeParams::default()
    };
    let plugin = lsdocs_render_latex::plugin();
    let setup = plugin.setup(&params)?;
    let ctx = testing::context_for(&setup, format());

    let mut built = Built::default();
    let mut entries: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
    for name in ["latex-pages", "latex-drawn-files", "nav-tree", "files"] {
        entries.insert(name.into(), Vec::new());
    }
    for document in &project.documents {
        let params = RenderParams {
            document: document.clone(),
            format: format(),
        };
        let result: RenderResult = plugin.render(params, &ctx).await.unwrap();
        built.diagnostics.extend(result.diagnostics);
        for (name, values) in result.entries {
            let values = values.into_iter().map(|value| Entry {
                from: "latex".into(),
                source: Some(document.source.clone()),
                value,
            });
            entries.get_mut(&name).unwrap().extend(values);
        }
    }
    let other = |value: Value| Entry {
        from: "other".into(),
        source: None,
        value,
    };
    let tree = entries.get_mut("nav-tree").unwrap();
    tree.extend(project.tree.clone().map(other));
    let files = entries.get_mut("files").unwrap();
    files.extend(project.files.iter().map(|(path, bytes)| {
        let content = ctx.stash().write(path, bytes).unwrap();
        other(serde_json::to_value(FileEntry::new(*path, content.0)).unwrap())
    }));
    for (name, entries) in entries {
        let params = CollectionParams {
            name,
            entries,
            format: format(),
        };
        plugin.collection(params, &ctx).await.unwrap();
    }
    let params = HookProjectParams {
        hook: "book".into(),
        format: format(),
    };
    let result = plugin
        .hook_project(params, &ctx)
        .await
        .map_err(|e| e.to_string())?;
    built.diagnostics.extend(result.diagnostics);
    built.dependencies = result.dependencies;
    for value in result.entries.get("files").into_iter().flatten() {
        let file: FileEntry = serde_json::from_value(value.clone()).unwrap();
        let bytes = read(&ctx, file.content);
        assert!(built.files.insert(file.path, bytes).is_none());
    }
    Ok(built)
}

fn read(ctx: &Context, content: lsdocs_plugin_sdk::protocol::FileContent) -> Vec<u8> {
    ctx.stash().read(&File(content)).unwrap()
}

/// An empty directory of its own for the test `name`.
pub fn directory(name: &str) -> std::path::PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    dir
}

/// A page of Markdown.
pub fn page(source: &str, text: &str) -> Document {
    let (doc, diagnostics) = lsdocs_parser_markdown::myst::parse(source, text);
    assert!(diagnostics.is_empty(), "{source}: {diagnostics:?}");
    doc
}

/// A page of nodes, as JSON has them.
pub fn nodes(source: &str, children: Value) -> Document {
    let children: Vec<Node> = serde_json::from_value(children).unwrap();
    Document {
        children,
        ..Document::new(source)
    }
}

/// An item of the navigation tree.
pub fn item(title: &str, source: Option<&str>, children: Vec<Value>) -> Value {
    json!({"title": title, "source": source, "section": false, "children": children})
}
