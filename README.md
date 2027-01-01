# lsdocs-render-latex

Part of [lsdocs](https://github.com/lsdocs), a documentation processor
built on an LSP-style protocol, whose parsers, transformers and renderers
are plugins.

`crates/render-latex` (`lsdocs-render-latex`, builtin `render-latex`): the
LaTeX renderer. It writes the whole project as one book, for XeLaTeX and
LuaLaTeX:

| File | What |
|---|---|
| `<title>.tex` | The book: its title, its options, its pages in the order of the navigation. |
| `lsdocs.sty` | The commands that the pages use. |
| `pages/` | The text of each page. |
| `images/` | The images; an SVG is drawn as a PNG. |

```sh
lsdocs build --format latex
cd <output>
latexmk -xelatex book.tex
```

## Options

In `.config/lsdocs/latex/settings.toml`:

| Option | Default | What |
|---|---|---|
| `title` | the site's title | The title of the book. |
| `author` | none | Its author. |
| `file` | from the title | The name of the main file, without `.tex`. |
| `paper` | `"a4"` | `a4`, `a5`, `b5`, `letter`, `legal` or `executive`. |
| `contents_depth` | `3` | The levels in the table of contents: 1 has the chapters only. |
| `numbering` | `true` | Numbers of chapters and sections. |
| `preamble` | none | A file of LaTeX, put before the book begins: fonts, colors, other packages. |
| `warn_raw` | `true` | Warn about raw HTML, which is left out. |

## Testing

`nur test latex` compiles a book with all that can be in a page, with both
engines. It needs [TinyTeX](https://yihui.org/tinytex/) or TeX Live on
`PATH`, with the packages of `crates/render-latex/tests/tex-packages.txt`.

## Known limitations

- Latin Modern, the font of the book, has Latin letters only. What it lacks
  comes from DejaVu Sans Mono where TeX has the package `dejavu`, or from the
  font that the preamble names with `\lsdocsfallback{Font Name}`. A character
  that is in neither is printed as its number, with a warning in TeX's log.
  Scripts whose letters join or combine need `\setmainfont` with a font of
  that script.
- A cell of a table that goes over several rows is in the first of them, and
  the others are empty.
- A formula is given to TeX as it is written: one that only MathJax or KaTeX
  understands does not compile.
