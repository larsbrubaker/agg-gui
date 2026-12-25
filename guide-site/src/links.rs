//! Says where a link in the guide points, from its spelling alone. Used by
//! [`crate::check`] to refuse links that lead nowhere and by [`crate::html`]
//! to send a link between pages to the other page's HTML.

/// Schemes a link may have. Anything else (`javascript:`, `data:`, `file:`)
/// is refused rather than listed as unsafe.
const SCHEMES: [&str; 3] = ["https", "http", "mailto"];

/// Where a link points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target<'a> {
    /// A URL with an allowed scheme and an address.
    External,
    /// A URL with an allowed scheme and no address after it. A browser reads
    /// `https:page` as the relative link `page`.
    NoAddress,
    /// A page (`None` for the one holding the link), and the heading in it.
    Page {
        name: Option<&'a str>,
        fragment: Option<&'a str>,
    },
    /// Anything else relative: a file of the guide folder, if it exists.
    File(&'a str),
    /// A URL whose scheme is not allowed.
    BadScheme(&'a str),
}

/// Where `destination` points.
pub fn target(destination: &str) -> Target<'_> {
    if let Some((scheme, rest)) = destination.split_once(':') {
        // A `:` after a `/`, `?` or `#` is part of a relative link.
        if !scheme.contains(['/', '?', '#']) {
            let allowed = SCHEMES.iter().any(|s| scheme.eq_ignore_ascii_case(s));
            return if !allowed {
                Target::BadScheme(scheme)
            } else if has_address(scheme, rest) {
                Target::External
            } else {
                Target::NoAddress
            };
        }
    }
    let (path, fragment) = match destination.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (destination, None),
    };
    if path.is_empty() && fragment.is_some() {
        Target::Page {
            name: None,
            fragment,
        }
    } else if path.ends_with(".md") {
        Target::Page {
            name: Some(path),
            fragment,
        }
    } else {
        Target::File(destination)
    }
}

/// Whether `rest`, what follows `scheme:`, names a host (or, for `mailto`, a
/// mailbox at one).
fn has_address(scheme: &str, rest: &str) -> bool {
    if scheme.eq_ignore_ascii_case("mailto") {
        let address = rest.split('?').next().unwrap_or_default();
        return address
            .split_once('@')
            .is_some_and(|(mailbox, host)| !mailbox.is_empty() && !host.is_empty());
    }
    let Some(rest) = rest.strip_prefix("//") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    // Past an IPv6 address's brackets, a `:` starts the port.
    host.starts_with(|c: char| c.is_alphanumeric() || c == '[')
}

/// The destination a link gets in the HTML: a page's `.md` becomes `.html`,
/// with its fragment, and everything else stays as written.
pub fn html_destination(destination: &str) -> String {
    match target(destination) {
        Target::Page {
            name: Some(name),
            fragment,
        } => {
            let stem = name.strip_suffix(".md").unwrap_or(name);
            let fragment = fragment.map(|f| format!("#{f}")).unwrap_or_default();
            format!("{stem}.html{fragment}")
        }
        _ => destination.to_string(),
    }
}
