//! The plugin's settings.

use lsdocs_plugin_sdk::config::{Loaded, parse, settings_toml};
use lsdocs_plugin_sdk::doctree::Value;
use lsdocs_plugin_sdk::protocol::ConfigInfo;
use serde::Deserialize;

/// The papers that the class `book` knows.
const PAPERS: &[&str] = &["a4", "a5", "b5", "letter", "legal", "executive"];

/// Chapters, sections and so on to subparagraphs.
const DEEPEST: u8 = 6;

/// The settings, from `.config/lsdocs/latex/settings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    /// The book's title. Default: the site's.
    pub title: Option<String>,
    /// Its author.
    pub author: Option<String>,
    /// The name of its main file, without `.tex`. Default: from the title.
    pub file: Option<String>,
    /// The paper: `a4`, `a5`, `b5`, `letter`, `legal` or `executive`.
    pub paper: String,
    /// How many levels the table of contents has, chapters being the first.
    pub contents_depth: u8,
    /// Whether chapters and sections have numbers.
    pub numbering: bool,
    /// A file with LaTeX for the preamble, relative to the project.
    pub preamble: Option<String>,
    /// Whether to warn of raw HTML, which a book cannot show.
    pub warn_raw: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            title: None,
            author: None,
            file: None,
            paper: "a4".into(),
            contents_depth: 3,
            numbering: true,
            preamble: None,
            warn_raw: true,
        }
    }
}

impl Options {
    /// The options that `settings`, checked by [`load`], have.
    pub fn from_value(settings: &Value) -> Self {
        parse(settings, "").unwrap_or_default()
    }
}

/// Reads the settings. One that is unknown or wrong is an error that names
/// it.
pub fn load(config: &ConfigInfo) -> Result<Loaded, String> {
    let loaded = settings_toml(config)?;
    let file = loaded.files.first().map(String::as_str).unwrap_or_default();
    let options: Options = parse(&loaded.settings, file)?;
    if !PAPERS.contains(&options.paper.as_str()) {
        return Err(format!(
            "{file}: `paper` must be one of {}, not {:?}",
            PAPERS.join(", "),
            options.paper
        ));
    }
    if let Some(name) = &options.file
        && (name.trim().is_empty()
            || name.starts_with('.')
            || name.contains(['/', '\\'])
            || name.ends_with(".tex"))
    {
        return Err(format!(
            "{file}: `file` must be a file name without a directory and without `.tex`, not {name:?}"
        ));
    }
    if options.contents_depth > DEEPEST {
        return Err(format!(
            "{file}: `contents_depth` must be at most {DEEPEST}, not {}",
            options.contents_depth
        ));
    }
    Ok(loaded)
}
