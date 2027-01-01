//! `cargo xtask web`: builds the engine and the interface for the browser,
//! audits the modules, assembles the site and runs the host's tests.

use crate::wasm::Module;
use crate::{Result, output, root, run};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// A module the site serves: import-free, so its caller instantiates it
/// with `{}`, and exporting exactly what that caller uses.
struct Wasm {
    file: &'static str,
    caller: &'static str,
    /// What the caller calls, plus the memory it reads.
    exports: &'static [&'static str],
    /// Its recorded size: growth is a download every visitor pays for, so
    /// it is recorded on purpose (`--record`).
    size: &'static str,
}

const ENGINE: Wasm = Wasm {
    file: "confu_web.wasm",
    caller: "the worklet",
    exports: ENGINE_EXPORTS,
    size: "crates/confu-web/wasm-size.txt",
};

const INTERFACE: Wasm = Wasm {
    file: "confu_app.wasm",
    caller: "the page",
    exports: &[
        "memory",
        "ui_create",
        "ui_input",
        "ui_open",
        "ui_reopen",
        "ui_keep",
        "ui_import",
        "ui_theme",
        "ui_settings",
        "ui_studio",
        "ui_file",
        "ui_board_failed",
        "ui_desk",
        "ui_knob",
        "ui_frame",
        "ui_output",
        "ui_resync",
        "ui_song",
        "ui_patch",
        "ui_take",
    ],
    size: "crates/confu-app/wasm-size.txt",
};

const TAKE: Wasm = Wasm {
    file: "confu_take.wasm",
    caller: "the take importer, the export and SHARE",
    exports: &[
        "memory",
        "take_input",
        "take_decode",
        "take_study",
        "take_wave",
        "take_slice",
        "take_page",
        "take_frames",
        "take_flac",
        "take_card",
        "take_output",
        "wav_bar",
        "wav_begin",
        "wav_float",
        "wav_push",
        "wav_finish",
        "wav_trailer",
        "wav_bytes",
    ],
    size: "crates/confu-web/take-wasm-size.txt",
};

const FILE: Wasm = Wasm {
    file: "confu_file.wasm",
    caller: "Import and Export of songs",
    exports: &[
        "memory",
        "file_input",
        "file_open",
        "file_sound",
        "file_upgrade",
        "file_pack",
        "file_packed",
        "file_add",
        "file_end",
        "file_output",
    ],
    size: "crates/confu-web/file-wasm-size.txt",
};

const MODULES: [&Wasm; 4] = [&ENGINE, &INTERFACE, &TAKE, &FILE];

const ENGINE_EXPORTS: &[&str] = &[
    "memory",
    "confu_create",
    "confu_destroy",
    "confu_hello",
    "confu_input",
    "confu_load",
    "confu_take",
    "confu_want",
    "confu_page",
    "confu_stage",
    "confu_error",
    "confu_apply",
    "confu_process",
    "confu_output",
    "confu_capture",
    "confu_captured",
    "confu_line",
    "confu_midi",
    "confu_latency",
    "confu_mode",
    "confu_apart",
    "confu_ear",
    "confu_hear",
    "confu_timed",
    "confu_callback",
    "confu_underrun",
    "confu_settle",
    "confu_load_bins",
    "confu_status",
    "confu_tap",
    "confu_tap_late",
    "confu_tapped",
    "confu_untapped",
];

/// Exports the linker adds on its own; harmless, and nothing calls them.
const LINKER_EXPORTS: &[&str] = &["__data_end", "__heap_base"];

/// A module may grow this much over its recorded size before the build
/// fails.
const SIZE_GROWTH: f64 = 0.05;

/// What a build is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    /// The site as it ships, each module held to its recorded size.
    Site,
    /// The same, recording the sizes.
    Record,
    /// A look at the page: built in seconds after an edit, larger and
    /// slower to run, so its size is not judged.
    Draft,
}

impl For {
    /// The cargo profile, which also names the folder the linker writes to.
    fn profile(self, module: &Wasm) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Site | Self::Record if module.file == INTERFACE.file => "web",
            Self::Site | Self::Record => "worklet",
        }
    }
}

pub fn cli(args: &[&str]) -> Result {
    match args {
        [] => build(For::Site).map(drop),
        ["--record"] => build(For::Record).map(drop),
        ["draft"] => build(For::Draft).map(drop),
        ["test"] => test(&ready()?, None),
        ["test", row] => test(&ready()?, Some(row)),
        ["browser"] => browser(false),
        ["browser", "phone"] => browser(true),
        ["size"] => weigh(),
        _ => Err(
            "usage: cargo xtask web [--record | draft | test [<row id>] | browser [phone] | size]"
                .into(),
        ),
    }
}

/// Builds the site for the gate, whose Rust tests run meanwhile: the modules
/// compile in folders of their own.
pub fn ready() -> Result<PathBuf> {
    build(For::Site)
}

/// Builds the site, then says where each module's bytes come from.
fn weigh() -> Result {
    let root = root();
    let site = build(For::Site)?;
    let fonts = crate::size::fonts(&root.join("assets/fonts"))?;
    for m in MODULES {
        let built = read(&built(&root, For::Site, m))?;
        let idle = idle(&root, For::Site, m, &built, &Module::parse(&built)?)?;
        crate::size::report(m.file, &built, &idle, &fonts)?;
        let ordered = read(&site.join(m.file))?;
        println!("  put in order: {} gzipped", crate::size::gzip(&ordered)?);
    }
    Ok(())
}

/// The functions of `m` that never run: the interface's readers of fonts
/// it does not have. A draft keeps them: its functions are cut otherwise.
fn idle(
    root: &Path,
    what: For,
    m: &Wasm,
    built: &[u8],
    module: &Module,
) -> Result<BTreeSet<usize>> {
    if what == For::Draft || m.file != INTERFACE.file {
        return Ok(BTreeSet::new());
    }
    let fonts = crate::size::fonts(&root.join("assets/fonts"))?;
    crate::lean::idle(built, module, &fonts)
}

/// Where the linker leaves `m`, with its function names.
fn built(root: &Path, what: For, m: &Wasm) -> PathBuf {
    let folder = root.join("target/wasm32-unknown-unknown");
    folder.join(what.profile(m)).join(m.file)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// What the modules' link adds to the target's flags (joined to those in
/// `.cargo/config.toml`): relocated numbers at their shortest, names that
/// say whose generic code is whose, and no machine's paths in panic
/// messages. The names go before the site gets the module. `more` are the
/// compiler's own, for one call.
fn link_flags(more: &[&str]) -> String {
    let home = std::env::var("CARGO_HOME")
        .unwrap_or_else(|_| format!("{}/.cargo", std::env::var("HOME").unwrap_or_default()));
    format!(
        "target.wasm32-unknown-unknown.rustflags = [\
         \"-C\", \"link-arg=--compress-relocations\", \
         \"-C\", \"symbol-mangling-version=v0\", \
         {:?}{}]",
        format!("--remap-path-prefix={home}=/cargo"),
        more.iter()
            .map(|flag| format!(", \"-C\", {flag:?}"))
            .collect::<String>()
    )
}

/// The board-drawn faces' paint lists and control sheets in `assets/boards`,
/// as the interface names them.
const BOARDS: [&str; 6] = [
    "pl1",
    "pl1-controls",
    "mx1-1ch",
    "mx1-2ch",
    "mx1-4ch",
    "mx1-controls",
];

/// The letters past western Europe's in `assets/fonts`, as the interface
/// names them.
const FONTS: [&str; 2] = ["Saira-Label-latin-ext", "MartianMono-500-latin-ext"];

/// The app's icon in `assets/app-icon`, cut to a key's corners, clear outside
/// them. Two stay whole, as the phone cuts those itself: one with room round
/// the star for the manifest, and 180 for an iPhone. 32 is the browser tab's.
const ICONS: [&str; 5] = [
    "icon-512.png",
    "icon-round-512.png",
    "icon-192.png",
    "icon-180.png",
    "icon-32.png",
];

/// What the engine runs fast and the interface only draws curves with, built
/// for size in the interface. Measured 2026-12-25: the first download 7.9 KB
/// smaller; a knob turned on four synths, the processor slowed four times,
/// takes 11.8 to 13.3 ms a frame against 11.8 to 13.5. The engine keeps its
/// own: with libm for size the Trailer costs it 3% more.
const SMALL: [&str; 4] = ["libm", "confu-dsp", "confu-modules", "confu-engine"];

/// Less code for the same work, in the interface alone: only short functions
/// are copied into their callers, and no loop is unrolled into vectors.
/// Measured 2026-12-26: 24.8 KB less to download; the same knobs turned take
/// 12.2 to 12.8 ms a frame against 11.1 to 13.0, and the page is up as soon.
/// The limit for every other function, measured 2026-12-31: 56 KB less at
/// 100, a knob turned while the song plays takes 11.4 ms a frame against
/// 11.3; at 40 it saves 133 KB and takes 22.
const LEAN: [&str; 4] = [
    "llvm-args=-inline-threshold=100",
    "llvm-args=-inlinehint-threshold=100",
    "no-vectorize-loops",
    "no-vectorize-slp",
];

/// Builds and audits the modules, assembles `target/site/next`, and
/// returns the site's directory.
fn build(what: For) -> Result<PathBuf> {
    let root = root();
    let compile = |module: &Wasm, flags: &[&str], more: &[&str]| {
        let flags = link_flags(flags);
        let target = ["--target", "wasm32-unknown-unknown"];
        let mut args = vec!["build", "--locked", "--config", &flags];
        args.extend(target.iter().chain(more));
        args.extend(["--profile", what.profile(module)]);
        run(&root, "cargo", &args)
    };
    if what == For::Draft {
        compile(&ENGINE, &[], &["-p", "confu-web", "-p", "confu-app"])?;
    } else {
        compile(&ENGINE, &[], &["-p", "confu-web"])?;
        let small = SMALL.map(|name| format!("profile.web.package.{name}.opt-level=\"z\""));
        let mut args = vec!["-p", "confu-app"];
        for setting in &small {
            args.extend(["--config", setting]);
        }
        compile(&INTERFACE, &LEAN, &args)?;
    }
    let site = root.join("target/site/next");
    let says = |e: std::io::Error| format!("{}: {e}", site.display());
    // What is published is what this build makes, not what an older one left.
    if what != For::Draft && site.exists() {
        std::fs::remove_dir_all(&site).map_err(says)?;
    }
    std::fs::create_dir_all(&site).map_err(says)?;
    for m in MODULES {
        let built = read(&built(&root, what, m))?;
        let module = Module::parse(&built)?;
        let idle = idle(&root, what, m, &built, &module)?;
        let mut bytes = module.served(&built, &idle);
        if what != For::Draft {
            bytes = crate::order::packed(&bytes)?;
        }
        audit(m, &bytes)?;
        if what != For::Draft {
            size(&root, m, bytes.len(), what == For::Record)?;
        }
        write(&site.join(m.file), &bytes)?;
        println!("web: {} is {} bytes", m.file, bytes.len());
    }
    // What the page hands the interface once it runs: the board-drawn faces
    // and the letters few names have.
    for (dir, names, ending) in [
        ("boards", &BOARDS[..], "json"),
        ("fonts", &FONTS[..], "ttf"),
    ] {
        let to = site.join(dir);
        std::fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
        for name in names {
            let file = format!("{name}.{ending}");
            copy(&root.join("assets").join(dir).join(&file), &to.join(&file))?;
        }
    }
    // The knobs' caps, which the page draws when one is worn or chosen.
    let caps = root.join("assets/caps");
    let site_caps = site.join("caps");
    std::fs::create_dir_all(&site_caps).map_err(|e| format!("{}: {e}", site_caps.display()))?;
    for entry in std::fs::read_dir(&caps).map_err(|e| format!("{}: {e}", caps.display()))? {
        let from = entry.map_err(says)?.path();
        if let Some(name) = from.file_name().filter(|_| from.is_dir()) {
            let mut to = site_caps.join(name);
            to.set_extension("svg");
            copy(&from.join("art.svg"), &to)?;
        }
    }
    // The faces' pictures, which the page fetches as each face is shown.
    let prints = root.join("assets/prints");
    let site_prints = site.join("prints");
    std::fs::create_dir_all(&site_prints).map_err(says)?;
    for entry in std::fs::read_dir(&prints).map_err(|e| format!("{}: {e}", prints.display()))? {
        let entry = entry.map_err(says)?;
        copy(&entry.path(), &site_prints.join(entry.file_name()))?;
    }
    // What a phone shows when the page is added to its Home Screen.
    for icon in ICONS {
        copy(&root.join("assets/app-icon").join(icon), &site.join(icon))?;
    }
    for file in [
        "index.html",
        "manifest.webmanifest",
        "host.js",
        "life.js",
        "midi.js",
        "output.js",
        "outputs.js",
        "caps.js",
        "own-caps.js",
        "prints.js",
        "worklet.js",
        "ui.js",
        "painter.js",
        "wire.js",
        "take.js",
        "importer.js",
        "packer.js",
        "settings.js",
        "export.js",
        "share.js",
        "mic.js",
        "input.js",
        "ear.js",
        "songs.js",
        "sounds.js",
        "library.js",
        "long.js",
        "pager.js",
        "pcm.js",
        "flac.js",
        "mp3.js",
        "m4a.js",
        "packets.js",
        "stems.js",
        "wav.js",
        "zip.js",
        "files.js",
        "song.js",
        "render.js",
        "mirror.js",
        "stopwatch.js",
        "words.js",
    ] {
        let from = root.join("crates/confu-web/js").join(file);
        let to = site.join(file);
        if file.ends_with(".js") || file.ends_with(".html") {
            let source =
                std::fs::read_to_string(&from).map_err(|e| format!("{}: {e}", from.display()))?;
            write(&to, served_script(&source).as_bytes())?;
        } else {
            copy(&from, &to)?;
        }
    }
    for ours in ["trailer", "start"] {
        write(
            &site.join(ours).with_extension("json"),
            &made(&["song", ours])?,
        )?;
    }
    println!("web: site at {}", site.display());
    Ok(site)
}

/// What `confu <args>` prints.
fn made(args: &[&str]) -> Result<Vec<u8>> {
    output(&root(), "cargo", &cli_args(args))
}

/// Runs the host's tests on the built module, against a native render of
/// the same patch: all of them, or those named by a ledger row (`<id>: …`),
/// of which there must be one at least.
pub fn test(site: &Path, row: Option<&str>) -> Result {
    let root = root();
    // Beside the site, which is published as it is.
    let inputs = root.join("target/site/inputs");
    std::fs::create_dir_all(&inputs).map_err(|e| format!("{}: {e}", inputs.display()))?;
    let at = |name: &str| inputs.join(name).to_string_lossy().into_owned();
    let put = |name: &str, bytes: Vec<u8>| write(&inputs.join(name), &bytes);
    let trailer = site.join("trailer.json");
    let trailer = trailer.to_string_lossy();
    put(
        "trailer.patch.json",
        made(&["compile", &trailer, "--song-mode"])?,
    )?;
    put("song.json", made(&["song"])?)?;
    put("patch.json", made(&["compile", &at("song.json")])?)?;
    // Two bars: a shorter excerpt of a bass-heavy song averages off zero.
    let (patch, native) = (at("patch.json"), at("native.wav"));
    made(&["render", &patch, "--seconds", "4", "--out", &native])?;
    let (song, exported) = (at("song.json"), at("native-export.wav"));
    made(&["export", &song, "--out", &exported])?;
    // The heaviest demo, for the memory budget (F4).
    let stress = root.join("examples/gb1-stress.confu-song.json");
    put(
        "stress.json",
        made(&["compile", &stress.to_string_lossy()])?,
    )?;
    let tests = root.join("crates/confu-web/js/test");
    let mut files: Vec<String> = std::fs::read_dir(&tests)
        .map_err(|e| format!("{}: {e}", tests.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.to_string_lossy().ends_with(".test.js"))
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    files.sort();
    // The summary goes to a file as TAP, where `ledger judge` reads it, the
    // progress to the terminal.
    // One file at a time: the budgets time the engine on this machine.
    let proof = root.join(crate::ledger::PROOF);
    std::fs::create_dir_all(&proof).map_err(|e| format!("{}: {e}", proof.display()))?;
    let tap = proof.join("web.tap");
    let mut args = vec![
        "--test".to_owned(),
        // A test that never ends fails by itself.
        "--test-timeout=60000".to_owned(),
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
        .env("CONFU_SITE", site)
        .env("CONFU_INPUTS", &inputs)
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
/// The journeys in a real browser: CONFU_BROWSER's, or with `phone` the
/// engine every browser on the phone uses, through the driver macOS ships.
fn browser(phone: bool) -> Result {
    let root = root();
    if phone && !cfg!(target_os = "macos") {
        return Err("the phone engine's journeys run on macOS, whose browser has a driver".into());
    }
    if phone && std::env::var_os("CONFU_DRIVER").is_none() {
        return Err("set CONFU_DRIVER to the WebDriver of macOS's own browser".into());
    }
    if !phone && std::env::var_os("CONFU_BROWSER").is_none() {
        return Err("set CONFU_BROWSER to a browser that speaks the debugging protocol".into());
    }
    let site = build(For::Site)?;
    // The command line serves the site to a person and an agent at once.
    let built = std::process::Command::new(env!("CARGO"))
        .args(["build", "--quiet", "-p", "confu-cli"])
        .current_dir(&root)
        .status()
        .map_err(|e| format!("cargo: {e}"))?;
    if !built.success() {
        return Err("the command line did not build".into());
    }
    let status = std::process::Command::new("node")
        .arg(root.join("crates/confu-web/js/test/browser.js"))
        .env("CONFU_SITE", &site)
        .env("CONFU_CLI", root.join("target/debug/confu"))
        .env("CONFU_EVIDENCE", root.join("target/journeys"))
        .env("CONFU_ENGINE", if phone { "webkit" } else { "chromium" })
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
pub fn passed(tap: &str, row: &str) -> usize {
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

/// `source`, a script or the page, without the comments that have lines to
/// themselves: a first visit downloads what runs. Every line keeps its
/// number, and text between backticks stays as it is.
fn served_script(source: &str) -> String {
    let mut served = String::with_capacity(source.len());
    let mut rest = source;
    let mut quoted = false;
    while !rest.is_empty() {
        let line = rest.split_inclusive('\n').next().unwrap_or(rest);
        let comment = if quoted { 0 } else { comment(rest, line) };
        let (taken, kept) = rest.split_at(comment.max(line.len()));
        if comment > 0 {
            served.extend(taken.matches('\n'));
        } else {
            quoted ^= backticks(taken) % 2 == 1;
            served.push_str(taken);
        }
        rest = kept;
    }
    served
}

/// How long the comment is that starts `rest` and fills its lines, their
/// ends with it; 0 if `line`, the first, is none or shares one with code.
fn comment(rest: &str, line: &str) -> usize {
    let text = line.trim_start();
    if text.starts_with("//") {
        return line.len();
    }
    if !text.starts_with("/*") {
        return 0;
    }
    let start = line.len() - text.len() + 2;
    let Some(end) = rest[start..].find("*/").map(|n| start + n + 2) else {
        return 0;
    };
    let after = rest[end..].split_inclusive('\n').next().unwrap_or("");
    if after.trim().is_empty() {
        end + after.len()
    } else {
        0
    }
}

/// The backticks in `code` that open or close text.
fn backticks(code: &str) -> usize {
    let mut escaped = false;
    code.chars()
        .filter(|&c| {
            let counts = c == '`' && !escaped;
            escaped = c == '\\' && !escaped;
            counts
        })
        .count()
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
            m.file,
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
            m.file, module.imports, m.caller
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
            m.file, m.caller
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wasm::IMPORT_SECTION;
    use crate::wasm::tests::{exports, module, section};

    #[test]
    fn perf_web_build_keeps_the_two_sets_of_compiler_flags_apart() {
        let path = |what, module| built(Path::new("."), what, module);
        let engine = path(For::Site, &ENGINE);
        let page = path(For::Site, &INTERFACE);
        assert_ne!(engine.parent(), page.parent());
        for m in MODULES {
            let site = path(For::Site, m);
            let draft = path(For::Draft, m);
            assert_eq!(site, path(For::Record, m));
            assert_ne!(site.parent(), draft.parent());
            assert_eq!(draft.parent(), path(For::Draft, &ENGINE).parent());
        }
    }

    #[test]
    fn served_scripts_keep_executable_source_and_line_numbers() {
        let body = "\nexport const message = `line 1\n// line 2`;\n";
        assert_eq!(
            served_script(&format!("// Intro\n// Notes\n{body}")),
            format!("\n\n{body}")
        );
        assert_eq!(served_script(body), body);
    }

    #[test]
    fn served_scripts_leave_out_comments_with_lines_to_themselves() {
        let source = "/** What it\n * does, by `name. */\nf(); // stays\n  // goes\n\
                      /* stays */ g();\nh(`\\``); /* stays\n too */\n  /* goes */\nk(`\n/* text */\n`);\n// goes";
        let served = "\n\nf(); // stays\n\n\
                      /* stays */ g();\nh(`\\``); /* stays\n too */\n\nk(`\n/* text */\n`);\n";
        assert_eq!(served_script(source), served);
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
}
