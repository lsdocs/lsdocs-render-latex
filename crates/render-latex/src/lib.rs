//! First-party LaTeX renderer plugin: the whole project as one book, for
//! XeLaTeX and LuaLaTeX.
//!
//! The format `latex` goes to a directory of its own. `render` makes LaTeX
//! of each document that does not know its place in the book, and writes
//! it to the collection `latex-pages`, so an unchanged page comes from the
//! cache. The hook `book` (project scope, stage `index`) puts the pages in
//! the order of transform-nav's `nav-tree` (without it, in that of their
//! paths) and writes:
//!
//! - `<file>.tex`, the main file;
//! - `pages/<document>.tex`, one for each document;
//! - `images/`, the images that pages show, an SVG as a PNG;
//! - `lsdocs.sty`, the package with the commands that all of them use.
//!
//! Settings (`.config/lsdocs/latex/settings.toml`): see [`Options`].
//!
//! Plugins draw nodes for it in the markup `latex`; the files that such a
//! drawing names are written as they are.

mod book;
mod escape;
mod images;
mod options;
mod page;
mod table;
#[cfg(test)]
mod tests;

use lsdocs_plugin_sdk::hooks::FILES;
use lsdocs_plugin_sdk::print::NAV_TREE;
use lsdocs_plugin_sdk::protocol::{
    Data, FileEntry, RenderFormat, RenderParams, RenderResult, Stage,
};
use lsdocs_plugin_sdk::{
    Collection, Context, Hook, Plugin, PluginResult, RenderResultExt, Renderer,
};

pub use options::Options;
pub use page::{Page, Place};

/// What `render` made of each document.
const PAGE_TEXTS: Collection<Page> = Collection::new("latex-pages");

/// The files that what plugins draw in the pages names.
const DRAWN_FILES: Collection<FileEntry> = Collection::new("latex-drawn-files");

/// The format's name, and that of its markup.
const LATEX: &str = "latex";

/// The plugin, as registered with the host.
pub fn plugin() -> Plugin {
    Plugin::new("render-latex", env!("CARGO_PKG_VERSION"))
        .settings(options::load)
        .renderer(Latex)
        .hook(
            Hook::project("book", Stage::Index)
                .reads(&PAGE_TEXTS)
                .reads(&DRAWN_FILES)
                .reads(&NAV_TREE)
                .reads(&FILES)
                .writes(&FILES)
                .formats(&[LATEX]),
            book::Book,
        )
        // The settings are part of every key. Links to files that are no
        // pages go to the website.
        .cache_key(|setup| Some(format!("site {:?}", setup.params.site.base_url)))
}

struct Latex;

impl Renderer for Latex {
    fn formats(&self) -> Vec<RenderFormat> {
        vec![RenderFormat {
            separate: true,
            pages: false,
            ..RenderFormat::from(LATEX)
        }]
    }

    fn writes(&self) -> Vec<Data> {
        vec![PAGE_TEXTS.data(), DRAWN_FILES.data()]
    }

    async fn render(&self, params: RenderParams, ctx: &Context) -> PluginResult<RenderResult> {
        let options = Options::from_value(ctx.settings());
        let (page, diagnostics) =
            page::page(&params.document, &options, &ctx.site(), ctx.drawn_files());
        let mut result = RenderResult {
            diagnostics,
            ..RenderResult::default()
        };
        result.add(&PAGE_TEXTS, page)?;
        for file in ctx.drawn_files() {
            result.add(&DRAWN_FILES, file.clone())?;
        }
        Ok(result)
    }
}
