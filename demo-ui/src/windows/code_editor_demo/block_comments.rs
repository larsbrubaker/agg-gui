//! The Code Editor demo's highlighter: [`rust_highlighter`](super::rust_highlighter)
//! plus `/* … */` block comments that run across lines (nested, as Rust's
//! do), through agg-gui's [`StatefulHighlighter`]. The state handed from one
//! line to the next is the comment nesting depth; the code between comments
//! is coloured by the line-oriented tokenizer, so a `/*` inside a string or a
//! `//` comment opens nothing.

use agg_gui::{current_visuals, HighlightSpan, StatefulHighlighter};

use super::{rust_highlighter, syntax_palette};

/// Rust highlighting with block comments carried between lines.
pub(super) struct RustHighlighter;

impl StatefulHighlighter for RustHighlighter {
    /// Block-comment nesting depth at the start of the line.
    type State = u32;

    fn highlight_line(&self, line: &str, depth: &u32) -> (Vec<HighlightSpan>, u32) {
        let comment = syntax_palette(&current_visuals()).comment;
        let mut depth = *depth;
        let mut out = Vec::new();
        let mut i = 0;
        while i < line.len() {
            if depth > 0 {
                // Inside a comment: run to the delimiter that closes the
                // outermost level, counting nested openers.
                let start = i;
                while i < line.len() && depth > 0 {
                    if line[i..].starts_with("/*") {
                        depth += 1;
                        i += 2;
                    } else if line[i..].starts_with("*/") {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += line[i..].chars().next().map_or(1, char::len_utf8);
                    }
                }
                out.push((start, i, comment));
                continue;
            }
            // Code: colour it line-oriented, up to the first `/*` that no
            // string or line comment covers.
            let rest = &line[i..];
            let spans = rust_highlighter(rest);
            let opener = rest
                .match_indices("/*")
                .map(|(p, _)| p)
                .find(|&p| !spans.iter().any(|&(s, e, _)| s <= p && p < e));
            let end = opener.unwrap_or(rest.len());
            out.extend(
                spans
                    .into_iter()
                    .filter(|&(s, _, _)| s < end)
                    .map(|(s, e, c)| (i + s, i + e.min(end), c)),
            );
            match opener {
                Some(p) => {
                    i += p + 2;
                    depth = 1;
                    out.push((i - 2, i, comment));
                }
                None => break,
            }
        }
        (out, depth)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(lines: &[&str]) -> Vec<(Vec<HighlightSpan>, u32)> {
        let mut depth = 0;
        lines
            .iter()
            .map(|line| {
                let (spans, out) = RustHighlighter.highlight_line(line, &depth);
                depth = out;
                (spans, out)
            })
            .collect()
    }

    #[test]
    fn a_block_comment_colours_the_lines_it_spans() {
        let comment = syntax_palette(&current_visuals()).comment;
        let out = run(&["let a = 1; /* open", "inside", "close */ let b"]);
        assert_eq!(out[0].1, 1);
        assert!(out[0].0.contains(&(11, 13, comment)), "the opener");
        assert_eq!(out[1], (vec![(0, 6, comment)], 1), "a whole line inside");
        assert_eq!(out[2].1, 0, "closed");
        assert_eq!(out[2].0[0], (0, 8, comment), "up to the closer");
    }

    #[test]
    fn nested_comments_close_at_the_outer_delimiter() {
        let out = run(&["/* a /* b */", "still */ code"]);
        assert_eq!(out[0].1, 1, "one level still open after the inner close");
        assert_eq!(out[1].1, 0);
    }

    #[test]
    fn an_opener_in_a_string_or_line_comment_opens_nothing() {
        assert_eq!(run(&["let s = \"/*\";"])[0].1, 0);
        assert_eq!(run(&["// see /* here"])[0].1, 0);
    }
}
