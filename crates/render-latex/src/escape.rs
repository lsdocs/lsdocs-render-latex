//! Text as LaTeX prints it: every character as written, none a command or
//! a part of a ligature.

/// `s` for a paragraph, a heading or a caption.
pub fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = '\0';
    // Whether this is in an address, which has to break somewhere.
    let mut address = false;
    let mut chars = s.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if matches!(last, '\0' | ' ') {
            let word = s[at..].split_whitespace().next();
            address = word.is_some_and(|word| word.contains("://"));
        }
        if c.is_whitespace() && c != '\u{a0}' && c != '\u{202f}' {
            // A blank line would end the paragraph.
            if !matches!(last, ' ' | '\n') {
                out.push(if c == '\n' { '\n' } else { ' ' });
            }
            last = ' ';
            continue;
        }
        push(c, last, &mut out);
        // Chinese and Japanese have no spaces to break a line at.
        let breaks = chars.peek().is_some_and(|(_, next)| {
            is_cjk(c) && is_cjk(*next)
                || address && "/.,_:?&=-".contains(c) && next.is_alphanumeric()
        });
        if breaks {
            out.push_str("\\lsdbrk{}");
        }
        last = c;
    }
    out
}

/// `s`, code of one line: its spaces stay, and a line may break after a
/// space and after what separates names.
pub fn code(s: &str) -> String {
    let separates = |c: char| "/.,_:(".contains(c);
    let mut out = String::with_capacity(s.len());
    let mut last = '\0';
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\t' => out.push_str(&"\\lsdsp{}".repeat(4)),
            c if c.is_whitespace() => out.push_str("\\lsdsp{}"),
            c => push(c, last, &mut out),
        }
        // Not before the rest of `::=` or `()`, nor before a space, where it
        // breaks anyway.
        // A hyphen between words, not one before an option.
        let separates = separates(c) || (c == '-' && last.is_alphanumeric());
        if separates && chars.peek().is_none_or(|next| next.is_alphanumeric()) {
            out.push_str("\\lsdbrk{}");
        }
        last = c;
    }
    out
}

/// Adds `c`, which is not a space and comes after `last`.
fn push(c: char, last: char, out: &mut String) {
    // TeX makes one character of each of these pairs, in LuaTeX also with
    // `{}` between them.
    if c == last && "-,<>".contains(c) {
        out.push_str("\\lsdsplit{}");
    }
    match c {
        '\\' => out.push_str("\\textbackslash{}"),
        '{' | '}' | '$' | '&' | '#' | '_' | '%' => {
            out.push('\\');
            out.push(c);
        }
        '~' => out.push_str("\\textasciitilde{}"),
        '^' => out.push_str("\\textasciicircum{}"),
        '\'' => out.push_str("\\textquotesingle{}"),
        '"' => out.push_str("\\textquotedbl{}"),
        '`' => out.push_str("\\textasciigrave{}"),
        '\u{a0}' | '\u{202f}' => out.push('~'),
        '\u{ad}' => out.push_str("\\-"),
        '\u{200b}' => out.push_str("\\lsdbrk{}"),
        c if is_invisible(c) => {}
        c if may_lack(c) => {
            out.push_str("\\lsdsym{");
            out.push(c);
            out.push('}');
        }
        c => out.push(c),
    }
}

/// What has no look of its own: control characters, joiners, directions and
/// variation selectors.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{e0000}'..='\u{e0fff}')
}

/// Whether the main font may not have `c`: all but the usual Latin letters
/// and punctuation.
fn may_lack(c: char) -> bool {
    matches!(c, '\u{132}' | '\u{133}' | '\u{138}' | '\u{149}' | '\u{166}' | '\u{167}'
        | '\u{180}'..='\u{217}' | '\u{21c}'..='\u{24f}')
        || c >= '\u{250}'
            && !matches!(c, '\u{2013}' | '\u{2014}' | '\u{2018}'..='\u{201e}' | '\u{2020}'..='\u{2022}'
            | '\u{2026}' | '\u{2039}' | '\u{203a}')
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{3ffff}')
}

/// `s` for `\href`.
pub fn url(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '%' | '#' | '&' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_ascii_alphanumeric() || "-._/:?@!*'()+,;=[]".contains(c) => out.push(c),
            c => {
                for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                    out.push_str(&format!("\\%{byte:02X}"));
                }
            }
        }
    }
    out
}

/// `s` in file names, destinations and the names of footnotes, which are
/// then safe in TeX and on every system: characters other than
/// `A-Za-z0-9./-`, and a `.` at the start of a part, are `=` and two hex
/// digits for each byte.
pub fn name(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut starts = true;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '/' || (c == '.' && !starts) {
            out.push(c);
        } else {
            for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                out.push_str(&format!("={byte:02X}"));
            }
        }
        starts = c == '/';
    }
    out
}

/// The name of a place to link to: `guide/a.md:install`, or a document's
/// start.
pub fn destination(document: &str, anchor: Option<&str>) -> String {
    match anchor {
        Some(anchor) => format!("{}:{}", name(document), name(anchor)),
        None => name(document),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_special_character_is_printed() {
        assert_eq!(
            text("50% of #1 {a_b} ~ ^ \\ $ &"),
            "50\\% of \\#1 \\{a\\_b\\} \\textasciitilde{} \\textasciicircum{} \\textbackslash{} \\$ \\&"
        );
    }

    #[test]
    fn no_ligatures() {
        assert_eq!(
            text("--a 'b' \"c\" `d`"),
            "-\\lsdsplit{}-a \\textquotesingle{}b\\textquotesingle{} \\textquotedbl{}c\\textquotedbl{} \
             \\textasciigrave{}d\\textasciigrave{}"
        );
        assert_eq!(text("---"), "-\\lsdsplit{}-\\lsdsplit{}-");
        assert_eq!(text("<<,,"), "<\\lsdsplit{}<,\\lsdsplit{},");
    }

    #[test]
    fn spaces_and_what_is_not_seen() {
        assert_eq!(text("a\u{a0}b\u{ad}c"), "a~b\\-c");
        assert_eq!(text("a\n\n  b\tc"), "a\nb c");
        assert_eq!(text("\u{2764}\u{fe0f}"), "\\lsdsym{\u{2764}}");
        assert_eq!(text("a\u{200d}b\u{7}\u{200b}c"), "ab\\lsdbrk{}c");
    }

    #[test]
    fn characters_fonts_may_lack() {
        assert_eq!(text("\u{e9}\u{2014}\u{2026}"), "\u{e9}\u{2014}\u{2026}");
        assert_eq!(text("\u{2264}"), "\\lsdsym{\u{2264}}");
        assert_eq!(text("\u{2023}"), "\\lsdsym{\u{2023}}");
        assert_eq!(
            text("\u{6587}\u{5b57}\u{3002}"),
            "\\lsdsym{\u{6587}}\\lsdbrk{}\\lsdsym{\u{5b57}}\\lsdsym{\u{3002}}"
        );
    }

    #[test]
    fn letters_that_latin_modern_lacks() {
        // Polish, Czech and Romanian are in it.
        let has = "\u{142}\u{159}\u{219}\u{21b}\u{131}";
        assert_eq!(text(has), has);
        for lacks in ["\u{167}", "\u{18f}", "\u{133}", "\u{138}", "\u{149}"] {
            assert_eq!(text(lacks), format!("\\lsdsym{{{lacks}}}"));
        }
    }

    #[test]
    fn an_address_may_break() {
        assert_eq!(
            text("a/b https://x.y/z?q=1 a/b"),
            "a/b https://\\lsdbrk{}x.\\lsdbrk{}y/\\lsdbrk{}z?\\lsdbrk{}q=\\lsdbrk{}1 a/b"
        );
    }

    #[test]
    fn code_keeps_its_spaces() {
        assert_eq!(code("a  b"), "a\\lsdsp{}\\lsdsp{}b");
        assert_eq!(code("\t"), "\\lsdsp{}\\lsdsp{}\\lsdsp{}\\lsdsp{}");
        assert_eq!(code("a::b/c_d"), "a::\\lsdbrk{}b/\\lsdbrk{}c\\_\\lsdbrk{}d");
        assert_eq!(code("a ::= f()"), "a\\lsdsp{}::=\\lsdsp{}f()");
        assert_eq!(code("--x-y"), "-\\lsdsplit{}-x-\\lsdbrk{}y");
    }

    #[test]
    fn urls() {
        assert_eq!(
            url("https://e.org/a%20b?x=1&y#z~{\u{e9}"),
            "https://e.org/a\\%20b?x=1\\&y\\#z\\%7E\\%7B\\%C3\\%A9"
        );
    }

    #[test]
    fn names() {
        assert_eq!(name("a b#\u{e9}.md"), "a=20b=23=C3=A9.md");
        assert_eq!(name("../x"), "=2E./x");
        assert_eq!(name("a/.b/..c"), "a/=2Eb/=2E.c");
        assert_eq!(name("a_b=c"), "a=5Fb=3Dc");
        assert_eq!(
            destination("guide/a.md", Some("install")),
            "guide/a.md:install"
        );
        assert_eq!(destination("a:b", None), "a=3Ab");
    }
}
