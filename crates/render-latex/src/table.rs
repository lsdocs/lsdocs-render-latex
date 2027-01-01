//! Tables.

use lsdocs_plugin_sdk::doctree::{Align, Node, Table, TableCell, plain_text};

use crate::images::decimal;
use crate::page::{Within, Writer};

/// The longest lines, added up, of a table as wide as its content.
const NARROW: usize = 60;

/// The most rows of a table in a box that is set in one piece. That does not
/// break across pages, and the box around it has to.
const PIECE: usize = 10;

/// How many letters a line has, wide ones with the room beside a column.
const LINE: f64 = 80.0;

/// The longest word that a column is made wide enough for.
const WORD: usize = 24;

/// How wide the columns of a table are.
#[derive(Debug, Clone, PartialEq)]
pub enum Columns {
    /// As wide as what is in them.
    Natural,
    /// Shares of the line, which add up to 1.
    Shares(Vec<f64>),
}

/// A cell in its place.
struct Cell<'a> {
    node: &'a Node,
    column: usize,
    span: usize,
}

struct Row<'a> {
    header: bool,
    cells: Vec<Cell<'a>>,
}

/// The rows with each cell's column, as HTML places them, and the number of
/// columns.
fn grid(table: &Table) -> (Vec<Row<'_>>, usize) {
    // How many more rows each column is taken by a cell above.
    let mut taken: Vec<u32> = Vec::new();
    let mut rows = Vec::new();
    for row in &table.children {
        let Node::TableRow(row) = row else { continue };
        let mut column = 0;
        let mut cells = Vec::new();
        for node in &row.children {
            while taken.get(column).is_some_and(|rows| *rows > 0) {
                column += 1;
            }
            let (span, down) = match node {
                Node::TableCell(c) => (
                    // HTML's own limits (and a bound on `taken`).
                    c.colspan.unwrap_or(1).clamp(1, 1000) as usize,
                    c.rowspan.unwrap_or(1).clamp(1, 65534),
                ),
                _ => (1, 1),
            };
            let end = column + span;
            if taken.len() < end {
                taken.resize(end, 0);
            }
            for rows in &mut taken[column..end] {
                *rows = down;
            }
            cells.push(Cell { node, column, span });
            column = end;
        }
        for rows in &mut taken {
            *rows = rows.saturating_sub(1);
        }
        rows.push(Row {
            header: row.header,
            cells,
        });
    }
    (rows, taken.len())
}

/// Whether `cell` is one line of text.
fn is_line(cell: &Node) -> bool {
    let content = match cell.children() {
        [Node::Paragraph(p)] => &p.children,
        other => other,
    };
    content.iter().flat_map(Node::descendants).all(|n| match n {
        Node::Math(n) => !n.display,
        Node::Custom(n) => n.attrs.get("inline").is_some_and(|v| v == true),
        Node::Text(_)
        | Node::Emphasis(_)
        | Node::Strong(_)
        | Node::Subscript(_)
        | Node::Superscript(_)
        | Node::InlineCode(_)
        | Node::Link(_)
        | Node::FootnoteReference(_)
        | Node::Anchor(_)
        | Node::ObjectTarget(_)
        | Node::PendingReference(_)
        | Node::Role(_) => true,
        _ => false,
    })
}

/// How wide the columns of `table` are; `fixed`: not by what is in them.
pub fn columns(table: &Table, fixed: bool) -> Columns {
    let (rows, count) = grid(table);
    let mut longest = vec![0_usize; count];
    let mut words = vec![0_usize; count];
    let mut lines = true;
    for cell in rows.iter().flat_map(|row| &row.cells) {
        lines &= is_line(cell.node);
        let text = plain_text(cell.node.children());
        let length = text.chars().count();
        if cell.span == 1 {
            let word = text.split_whitespace().map(|w| w.chars().count()).max();
            let word = word.unwrap_or_default().min(WORD);
            words[cell.column] = words[cell.column].max(word);
        }
        // What spans columns takes an equal part of each.
        for longest in &mut longest[cell.column..cell.column + cell.span] {
            *longest = (*longest).max(length.div_ceil(cell.span));
        }
    }
    if lines && longest.iter().sum::<usize>() <= NARROW {
        if !fixed {
            return Columns::Natural;
        }
        let share = |l: &usize| (*l as f64 + 4.0) / LINE;
        let shares: Vec<f64> = longest.iter().map(share).collect();
        if shares.iter().sum::<f64>() <= 1.0 {
            return Columns::Shares(shares);
        }
    }
    let weights: Vec<f64> = longest.iter().map(|l| (*l).clamp(6, 40) as f64).collect();
    let least: Vec<f64> = words.iter().map(|w| (*w as f64 + 2.0) / LINE).collect();
    Columns::Shares(shares(&weights, &least))
}

/// The line, shared out by `weights`, each share as large as `least` has it
/// if there is room for all of those.
fn shares(weights: &[f64], least: &[f64]) -> Vec<f64> {
    let all: f64 = weights.iter().sum();
    let mut fixed = vec![false; weights.len()];
    loop {
        let sum = |fixed: &[bool], of: &[f64], want| -> f64 {
            let kept = of.iter().zip(fixed).filter(|(_, f)| **f == want);
            kept.map(|(x, _)| x).sum()
        };
        let room = 1.0 - sum(&fixed, least, true);
        let rest = sum(&fixed, weights, false);
        if room <= 0.0 || rest <= 0.0 {
            return weights.iter().map(|weight| weight / all).collect();
        }
        let share = |i: usize| weights[i] / rest * room;
        let small = (0..weights.len()).find(|i| !fixed[*i] && share(*i) < least[*i]);
        match small {
            Some(i) => fixed[i] = true,
            None => {
                let of = |i| if fixed[i] { least[i] } else { share(i) };
                return (0..weights.len()).map(of).collect();
            }
        }
    }
}

/// The type of a column, or of a cell over several.
fn column(widths: &Columns, at: usize, span: usize, align: Option<&Align>) -> String {
    let letter = match align {
        Some(Align::Center) => 'c',
        Some(Align::Right) => 'r',
        _ => 'l',
    };
    match widths {
        Columns::Natural => letter.to_string(),
        Columns::Shares(shares) => {
            let share: f64 = shares.iter().skip(at).take(span).sum();
            // Rounded down: the sum is no more than the line.
            let share = decimal((share * 10_000.0).floor() / 10_000.0);
            format!("{}{{{share}}}", letter.to_ascii_uppercase())
        }
    }
}

impl<'a> Writer<'a> {
    pub(crate) fn table(&mut self, table: &'a Table) -> String {
        let (rows, count) = grid(table);
        if count == 0 {
            return String::new();
        }
        // Not in the first cell, where they would take a line.
        let marks = self.take_marks();
        let long = self.within == Within::Page;
        let pieces = self.within == Within::Boxed && rows.len() > PIECE;
        let widths = columns(table, pieces);
        let heads = rows.iter().take_while(|row| row.header).count();
        // A table of header rows only has nothing to repeat them over.
        let heads = if heads == rows.len() { 0 } else { heads };
        let types: String = (0..count)
            .map(|at| column(&widths, at, 1, table.align.get(at)))
            .collect();
        let (mut head, mut body) = (String::new(), Vec::new());
        for (i, row) in rows.iter().enumerate() {
            let text = self.held(Within::Cell, |w| w.row(row, &widths, count, &table.align));
            if i < heads {
                head.push_str(&text);
            } else {
                body.push(text);
            }
        }
        if !head.is_empty() && !long {
            head.push_str("\\midrule\n");
        }
        if pieces {
            // Each row is a table, with columns of the same width.
            let last = body.len() - 1;
            let pieces = body.iter().enumerate().map(|(i, row)| {
                let top = if i == 0 {
                    format!("\\toprule\n{head}")
                } else {
                    String::new()
                };
                let bottom = if i == last { "\\bottomrule\n" } else { "" };
                format!(
                    "\\lsdrow\\begin{{tabular}}{{{types}}}\n{top}{row}{bottom}\\end{{tabular}}\n"
                )
            });
            let pieces: String = pieces.collect();
            return format!("{marks}\\begin{{lsdrows}}\n{pieces}\\end{{lsdrows}}");
        }
        let body = body.concat();
        let (start, name) = if long {
            ("", "longtable")
        } else {
            ("\\par\\noindent\n", "tabular")
        };
        let rule = if long && !head.is_empty() {
            "\\midrule\n"
        } else {
            ""
        };
        let (after, end) = if long {
            ("\\endhead\n\\bottomrule\n\\endfoot\n", "")
        } else {
            ("", "\\bottomrule\n")
        };
        format!(
            "{marks}{start}\\begin{{{name}}}{{{types}}}\n\\toprule\n{head}{rule}{after}{body}{end}\\end{{{name}}}"
        )
    }

    fn row(&mut self, row: &Row<'a>, widths: &Columns, count: usize, align: &[Align]) -> String {
        let mut out = String::new();
        let mut at = 0;
        for cell in &row.cells {
            // Below a cell that spans rows nothing is written.
            out.push_str(&"&".repeat(cell.column - at));
            let stub = matches!(cell.node, Node::TableCell(TableCell { header: true, .. }));
            let content = self.flow(cell.node.children());
            let bold = if row.header || stub {
                "\\bfseries "
            } else {
                ""
            };
            // In braces, as a `[` at the start would belong to the `\\`
            // before it.
            let content = if content.is_empty() {
                String::new()
            } else {
                format!("{{{bold}{content}}}")
            };
            if cell.span > 1 {
                let span = cell.span;
                let kind = column(widths, cell.column, span, align.get(cell.column));
                out.push_str(&format!("\\multicolumn{{{span}}}{{{kind}}}{{{content}}}"));
            } else {
                out.push_str(&content);
            }
            at = cell.column + cell.span - 1;
        }
        out.push_str(&"&".repeat(count - 1 - at));
        out.push_str("\\\\\n");
        out
    }
}
