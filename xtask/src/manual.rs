//! The manual's format (docs/ARCHITECTURE.md, D7): three Markdown files, two
//! readings. In a section the text before `<!-- more -->` is in Short and
//! Full; the rest is Full only. The interface's strings table links into it
//! as short text does.

use crate::{Result, root};
use std::collections::BTreeMap;

const MORE: &str = "<!-- more -->";
/// The manual's files in reading order.
const FILES: [&str; 3] = [
    "docs/MANUAL.md",
    "docs/MANUAL-INSTRUMENTS.md",
    "docs/MANUAL-REFERENCE.md",
];
/// The table's files.
const STRINGS: [&str; 2] = [
    "crates/confu-widgets/src/strings/words/device.rs",
    "crates/confu-widgets/src/strings/words.rs",
];

pub fn check() -> Result {
    let files = load()?;
    let manual = files.concat();
    for (name, problems) in [
        (FILES[0], problems(&manual)),
        ("docs", astray(&files)),
        (STRINGS[0], table_problems(&manual, &text(STRINGS[0])?)),
        (STRINGS[1], table_problems(&manual, &text(STRINGS[1])?)),
    ] {
        if !problems.is_empty() {
            return Err(format!("{name}:\n{}", problems.join("\n")));
        }
    }
    Ok(())
}

fn text(file: &str) -> Result<String> {
    std::fs::read_to_string(root().join(file)).map_err(|e| format!("{file}: {e}"))
}

fn load() -> Result<Vec<String>> {
    FILES.iter().map(|file| text(file)).collect()
}

/// Links in `files`, one text for each of FILES, that name another file
/// than the one with the section: they would open nothing on GitHub.
fn astray(files: &[String]) -> Vec<String> {
    let slugs = files.iter().map(|text| read(text).1).collect::<Vec<_>>();
    let mut out = Vec::new();
    for (i, text) in files.iter().enumerate() {
        for (n, line) in text.lines().enumerate() {
            for target in links(line) {
                let (file, slug) = target.split_once('#').unwrap_or((target, ""));
                let here = match file {
                    "" => Some(i),
                    _ => FILES
                        .iter()
                        .position(|f| f.strip_prefix("docs/") == Some(file)),
                };
                if !here.is_some_and(|at| slugs[at].contains_key(slug)) {
                    out.push(format!("{}:{}: {target} is not there", FILES[i], n + 1));
                }
            }
        }
    }
    out
}

/// Everything wrong with the links in the strings table, whose rows run
/// from its `strings! {` line to the next closing brace at the margin.
/// Each is short text: it may link only to a section Short shows.
fn table_problems(manual: &str, table: &str) -> Vec<String> {
    let (_, visible) = read(manual);
    let mut lines = table.lines().enumerate();
    if !lines.any(|(_, l)| l == "strings! {") {
        return vec!["no strings! table".to_owned()];
    }
    let mut out = Vec::new();
    for (i, line) in lines.take_while(|(_, l)| *l != "}") {
        let n = i + 1;
        if line.contains('`') {
            out.push(format!("{n}: no code spans in the strings"));
        }
        for target in links(line) {
            match target.strip_prefix('#').map(|t| visible.get(t)) {
                None => out.push(format!("{n}: links go to the manual: {target}")),
                Some(None) => out.push(format!("{n}: no manual section {target}")),
                Some(Some(false)) => {
                    out.push(format!("{n}: {target} is Full only; tips link to Short"));
                }
                Some(Some(true)) => {}
            }
        }
    }
    out
}

/// The targets of the Markdown links in `line`.
fn links(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        out.push(&rest[..rest.find(')').unwrap_or(rest.len())]);
    }
    out
}

struct Section {
    level: usize,
    slug: String,
    line: usize,
    markers: usize,
    /// Text before the marker (the intro counts as short).
    short: bool,
    /// (line, target, in short text)
    links: Vec<(usize, String, bool)>,
}

/// Everything wrong with `text`, one message per problem.
fn problems(text: &str) -> Vec<String> {
    read(text).0
}

/// The problems in `text`, and whether each section's slug shows in Short.
fn read(text: &str) -> (Vec<String>, BTreeMap<String, bool>) {
    let mut out = Vec::new();
    let mut sections = vec![Section {
        level: 1,
        slug: String::new(),
        line: 0,
        markers: 0,
        short: true,
        links: Vec::new(),
    }];
    let mut titles = 0;
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.trim();
        if raw.contains('`') {
            out.push(format!("{n}: no code spans in the manual"));
        }
        let hashes = line.bytes().take_while(|&b| b == b'#').count();
        if hashes > 0 && line[hashes..].starts_with(' ') {
            match hashes {
                1 => titles += 1,
                2 | 3 => {}
                _ => out.push(format!("{n}: only #, ## and ### headings")),
            }
            sections.push(Section {
                level: hashes,
                slug: slug(&line[hashes + 1..]),
                line: n,
                markers: 0,
                short: false,
                links: Vec::new(),
            });
            continue;
        }
        let s = sections.last_mut().expect("the intro is always there");
        if line == MORE {
            s.markers += 1;
            if s.level == 1 {
                out.push(format!("{n}: the introduction is in both readings"));
            }
            continue;
        }
        let in_short = s.markers == 0;
        if in_short && !line.is_empty() && s.level > 1 {
            s.short = true;
        }
        for target in links(raw) {
            let section = FILES
                .iter()
                .find_map(|file| target.strip_prefix(file.strip_prefix("docs/")?))
                .unwrap_or(target);
            match section.strip_prefix('#') {
                Some(t) => s.links.push((n, t.to_owned(), in_short)),
                None => out.push(format!("{n}: links stay inside the manual: {target}")),
            }
        }
    }
    if titles != 1 {
        out.push(format!("one # title, found {titles}"));
    }

    // A heading shows in Short when it, or a child section, has short text.
    let mut visible = BTreeMap::new();
    for (i, s) in sections.iter().enumerate().skip(1) {
        if s.markers > 1 {
            out.push(format!("{}: one {MORE} per section", s.line));
        }
        let children = sections[i + 1..].iter().take_while(|c| c.level > s.level);
        let shown = s.short || children.into_iter().any(|c| c.short);
        if visible.insert(s.slug.clone(), shown).is_some() {
            out.push(format!("{}: heading slug {} is taken", s.line, s.slug));
        }
    }
    for s in &sections {
        for (n, target, in_short) in &s.links {
            match visible.get(target.as_str()) {
                None => out.push(format!("{n}: no section #{target}")),
                Some(false) if *in_short => {
                    out.push(format!(
                        "{n}: short text links to #{target}, which is Full only"
                    ));
                }
                Some(_) => {}
            }
        }
    }
    (out, visible)
}

/// A heading's anchor, as GitHub makes it: lower case, punctuation dropped,
/// spaces as hyphens.
fn slug(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> String {
        let p = problems(text);
        assert_eq!(p.len(), 1, "{p:?}");
        p[0].clone()
    }

    #[test]
    fn slugs_follow_github() {
        assert_eq!(slug("Touch, mouse and keys"), "touch-mouse-and-keys");
        assert_eq!(slug("I want to"), "i-want-to");
        assert_eq!(
            slug("Under the lid: the circuits"),
            "under-the-lid-the-circuits"
        );
        assert_eq!(slug("Chance and conditions"), "chance-and-conditions");
    }

    #[test]
    fn the_manual_is_sound() {
        let files = load().unwrap();
        assert_eq!(problems(&files.concat()), Vec::<String>::new());
        assert_eq!(astray(&files), Vec::<String>::new());
        for (name, text) in FILES.iter().zip(&files) {
            assert!(text.len() < 40 * 1024, "{name}: {} bytes", text.len());
        }
    }

    #[test]
    fn a_link_names_the_file_with_its_section() {
        let files =
            |a: &str| [a, "## B\nx\n", "## C\n[b](MANUAL-INSTRUMENTS.md#b)\n"].map(String::from);
        let found = |a| astray(&files(a));
        assert!(found("# T\n## A\n[a](#a) [c](MANUAL-REFERENCE.md#c)\n").is_empty());
        assert_eq!(
            found("# T\n[b](#b)\n"),
            ["docs/MANUAL.md:2: #b is not there"]
        );
        assert_eq!(found("# T\n[b](MANUAL-REFERENCE.md#b)\n").len(), 1);
    }

    #[test]
    fn pattern_d7_the_strings_link_to_short_sections() {
        let manual = load().unwrap().concat();
        for file in STRINGS {
            let table = text(file).unwrap();
            assert_eq!(table_problems(&manual, &table), Vec::<String>::new());
        }
        let manual = "# T\n## A\nshort\n## B\n<!-- more -->\nfull\n";
        let table = |row: &str| format!("x\nstrings! {{\n{row}\n}}\n[c](#none)\n");
        assert!(table_problems(manual, &table("X: \"[a](#a)\";")).is_empty());
        let one = |row: &str| table_problems(manual, &table(row)).join("\n");
        assert_eq!(
            one("X: \"[b](#b)\";"),
            "3: #b is Full only; tips link to Short"
        );
        assert_eq!(one("X: \"[c](#c)\";"), "3: no manual section #c");
        assert_eq!(
            one("X: \"[d](https://e)\";"),
            "3: links go to the manual: https://e"
        );
        assert_eq!(one("X: \"`e`\";"), "3: no code spans in the strings");
    }

    #[test]
    fn a_parent_shows_in_short_through_its_child() {
        let text = "# T\n[a](#b)\n## B\n<!-- more -->\nx\n### C\nshort\n";
        assert!(problems(text).is_empty());
    }

    #[test]
    fn short_text_cannot_link_to_full_only() {
        let text =
            "# T\n## A\nsee [b](#b)\n<!-- more -->\n[b](#b) is fine here\n## B\n<!-- more -->\nx\n";
        assert!(one(text).starts_with("3: short text links to #b"));
    }

    #[test]
    fn broken_links_duplicates_and_markers_are_caught() {
        assert!(one("# T\n## A\n[x](#nowhere)\n").contains("no section #nowhere"));
        assert!(one("# T\n## A\n## A\n").contains("slug a is taken"));
        assert!(
            one("# T\n## A\nx\n<!-- more -->\ny\n<!-- more -->\n").contains("one <!-- more -->")
        );
        assert!(one("# T\n## A\n[x](https://example.org)\n").contains("inside the manual"));
        assert!(one("# T\n## A\nuse `code`\n").contains("no code spans"));
        assert!(one("# T\n<!-- more -->\n").contains("introduction"));
        assert!(one("# T\n#### Deep\n").contains("only #, ## and ###"));
    }
}
