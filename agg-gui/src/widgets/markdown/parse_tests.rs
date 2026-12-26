//! Unit tests for `parse.rs`, pulled in via `#[path]` as its child `tests`
//! module: code blocks keep their lines and indentation, list items their
//! markers, and pipe tables are the ones Markdig finds.

use super::*;

#[test]
fn fenced_code_blocks_preserve_lines_and_indentation() {
    let items = parse_markdown("```toml\n[dependencies]\nagg-gui = \"0.1\"\n  indented\n```");
    let code = items.iter().find_map(|item| {
        if let ParagraphItem::CodeBlock(lines) = item {
            Some(lines)
        } else {
            None
        }
    });

    assert_eq!(
        code,
        Some(&vec![
            "[dependencies]".to_string(),
            "agg-gui = \"0.1\"".to_string(),
            "  indented".to_string()
        ])
    );
}

#[test]
fn unordered_lists_preserve_bullet_markers() {
    let items = parse_markdown("- Alpha\n- Beta");
    let first_text = items.iter().find_map(|item| {
        if let ParagraphItem::Flow { items, .. } = item {
            items.first().and_then(|inline| {
                if let InlineItem::Text { text, .. } = inline {
                    Some(text.as_str())
                } else {
                    None
                }
            })
        } else {
            None
        }
    });

    assert_eq!(first_text, Some("• Alpha"));
}

fn tables(items: &[ParagraphItem]) -> Vec<Vec<Vec<String>>> {
    items
        .iter()
        .filter_map(|item| match item {
            ParagraphItem::Table { rows, .. } => Some(rows.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn rust_only_pipe_tables_are_the_ones_markdig_finds() {
    // A pipe in a code span keeps its cell (GFM would split it and refuse the table).
    let items = parse_markdown("| a\\|b | `c|d` |\n|---|---|\n| x | `y|z` |");
    assert_eq!(
        tables(&items),
        [vec![
            vec!["a|b".to_string(), "c|d".to_string()],
            vec!["x".to_string(), "y|z".to_string()],
        ]]
    );

    // Header and delimiter rows of different widths, and a wider body row.
    let items = parse_markdown("| a |\n|---|---|\n\n| a | b |\n|---|\n| c | d | e |");
    assert_eq!(
        tables(&items),
        [
            vec![vec!["a".to_string()]],
            vec![
                vec!["a".to_string(), "b".to_string(), String::new()],
                vec!["c".to_string(), "d".to_string(), "e".to_string()],
            ],
        ]
    );

    // A line without a pipe after the header makes the whole paragraph text.
    let items = parse_markdown("| a | b |\n|---|---|\nplain");
    assert!(tables(&items).is_empty());
    let ParagraphItem::Flow { items: inline, .. } = &items[0] else {
        panic!("expected a paragraph");
    };
    let InlineItem::Text { text, .. } = &inline[0] else {
        panic!("expected text");
    };
    assert_eq!(text, "| a | b | |---|---| plain");
}
