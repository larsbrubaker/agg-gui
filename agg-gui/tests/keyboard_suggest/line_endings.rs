//! The embedded word list reads the same with CRLF line endings as with LF:
//! a Windows checkout made with `core.autocrlf=true` writes the file with
//! CRLF, and `include_bytes!` compiles in whatever the checkout holds.

use agg_gui::widgets::on_screen_keyboard::suggest::probe;

/// The shipped list with every line ending made `ending`, leaked so the
/// parser can keep borrowing it as it does the embedded bytes.
fn list_with_line_ending(ending: &str) -> &'static [u8] {
    let text = include_str!("../../assets/dictionaries/en.words");
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for line in text.lines() {
        out.push_str(line);
        out.push_str(ending);
    }
    Box::leak(out.into_boxed_str()).as_bytes()
}

#[test]
fn crlf_list_parses_to_the_same_words_as_lf() {
    let lf = probe::parse_words(list_with_line_ending("\n"));
    let crlf = probe::parse_words(list_with_line_ending("\r\n"));
    assert_eq!(lf.len(), 72_657);
    assert_eq!(crlf.len(), lf.len());
    let first_difference = lf.iter().zip(&crlf).position(|(a, b)| a != b);
    assert_eq!(first_difference, None, "first differing word");
    assert!(lf.contains(&"the"));
}

/// A last line with no line ending, and a lone carriage return at the very
/// end, still give only whole words.
#[test]
fn last_line_without_an_ending_is_read() {
    let words = probe::parse_words(b"0the\r\n1tea\r\n2Tehran");
    assert_eq!(words, ["the", "tea", "Tehran"]);
    let words = probe::parse_words(b"0the\r\n1tea\r");
    assert_eq!(words, ["the", "tea"]);
}
