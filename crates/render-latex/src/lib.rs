//! First-party LaTeX renderer plugin.

use lsdocs_plugin_sdk::Plugin;

/// The plugin, as registered with the host.
pub fn plugin() -> Plugin {
    Plugin::new("render-latex", env!("CARGO_PKG_VERSION"))
}
