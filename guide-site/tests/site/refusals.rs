//! Each rule a guide must keep (listed in the crate docs), broken on purpose:
//! the build fails, says which file and link, and writes nothing.

use crate::support::TempGuide;

/// Build a guide whose `index.md` has `body` below a good title and opening
/// paragraph, beside a good page `other.md` it links to.
fn problems_with(body: &str) -> Vec<String> {
    let guide = TempGuide::new()
        .with(
            "index.md",
            &format!("# Home\n\nIntro. [Other](other.md)\n\n{body}\n"),
        )
        .with("other.md", "# Other\n\nText.\n\n## A part\n");
    refused(&guide)
}

/// The problems `guide` is refused for, having checked nothing was written.
fn refused(guide: &TempGuide) -> Vec<String> {
    let error = guide.build().expect_err("the guide should be refused");
    assert!(!guide.site_dir().exists(), "a refused guide wrote files");
    error.problems
}

#[test]
fn the_guide_the_other_tests_break_is_good() {
    let guide = TempGuide::new()
        .with("index.md", "# Home\n\nIntro. [Other](other.md#a-part)\n")
        .with("other.md", "# Other\n\nText.\n\n## A part\n");
    assert_eq!(guide.build().unwrap(), ["index.md", "other.md"]);
}

#[test]
fn a_page_index_does_not_link_is_refused() {
    let guide = TempGuide::new()
        .with("index.md", "# Home\n\nSee [other](other.md).\n")
        .with("other.md", "# Other\n\nSee [lost](lost.md).\n")
        .with("lost.md", "# Lost\n\nText.\n");
    assert_eq!(
        refused(&guide),
        ["lost.md: index.md does not link to this page"]
    );
}

#[test]
fn a_guide_without_an_index_is_refused() {
    let guide = TempGuide::new().with("other.md", "# Other\n\nText.\n");
    let problems = refused(&guide);
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].ends_with("there is no index.md"),
        "{problems:?}"
    );
}

#[test]
fn a_page_needs_exactly_one_h1() {
    let missing = TempGuide::new().with("index.md", "## Home\n\nText.\n");
    assert_eq!(
        refused(&missing),
        ["index.md: the page has no H1 (`# Title`)"]
    );
    assert_eq!(
        problems_with("# Again\n\nUnderlined\n==="),
        [
            "index.md:5: a page has one H1, its title; this is another: Again",
            "index.md:7: a page has one H1, its title; this is another: Underlined",
        ]
    );
    let empty = TempGuide::new().with("index.md", "#\n\nText.\n");
    assert_eq!(refused(&empty), ["index.md:1: the page's H1 is empty"]);
}

#[test]
fn a_hash_in_a_code_block_is_not_an_h1() {
    let guide = TempGuide::new().with("index.md", "# Home\n\nText.\n\n```sh\n# comment\n```\n");
    guide.build().unwrap();
}

#[test]
fn a_page_opens_with_its_title_and_a_paragraph() {
    for opening in [
        "Text.\n\n# Home\n",
        "---\n\n# Home\n\nText.\n",
        "> # Home\n\nText.\n",
    ] {
        let guide = TempGuide::new().with("index.md", opening);
        let problems = refused(&guide);
        assert!(
            problems[0].contains(":1: a page starts with its H1"),
            "{opening:?}: {problems:?}"
        );
    }
    for (opening, line) in [
        ("# Home\n\n- a list\n\nText.\n", 3),
        ("# Home\n\n## Part\n\nText.\n", 3),
        ("# Home\n\n---\n\nText.\n", 3),
        ("# Home\n", 1),
    ] {
        let guide = TempGuide::new().with("index.md", opening);
        assert_eq!(
            refused(&guide),
            [format!(
                "index.md:{line}: a paragraph describing the page must follow its H1"
            )],
            "{opening:?}"
        );
    }
}

#[test]
fn a_skipped_heading_level_is_refused() {
    assert_eq!(
        problems_with("### Deep"),
        ["index.md:5: this H3 follows an H1; heading levels go down one at a time: Deep"]
    );
    let guide = TempGuide::new().with("index.md", "# Home\n\nText.\n\n## A\n\n### B\n\n## C\n");
    guide.build().unwrap();
}

#[test]
fn headings_need_anchors_of_their_own() {
    // Case and punctuation do not tell two anchors apart.
    assert_eq!(
        problems_with("## Same\n\n## same!"),
        ["index.md:7: another heading of the page already has the anchor `#same`: same!"]
    );
    assert_eq!(
        problems_with("## !!!"),
        ["index.md:5: the heading has no letter or digit to make an anchor from: !!!"]
    );
}

#[test]
fn a_reference_link_without_a_definition_is_refused() {
    for (link, reference) in [
        ("[the page][gone]", "gone"),
        ("[gone][]", "gone"),
        ("![a picture][gone]", "gone"),
        ("- [the page][gone]", "gone"),
        ("| [the page][gone] |\n|---|", "gone"),
    ] {
        assert_eq!(
            problems_with(link),
            [format!(
                "index.md:5: the link reference `[{reference}]` has no definition"
            )],
            "{link}"
        );
    }
    // On its own, a word in brackets can be prose.
    let guide = TempGuide::new().with(
        "index.md",
        "# Home\n\nAn [aside], `a[b][c]` and [this][here].\n\n[here]: https://a.example\n",
    );
    guide.build().unwrap();
}

#[test]
fn a_code_block_names_a_known_language() {
    for (tag, line) in [
        ("", 5),
        ("ignore", 5),
        ("rs", 5),
        ("Rust", 5),
        ("no_run", 5),
    ] {
        let problems = problems_with(&format!("```{tag}\nfn main() {{}}\n```"));
        assert!(
            problems.len() == 1
                && problems[0]
                    .starts_with(&format!("index.md:{line}: a code block names its language")),
            "{tag:?}: {problems:?}"
        );
    }
    let problems = problems_with("    indented");
    assert!(
        problems[0].starts_with("index.md:5: an indented code block"),
        "{problems:?}"
    );
}

#[test]
fn a_code_block_takes_only_known_attributes() {
    for (tag, attribute) in [
        ("rust,ignore", "ignore"),
        ("rust,ignore-aarch64", "ignore-aarch64"),
        ("rust ignore", "ignore"),
        ("rust, ignore", "ignore"),
        ("rust,no_run,ignore", "ignore"),
        ("rust {.ignore}", "{.ignore}"),
        ("rust,", ""),
        ("rust,compile_fail", "compile_fail"),
        ("toml,rust", "rust"),
        ("sh,no_run", "no_run"),
    ] {
        let problems = problems_with(&format!("```{tag}\nx\n```"));
        assert!(
            problems.len() == 1 && problems[0].contains(&format!("does not take `{attribute}`")),
            "{tag:?}: {problems:?}"
        );
    }
    for tag in [
        "rust",
        "rust,no_run",
        "rust,no_run,ignore-wasm32",
        "rust,should_panic",
        "toml",
    ] {
        let guide = TempGuide::new().with(
            "index.md",
            &format!("# Home\n\nText.\n\n```{tag}\nx\n```\n"),
        );
        guide.build().unwrap_or_else(|e| panic!("{tag}: {e}"));
    }
}

#[test]
fn links_and_pictures_need_text() {
    for link in ["[](other.md)", "[ ](other.md)", "[](https://a.example)"] {
        let problems = problems_with(link);
        assert!(
            problems.len() == 1 && problems[0].contains("has no text"),
            "{link}: {problems:?}"
        );
    }
    let picture = |body: &str| {
        TempGuide::new()
            .with("index.md", &format!("# Home\n\nText.\n\n{body}\n"))
            .with("a.png", "picture")
    };
    let expected = "index.md:5: the picture `a.png` has no text saying what it shows";
    assert_eq!(refused(&picture("![](a.png)")), [expected]);
    assert_eq!(
        refused(&picture("[![](a.png)](https://a.example)")),
        [
            expected,
            "index.md:5: the link `https://a.example` has no text"
        ]
    );
    for body in ["[![A cat](a.png)](https://a.example)", "[`code`](a.png)"] {
        picture(body).build().unwrap();
    }
}

#[test]
fn a_web_or_mail_link_needs_an_address() {
    for link in [
        "https:index.md",
        "https:",
        "http:",
        "https://",
        "https:///path",
        "https://:80/",
        "https://?q",
        "https://user@/",
        "mailto:",
        "mailto:?subject=x",
        "mailto:someone",
        "mailto:@a.example",
        "mailto:a@",
    ] {
        assert_eq!(
            problems_with(&format!("[x]({link})")),
            [format!("index.md:5: the link `{link}` has no address")]
        );
    }
    let guide = TempGuide::new().with(
        "index.md",
        "# Home\n\n[a](https://a.example:80/b?c#d) [b](HTTP://localhost) [c](http://[::1]/) \
         [d](https://u@a.example) [e](mailto:a@b.example?subject=x)\n",
    );
    guide.build().unwrap();
}

#[test]
fn a_linked_file_name_must_suit_a_url() {
    for (link, name) in [
        ("<two words.txt>", "two words.txt"),
        ("a%b.txt", "a%b.txt"),
        ("a#b.txt", "a#b.txt"),
        ("a&b.txt", "a&b.txt"),
        ("größe.txt", "größe.txt"),
    ] {
        let guide = TempGuide::new()
            .with("index.md", &format!("# Home\n\n[x]({link})\n"))
            .with(name, "text");
        let problems = refused(&guide);
        assert!(
            problems.len() == 1 && problems[0].contains("name does not suit a URL"),
            "{name}: {problems:?}"
        );
    }
    TempGuide::new()
        .with("index.md", "# Home\n\n[x](Files_1/a-b.v2.txt)\n")
        .with("Files_1/a-b.v2.txt", "text")
        .build()
        .unwrap();
}

#[test]
fn a_link_to_a_missing_page_is_refused() {
    let expected = |link: &str| {
        [format!(
            "index.md:5: the link `{link}` points to a page that does not exist"
        )]
    };
    assert_eq!(problems_with("[x](gone.md)"), expected("gone.md"));
    // Names count exactly, though the disk may ignore case.
    assert_eq!(problems_with("[x](Other.md)"), expected("Other.md"));
    assert_eq!(problems_with("[x](../other.md)"), expected("../other.md"));
    assert_eq!(problems_with("[x][r]\n\n[r]: gone.md"), expected("gone.md"));
}

#[test]
fn a_fragment_must_be_a_heading_of_the_page_it_points_into() {
    assert_eq!(
        problems_with("[x](other.md#gone)"),
        ["index.md:5: the link `other.md#gone` points to a heading `#gone` that other.md does not have"]
    );
    assert_eq!(
        problems_with("[x](#a-part)"),
        ["index.md:5: the link `#a-part` points to a heading `#a-part` that index.md does not have"]
    );
}

#[test]
fn a_relative_link_must_be_a_file_of_the_guide() {
    for link in [
        "gone.png",
        "../README",
        "/agg-gui/",
        "//example.com/x",
        "other",
        "other.md?x=1",
    ] {
        assert_eq!(
            problems_with(&format!("[x]({link})")),
            [format!(
                "index.md:5: the link `{link}` is not a page or a file of the guide folder"
            )]
        );
    }
    let problems = problems_with("![x](gone.png)");
    assert!(problems[0].contains("`gone.png`"), "{problems:?}");
    let problems = problems_with("![x](other.md)");
    assert!(
        problems[0].contains("shows a page as a picture"),
        "{problems:?}"
    );
}

#[test]
fn a_linked_file_cannot_replace_a_generated_one() {
    for name in ["other.html", "manifest.json", "guide.css"] {
        let guide = TempGuide::new()
            .with("index.md", &format!("# Home\n\n[x]({name})\n"))
            .with(name, "mine");
        let problems = refused(&guide);
        assert!(problems[0].contains(name), "{problems:?}");
    }
}

#[test]
fn raw_html_is_refused() {
    assert_eq!(
        problems_with("Some <b>bold</b>"),
        [
            "index.md:5: raw HTML is not allowed in the guide: <b>",
            "index.md:5: raw HTML is not allowed in the guide: </b>",
        ]
    );
    for html in ["<script>alert(1)</script>", "<!-- a comment -->"] {
        let problems = problems_with(html);
        assert!(problems[0].contains("raw HTML"), "{problems:?}");
    }
}

#[test]
fn only_web_and_mail_links_are_allowed() {
    for (link, scheme) in [
        ("javascript:alert(1)", "javascript"),
        ("JavaScript:alert(1)", "JavaScript"),
        ("data:text/html,x", "data"),
        ("file:///etc/hosts", "file"),
        ("java&#10;script:x", "java\nscript"),
    ] {
        let problems = problems_with(&format!("[x]({link})"));
        assert!(
            problems[0].contains(&format!("uses the scheme `{scheme}`")),
            "{problems:?}"
        );
    }
    let problems = problems_with("![x](data:image/png;base64,AA)");
    assert!(problems[0].contains("scheme `data`"), "{problems:?}");

    let guide = TempGuide::new().with(
        "index.md",
        "# Home\n\n[a](https://a.example) [b](http://b.example) [c](mailto:c@d.example) \
         <e@f.example>\n",
    );
    guide.build().unwrap();
}

#[test]
fn a_page_name_must_suit_a_url_and_sit_in_the_folder_itself() {
    for name in ["Two Words.md", "part/page.md", "page.markdown", "a&b.md"] {
        let guide = TempGuide::new()
            .with("index.md", "# Home\n\nText.\n")
            .with(name, "# Page\n\nText.\n");
        let problems = refused(&guide);
        assert!(problems[0].starts_with(name), "{problems:?}");
    }
}

#[test]
fn every_problem_is_reported_at_once() {
    assert_eq!(problems_with("[x](gone.md)\n[y](gone.png)").len(), 2);
}

#[test]
fn a_missing_title_does_not_hide_other_problems() {
    let guide = TempGuide::new().with("index.md", "## Home\n\n<b>x</b>\n");
    let problems = refused(&guide);
    assert!(
        problems.iter().any(|p| p.contains("no H1"))
            && problems.iter().any(|p| p.contains("raw HTML")),
        "{problems:?}"
    );
}
