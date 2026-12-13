//! `cargo xtask web`: builds the engine and the interface for the browser,
//! audits the modules, assembles the site and runs the host's tests.

use crate::{Result, output, root, run};
use std::path::{Path, PathBuf};

/// A module the site serves: import-free, so its caller instantiates it
/// with `{}`, and exporting exactly what that caller uses.
struct Wasm {
    package: &'static str,
    caller: &'static str,
    /// What the caller calls, plus the memory it reads.
    exports: &'static [&'static str],
    /// Its recorded size: growth is a download every visitor pays for, so
    /// it is recorded on purpose (`--record`).
    size: &'static str,
}

impl Wasm {
    fn file(&self) -> String {
        format!("{}.wasm", self.package.replace('-', "_"))
    }
}

const ENGINE: Wasm = Wasm {
    package: "confu-web",
    caller: "the worklet",
    exports: ENGINE_EXPORTS,
    size: "crates/confu-web/wasm-size.txt",
};

const INTERFACE: Wasm = Wasm {
    package: "confu-app",
    caller: "the page",
    exports: &[
        "memory",
        "ui_create",
        "ui_input",
        "ui_open",
        "ui_theme",
        "ui_settings",
        "ui_frame",
        "ui_output",
        "ui_resync",
        "ui_patch",
    ],
    size: "crates/confu-app/wasm-size.txt",
};

const MODULES: [&Wasm; 2] = [&ENGINE, &INTERFACE];

const ENGINE_EXPORTS: &[&str] = &[
    "memory",
    "confu_create",
    "confu_destroy",
    "confu_hello",
    "confu_input",
    "confu_load",
    "confu_stage",
    "confu_error",
    "confu_apply",
    "confu_process",
    "confu_output",
    "confu_timed",
    "confu_callback",
    "confu_underrun",
    "confu_load_bins",
    "confu_status",
];

/// Exports the linker adds on its own; harmless, and nothing calls them.
const LINKER_EXPORTS: &[&str] = &["__data_end", "__heap_base"];

/// A module may grow this much over its recorded size before the build
/// fails.
const SIZE_GROWTH: f64 = 0.05;

pub fn cli(args: &[&str]) -> Result {
    match args {
        [] => build(false).map(drop),
        ["--record"] => build(true).map(drop),
        ["test"] => test(None),
        ["test", row] => test(Some(row)),
        ["browser"] => browser(),
        _ => Err("usage: cargo xtask web [--record | test [<row id>] | browser]".into()),
    }
}

/// Builds and audits the modules, assembles `target/site/next`, and
/// returns the site's directory.
fn build(record: bool) -> Result<PathBuf> {
    let root = root();
    let mut args = vec!["build", "--locked"];
    for m in MODULES {
        args.extend(["-p", m.package]);
    }
    args.extend(["--target", "wasm32-unknown-unknown", "--profile", "web"]);
    run(&root, "cargo", &args)?;
    let site = root.join("target/site/next");
    std::fs::create_dir_all(&site).map_err(|e| format!("{}: {e}", site.display()))?;
    for m in MODULES {
        let wasm = root
            .join("target/wasm32-unknown-unknown/web")
            .join(m.file());
        let bytes = std::fs::read(&wasm).map_err(|e| format!("{}: {e}", wasm.display()))?;
        audit(m, &bytes)?;
        size(&root, m, bytes.len(), record)?;
        copy(&wasm, &site.join(m.file()))?;
        println!("web: {} is {} bytes", m.file(), bytes.len());
    }
    for file in [
        "index.html",
        "host.js",
        "life.js",
        "midi.js",
        "output.js",
        "worklet.js",
        "ui.js",
        "stopwatch.js",
    ] {
        copy(
            &root.join("crates/confu-web/js").join(file),
            &site.join(file),
        )?;
    }
    let song = site.join("song.json");
    write(&song, &output(&root, "cargo", &cli_args(&["song"]))?)?;
    let song = song.to_string_lossy().into_owned();
    let patch = output(&root, "cargo", &cli_args(&["compile", &song]))?;
    write(&site.join("patch.json"), &patch)?;
    println!("web: site at {}", site.display());
    Ok(site)
}

/// Runs the host's tests on the built module, against a native render of
/// the same patch: all of them, or those named by a ledger row (`<id>: …`),
/// of which there must be one at least.
fn test(row: Option<&str>) -> Result {
    let root = root();
    let site = build(false)?;
    let patch = site.join("patch.json").to_string_lossy().into_owned();
    let native = site.join("native.wav").to_string_lossy().into_owned();
    run(
        &root,
        "cargo",
        // Two bars: a shorter excerpt of a bass-heavy song averages off zero.
        &cli_args(&["render", &patch, "--seconds", "4", "--out", &native]),
    )?;
    // The heaviest demo, for the memory budget (F4).
    let stress = root.join("examples/gb1-stress.confu-song.json");
    let stress = output(
        &root,
        "cargo",
        &cli_args(&["compile", &stress.to_string_lossy()]),
    )?;
    write(&site.join("stress.json"), &stress)?;
    let tests = root.join("crates/confu-web/js/test");
    let mut files: Vec<String> = std::fs::read_dir(&tests)
        .map_err(|e| format!("{}: {e}", tests.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.to_string_lossy().ends_with(".test.js"))
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    files.sort();
    // The summary goes to a file as TAP, the progress to the terminal.
    // One file at a time: the budgets time the engine on this machine.
    let tap = site.join("test.tap");
    let mut args = vec![
        "--test".to_owned(),
        "--test-concurrency=1".to_owned(),
        "--test-reporter=spec".to_owned(),
        "--test-reporter-destination=stdout".to_owned(),
        "--test-reporter=tap".to_owned(),
        format!("--test-reporter-destination={}", tap.display()),
    ];
    if let Some(row) = row {
        args.push(format!("--test-name-pattern=^{}:", escape(row)));
    }
    args.extend(files);
    let status = std::process::Command::new("node")
        .args(&args)
        .env("CONFU_SITE", &site)
        .current_dir(&root)
        .status()
        .map_err(|e| format!("node: {e}"))?;
    if !status.success() {
        return Err("the host's tests failed".into());
    }
    let Some(row) = row else { return Ok(()) };
    let summary = std::fs::read_to_string(&tap).map_err(|e| format!("{}: {e}", tap.display()))?;
    if passed(&summary, row) == 0 {
        return Err(format!("no host test is named by `{row}`"));
    }
    Ok(())
}

/// Drives the built site through its journeys in the real browser that
/// `CONFU_BROWSER` names (`crates/confu-web/js/test/browser.js`).
fn browser() -> Result {
    let root = root();
    if std::env::var_os("CONFU_BROWSER").is_none() {
        return Err("set CONFU_BROWSER to a browser that speaks the debugging protocol".into());
    }
    let site = build(false)?;
    let status = std::process::Command::new("node")
        .arg(root.join("crates/confu-web/js/test/browser.js"))
        .env("CONFU_SITE", &site)
        .current_dir(&root)
        .status()
        .map_err(|e| format!("node: {e}"))?;
    if !status.success() {
        return Err("a browser journey failed".into());
    }
    Ok(())
}

/// The passing tests in a TAP report named `<row>: …`. A file whose tests
/// all fall outside the name filter passes as a test of its own, so the
/// summary's count would not do.
fn passed(tap: &str, row: &str) -> usize {
    tap.lines()
        .filter_map(|line| line.trim_start().strip_prefix("ok "))
        .filter_map(|rest| rest.split_once(" - "))
        .filter(|(n, name)| {
            n.bytes().all(|b| b.is_ascii_digit())
                && name.strip_prefix(row).is_some_and(|r| r.starts_with(':'))
        })
        .count()
}

/// `text` as a regular expression that matches only itself.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\^$.|?*+()[]{}/".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn cli_args<'a>(rest: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "run",
        "--quiet",
        "--locked",
        "--release",
        "-p",
        "confu-cli",
        "--",
    ];
    args.extend(rest);
    args
}

fn copy(from: &Path, to: &Path) -> Result {
    std::fs::copy(from, to)
        .map(drop)
        .map_err(|e| format!("{} → {}: {e}", from.display(), to.display()))
}

fn write(path: &Path, bytes: &[u8]) -> Result {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Fails when `m` grew past its record by more than [`SIZE_GROWTH`];
/// `record` writes the size instead.
fn size(root: &Path, m: &Wasm, len: usize, record: bool) -> Result {
    let path = root.join(m.size);
    if record {
        return write(&path, format!("{len}\n").as_bytes());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("{}: {e} (run `cargo xtask web --record`)", m.size))?;
    let recorded: usize = text
        .trim()
        .parse()
        .map_err(|e| format!("{}: {e}", m.size))?;
    if len as f64 > recorded as f64 * (1.0 + SIZE_GROWTH) {
        return Err(format!(
            "{} is {len} bytes, {:.1}% over the recorded {recorded}: \
             shrink it, or record the growth with `cargo xtask web --record`",
            m.file(),
            (len as f64 / recorded as f64 - 1.0) * 100.0
        ));
    }
    Ok(())
}

/// Fails unless `m` imports nothing and exports exactly what its caller
/// calls.
fn audit(m: &Wasm, bytes: &[u8]) -> Result {
    let module = Module::parse(bytes)?;
    if module.imports > 0 {
        return Err(format!(
            "{} imports {} items; {} instantiates it with nothing",
            m.file(),
            module.imports,
            m.caller
        ));
    }
    let missing: Vec<_> = m
        .exports
        .iter()
        .filter(|name| !module.exports.iter().any(|e| e == *name))
        .collect();
    let extra: Vec<_> = module
        .exports
        .iter()
        .filter(|e| !m.exports.contains(&e.as_str()) && !LINKER_EXPORTS.contains(&e.as_str()))
        .collect();
    if !missing.is_empty() || !extra.is_empty() {
        return Err(format!(
            "{} exports differ from {}'s calls: missing {missing:?}, unexpected {extra:?}",
            m.file(),
            m.caller
        ));
    }
    Ok(())
}

/// The parts of a WebAssembly binary the audit reads.
#[derive(Debug, PartialEq)]
struct Module {
    imports: u32,
    exports: Vec<String>,
}

const IMPORT_SECTION: u8 = 2;
const EXPORT_SECTION: u8 = 7;

impl Module {
    fn parse(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(4)? != b"\0asm" {
            return Err("not a WebAssembly module".into());
        }
        if r.take(4)? != [1, 0, 0, 0] {
            return Err("not a version 1 WebAssembly module".into());
        }
        let mut module = Module {
            imports: 0,
            exports: Vec::new(),
        };
        while r.at < bytes.len() {
            let id = r.byte()?;
            let len = r.leb()? as usize;
            let mut section = Reader {
                bytes: r.take(len)?,
                at: 0,
            };
            match id {
                IMPORT_SECTION => module.imports = section.leb()?,
                EXPORT_SECTION => {
                    for _ in 0..section.leb()? {
                        let len = section.leb()? as usize;
                        let name = String::from_utf8(section.take(len)?.to_vec())
                            .map_err(|_| "an export name is not UTF-8".to_owned())?;
                        section.byte()?; // kind
                        section.leb()?; // index
                        module.exports.push(name);
                    }
                }
                _ => {}
            }
        }
        Ok(module)
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .ok_or("the module ends inside a section")?;
        let part = &self.bytes[self.at..end];
        self.at = end;
        Ok(part)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    /// An unsigned LEB128 `u32`.
    fn leb(&mut self) -> Result<u32> {
        let mut value = 0_u32;
        for shift in (0..35).step_by(7) {
            let byte = self.byte()?;
            let bits = u32::from(byte & 0x7f);
            if shift == 28 && bits > 0x0f {
                return Err("a LEB128 number overflows 32 bits".into());
            }
            value |= bits << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("a LEB128 number runs past 5 bytes".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: [u8; 8] = [0, b'a', b's', b'm', 1, 0, 0, 0];

    fn section(id: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![id];
        let mut len = body.len();
        loop {
            let byte = (len & 0x7f) as u8;
            len >>= 7;
            if len == 0 {
                out.push(byte);
                break;
            }
            out.push(byte | 0x80);
        }
        out.extend(body);
        out
    }

    fn exports(names: &[&str]) -> Vec<u8> {
        let mut body = vec![names.len() as u8];
        for name in names {
            body.push(name.len() as u8);
            body.extend(name.as_bytes());
            body.extend([0, 0]);
        }
        section(EXPORT_SECTION, &body)
    }

    fn module(sections: &[Vec<u8>]) -> Vec<u8> {
        let mut out = HEADER.to_vec();
        for s in sections {
            out.extend(s);
        }
        out
    }

    #[test]
    fn the_audit_passes_the_worklets_exports_and_the_linkers() {
        let mut names = ENGINE_EXPORTS.to_vec();
        names.extend(LINKER_EXPORTS);
        // A custom section the parser skips.
        let bytes = module(&[section(0, b"\x04name"), exports(&names)]);
        assert_eq!(audit(&ENGINE, &bytes), Ok(()));
    }

    #[test]
    fn the_audit_refuses_an_import_a_missing_export_or_a_stray_one() {
        let imports = section(IMPORT_SECTION, &[1, 3, b'e', b'n', b'v', 1, b'f', 0, 0]);
        let bytes = module(&[imports, exports(ENGINE_EXPORTS)]);
        assert!(audit(&ENGINE, &bytes).unwrap_err().contains("imports 1"));

        let bytes = module(&[exports(&ENGINE_EXPORTS[1..])]);
        assert!(
            audit(&ENGINE, &bytes)
                .unwrap_err()
                .contains("missing [\"memory\"]")
        );

        let mut names = ENGINE_EXPORTS.to_vec();
        names.push("stray");
        let bytes = module(&[exports(&names)]);
        assert!(
            audit(&ENGINE, &bytes)
                .unwrap_err()
                .contains("unexpected [\"stray\"]")
        );
    }

    #[test]
    fn the_parser_refuses_what_is_not_a_whole_module() {
        assert!(Module::parse(b"\0asx\x01\0\0\0").is_err());
        assert!(Module::parse(&[0, b'a', b's', b'm', 2, 0, 0, 0]).is_err());
        // A section longer than the module.
        assert!(Module::parse(&module(&[vec![EXPORT_SECTION, 9, 0]])).is_err());
    }

    #[test]
    fn a_row_id_matches_only_itself() {
        assert_eq!(escape("pattern.D8"), "pattern\\.D8");
        assert_eq!(escape("a-b(c)+"), "a-b\\(c\\)\\+");
    }

    #[test]
    fn only_passing_tests_named_by_the_row_count() {
        let tap = "TAP version 13\n\
                   ok 1 - pattern.D8: recovers\n\
                   not ok 2 - pattern.D8: rebuilds\n\
                   \x20   ok 1 - pattern.D8: a subtest\n\
                   ok 3 - pattern.D80: another row\n\
                   ok 4 - /js/test/host.test.js\n\
                   # pass 3\n";
        assert_eq!(passed(tap, "pattern.D8"), 2);
        assert_eq!(passed(tap, "pattern.F5"), 0);
    }

    #[test]
    fn leb128_reads_multibyte_numbers_and_refuses_overflow() {
        let read = |bytes: &[u8]| Reader { bytes, at: 0 }.leb();
        assert_eq!(read(&[0xe5, 0x8e, 0x26]), Ok(624_485));
        assert_eq!(read(&[0xff, 0xff, 0xff, 0xff, 0x0f]), Ok(u32::MAX));
        assert!(read(&[0xff, 0xff, 0xff, 0xff, 0x1f]).is_err());
        assert!(read(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x00]).is_err());
        assert!(read(&[0x80]).is_err());
    }
}
