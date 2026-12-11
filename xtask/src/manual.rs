//! The manual's format (docs/ARCHITECTURE.md, D7): one Markdown file, two
//! readings. In a section the text before `<!-- more -->` is in Short and
//! Full; the rest is Full only.

use crate::{Result, root};
use std::collections::BTreeMap;

const MORE: &str = "<!-- more -->";

pub fn check() -> Result {
    let path = root().join("docs/MANUAL.md");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let problems = problems(&text);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("docs/MANUAL.md:\n{}", problems.join("\n")))
    }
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
        let mut rest = raw;
        while let Some(at) = rest.find("](") {
            rest = &rest[at + 2..];
            let target = &rest[..rest.find(')').unwrap_or(rest.len())];
            match target.strip_prefix('#') {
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
        if visible.insert(s.slug.as_str(), shown).is_some() {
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
    out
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
        let text = include_str!("../../docs/MANUAL.md");
        assert_eq!(problems(text), Vec::<String>::new());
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
