# render-latex

lsdocs' LaTeX renderer: it writes the whole project as one book, in the order
of its navigation, for XeLaTeX and LuaLaTeX.

## The executable

lsdocs has the plugin built in. The `lsdocs-render-latex` executable is the
same plugin on its own, for a version other than the one built into
lsdocs: install it with `cargo binstall lsdocs-render-latex`,
`pip install lsdocs-render-latex` or `npm install -g @lsdocs/render-latex`,
then use it in place of the built-in with

```toml
[[plugins]]
name = "latex"
command = ["lsdocs-render-latex", "run-plugin"]
```

It has no commands of its own. `--version` prints the plugin's version and
protocol version.

Source: https://github.com/lsdocs/lsdocs-render-latex. License: Apache-2.0 OR MIT.
