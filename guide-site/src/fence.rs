//! The language tag of a code block (`rust,no_run`). [`crate::page`] refuses
//! the tags that would keep rustdoc from compiling a Rust example, and
//! [`crate::html`] names the block after its language.
//!
//! Both lists are closed on purpose: rustdoc skips a block it does not take
//! for Rust (`rs`, `Rust`) without a word, and compiles some that name no
//! language, so only a known tag says what will happen to a block.

/// The languages a block may name. Add one here when a page needs it.
const LANGUAGES: [&str; 8] = [
    "html",
    "js",
    "json",
    "powershell",
    "rust",
    "sh",
    "text",
    "toml",
];

/// What a Rust block may add for rustdoc. Each still compiles the block, on
/// the machine building the guide or, for `ignore-wasm32`, on every other
/// target. `compile_fail` is left out because it passes whatever the error is.
const RUST_ATTRIBUTES: [&str; 3] = ["no_run", "ignore-wasm32", "should_panic"];

/// The language a tag names, its first word.
pub fn language(tag: &str) -> &str {
    split(tag).0
}

/// Check the tag of a fenced block, or say what is wrong with it.
pub fn check(tag: &str) -> Result<(), String> {
    let (language, attributes) = split(tag);
    if !LANGUAGES.contains(&language) {
        return Err(format!(
            "a code block names its language, one of {}; this one is tagged `{tag}`",
            LANGUAGES.join(", ")
        ));
    }
    let allowed: &[&str] = if language == "rust" {
        &RUST_ATTRIBUTES
    } else {
        &[]
    };
    match attributes
        .into_iter()
        .flat_map(|attributes| attributes.split(','))
        .map(str::trim)
        .find(|attribute| !allowed.contains(attribute))
    {
        Some(attribute) => Err(format!(
            "a `{language}` code block does not take `{attribute}`; it may have {}",
            if allowed.is_empty() {
                "no attributes".to_string()
            } else {
                allowed.join(", ")
            }
        )),
        None => Ok(()),
    }
}

/// The language, and what follows the comma or space after it.
fn split(tag: &str) -> (&str, Option<&str>) {
    match tag.split_once(|c: char| c == ',' || c.is_whitespace()) {
        Some((language, attributes)) => (language, Some(attributes)),
        None => (tag, None),
    }
}
