//! Real-time crates (B1): no locks, blocking, I/O, threads or printing
//! anywhere in their library code, so none can reach `process`. Allocation
//! is allowed outside `process` and caught inside it by the heap guard.
//! Comments, strings and `#[cfg(test)]` items are not code here.

use crate::{Result, root};
use std::path::Path;

/// Crates whose code runs on the audio thread.
const CRATES: &[&str] = &[
    "confu-sdk",
    "confu-dsp",
    "confu-rt",
    "confu-modules",
    "confu-engine",
];

/// Paths that block, lock, do I/O or print. Matched on token boundaries.
const BANNED: &[&str] = &[
    "Mutex",
    "RwLock",
    "Condvar",
    "Barrier",
    "OnceLock",
    "LazyLock",
    "try_lock",
    "std::fs",
    "std::io",
    "std::net",
    "std::process",
    "std::env",
    "thread::spawn",
    "thread::sleep",
    "thread::park",
    "yield_now",
    "println!",
    "print!",
    "eprintln!",
    "eprint!",
    "dbg!",
];

pub fn check() -> Result {
    let mut problems = Vec::new();
    for name in CRATES {
        let src = root().join("crates").join(name).join("src");
        visit(&src, &mut |path, text| {
            for (line, token) in violations(text) {
                let shown = path.strip_prefix(root()).unwrap_or(path);
                problems.push(format!("{}:{line}: {token}", shown.display()));
            }
        })?;
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "blocking, I/O or printing in real-time crates (B1):\n{}",
            problems.join("\n")
        ))
    }
}

fn visit(dir: &Path, f: &mut impl FnMut(&Path, &str)) -> Result {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            visit(&path, f)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            f(&path, &text);
        }
    }
    Ok(())
}

/// `(line, token)` for each banned token in the code of `text`.
fn violations(text: &str) -> Vec<(usize, &'static str)> {
    let code = without_tests(&code_only(text));
    let mut out = Vec::new();
    for (i, line) in code.lines().enumerate() {
        if let Some(token) = BANNED.iter().find(|t| contains_token(line, t)) {
            out.push((i + 1, *token));
        }
    }
    out
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `token` in `line`, not inside a longer identifier.
fn contains_token(line: &str, token: &str) -> bool {
    line.match_indices(token).any(|(at, _)| {
        let before = line[..at].chars().next_back();
        let after = line[at + token.len()..].chars().next();
        let glued_before = before.is_some_and(is_ident);
        let glued_after = token.ends_with(is_ident) && after.is_some_and(is_ident);
        !(glued_before || glued_after)
    })
}

/// `text` with comments and the contents of string and char literals
/// blanked; every char keeps its place, so lines and columns do.
pub(crate) fn code_only(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let blank = |out: &mut String, c: char| out.push(if c == '\n' { '\n' } else { ' ' });
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let prev = i.checked_sub(1).map(|p| chars[p]);
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                out.push(' ');
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    blank(&mut out, chars[i]);
                    i += 1;
                }
            }
        } else if c == 'r'
            && !prev.is_some_and(|p| is_ident(p) && p != 'b')
            && matches!(next, Some('"' | '#'))
        {
            // A raw string: r"..." or r#"..."#, any number of hashes.
            let hashes = chars[i + 1..].iter().take_while(|&&h| h == '#').count();
            if chars.get(i + 1 + hashes) != Some(&'"') {
                out.push(c);
                i += 1;
                continue;
            }
            out.push('r');
            out.extend(&chars[i + 1..i + 2 + hashes]);
            i += 2 + hashes;
            while i < chars.len() {
                let closes = chars[i] == '"'
                    && chars[i + 1..]
                        .iter()
                        .take(hashes)
                        .filter(|&&h| h == '#')
                        .count()
                        == hashes;
                if closes {
                    out.extend(&chars[i..i + 1 + hashes]);
                    i += 1 + hashes;
                    break;
                }
                blank(&mut out, chars[i]);
                i += 1;
            }
        } else if c == '"' {
            out.push('"');
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    blank(&mut out, chars[i]);
                    i += 1;
                }
                if i < chars.len() {
                    blank(&mut out, chars[i]);
                    i += 1;
                }
            }
            if i < chars.len() {
                out.push('"');
                i += 1;
            }
        } else if c == '\'' && (next == Some('\\') || chars.get(i + 2) == Some(&'\'')) {
            // A char literal ('x', '\n', '\u{..}'); a lifetime has no closing quote.
            out.push('\'');
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                if chars[i] == '\\' {
                    out.push(' ');
                    i += 1;
                }
                out.push(' ');
                i += 1;
            }
            out.push('\'');
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// `code` with every test-only item blanked (`#[cfg(test)]`, or `test`
/// inside `cfg(all(..))`): up to its `;` or through its braces. A file that
/// opens with `#![cfg(test)]` is a test module: all of it is blanked.
pub(crate) fn without_tests(code: &str) -> String {
    const ATTR: &str = "#[cfg(";
    if code.trim_start().starts_with("#![cfg(test)]") {
        return code
            .chars()
            .map(|c| if c == '\n' { c } else { ' ' })
            .collect();
    }
    let mut out: Vec<char> = code.chars().collect();
    let text: Vec<char> = out.clone();
    let mut from = 0;
    while let Some(at) = find(&text, ATTR, from) {
        let start = at + ATTR.chars().count();
        let Some(close) = (start..text.len()).find(|&i| text[i] == ']') else {
            break;
        };
        let cfg: String = text[start..close]
            .iter()
            .filter(|c| !c.is_whitespace())
            .collect();
        let test_only = cfg == "test)" || (cfg.starts_with("all(") && contains_token(&cfg, "test"));
        if !test_only {
            from = close;
            continue;
        }
        let mut i = close + 1;
        let mut depth = 0i32;
        while i < text.len() {
            match text[i] {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                ';' if depth == 0 => break,
                '{' if depth == 0 => {
                    let mut braces = 0;
                    while i < text.len() {
                        match text[i] {
                            '{' => braces += 1,
                            '}' => {
                                braces -= 1;
                                if braces == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        i += 1;
                    }
                    break;
                }
                _ => {}
            }
            i += 1;
        }
        let end = i.min(text.len() - 1);
        for c in &mut out[at..=end] {
            if *c != '\n' {
                *c = ' ';
            }
        }
        from = end + 1;
    }
    out.into_iter().collect()
}

fn find(text: &[char], pattern: &str, from: usize) -> Option<usize> {
    let p: Vec<char> = pattern.chars().collect();
    (from..text.len().saturating_sub(p.len() - 1)).find(|&i| text[i..i + p.len()] == p[..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_strings_and_tests_are_not_code() {
        let text = r##"
// a Mutex in a comment
/* and /* nested */ std::fs here */
const A: &str = "println!(\"Mutex\")";
const B: &str = r#"std::io " Mutex"#;
const C: char = '"';
fn f<'a>(x: &'a str) -> &'a str { x }
#[cfg(test)]
mod tests {
    fn g() { println!("{}", '{'); }
}
#[cfg(test)]
use std::sync::Mutex;
#[cfg(all(test, not(loom)))]
mod more { fn h() { std::thread::spawn(|| {}); } }
"##;
        assert_eq!(violations(text), vec![]);
        let blanked = without_tests(&code_only(text));
        assert_eq!(blanked.chars().count(), text.chars().count());
        let line = |n: usize| blanked.lines().nth(n).unwrap().to_string();
        assert_eq!(line(1).trim(), "");
        assert_eq!(line(3), format!("const A: &str = \"{}\";", " ".repeat(19)));
        assert_eq!(
            line(4),
            format!("const B: &str = r#\"{}\"#;", " ".repeat(15))
        );
        assert_eq!(line(5), "const C: char = ' ';");
    }

    #[test]
    fn code_is_checked_on_token_boundaries() {
        let text = "use std::sync::Mutex;\nfn f() { eprintln!(\"x\"); }\nstruct NoMutexHere;\nfn try_locked() {}\n";
        assert_eq!(violations(text), vec![(1, "Mutex"), (2, "eprintln!")]);
    }

    #[test]
    fn a_test_module_file_is_not_code() {
        let text = "//! Tests.\n#![cfg(test)]\nuse std::sync::Mutex;\n";
        assert_eq!(violations(text), vec![]);
        assert_eq!(
            violations("use std::sync::Mutex;\n#![cfg(test)]\n"),
            vec![(1, "Mutex")]
        );
    }

    #[test]
    fn code_after_a_test_item_is_still_checked() {
        let text = "#[cfg(test)]\nconst X: [u8; 2] = [1, 2];\nfn f() { std::thread::sleep(d); }\n\
                    #[cfg(any(test, loom))]\nfn g() { dbg!(1); }\n";
        assert_eq!(violations(text), vec![(3, "thread::sleep"), (5, "dbg!")]);
    }
}
