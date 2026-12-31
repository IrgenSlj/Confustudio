use super::proof::Ran;
use super::*;

#[test]
fn the_ledger_and_state_files_read_and_write_back_unchanged() {
    let text = |path| std::fs::read_to_string(root().join(path)).unwrap();
    let state = load_state().unwrap();
    assert_eq!(state.to_json().pretty() + "\n", text(STATE));
    let rows = load().unwrap();
    let written: Vec<String> = rows.iter().map(|r| r.to_json().to_string()).collect();
    assert_eq!(
        format!("{{\"rows\": [\n{}\n]}}\n", written.join(",\n")),
        text(LEDGER)
    );
}

#[test]
fn core_ledger_check_runs_a_test() {
    let ran = "running 2 tests\ntest a ... ok\ntest b ... ok\n\n\
               test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out; finished in 0.01s\n\
               running 0 tests\n\n\
               test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    assert_eq!(tests_passed(ran), 2);
    let none = "running 0 tests\n\n\
                test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 12 filtered out; finished in 0.00s\n";
    assert_eq!(tests_passed(none), 0);
    assert_eq!(tests_passed(""), 0);
    let err = run_check(&[
        "test",
        "-p",
        "xtask",
        "--",
        "--exact",
        "no_test_has_this_name",
    ])
    .unwrap_err();
    assert!(err.ends_with("ran no test"), "{err}");
}

#[test]
fn core_milestone_waits_for_owner() {
    let row = |id: &str, milestone: &str| Row {
        id: id.into(),
        area: "core".into(),
        behaviour: String::new(),
        source: String::new(),
        decision: "new".into(),
        spec: String::new(),
        check: String::new(),
        milestone: milestone.into(),
        needs: Vec::new(),
        passes: true,
    };
    let rows = [
        row("core.a", "M3"),
        row("core.b", "M4"),
        row("core.c", "M5"),
    ];
    let ask = |row: &str| Blocked {
        row: row.into(),
        question: "OK?".into(),
    };
    assert!(unfinished(&rows, &[], &[], 4).unwrap().is_empty());
    assert!(
        unfinished(&rows, &[ask("core.c")], &[], 4)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        unfinished(&rows, &[ask("core.b"), ask("core.c")], &[], 4).unwrap(),
        ["M4 core.b waits for the owner: OK?"]
    );
    assert_eq!(
        unfinished(&rows, &[ask("core.c")], &[], 5).unwrap().len(),
        1
    );
}

#[test]
fn core_ledger_needs_order() {
    let row = |id: &str, milestone: &str, needs: &[&str], passes: bool| Row {
        id: id.into(),
        area: "core".into(),
        behaviour: String::new(),
        source: String::new(),
        decision: "new".into(),
        spec: String::new(),
        check: "cargo test".into(),
        milestone: milestone.into(),
        needs: needs.iter().map(|n| n.to_string()).collect(),
        passes,
    };
    let rows = [
        row("core.panel", "M5", &[], false),
        row("core.drawer", "M5", &["core.panel"], false),
        row("core.tabs", "M5", &["core.drawer"], false),
        row("core.knob", "M5", &[], false),
        row("core.mode", "M6", &["core.panel"], false),
    ];
    assert!(need_problems(&rows).is_empty());
    let planned = |rows: &[Row], milestone| -> Vec<String> {
        let plan = plan(rows, milestone).into_iter();
        plan.map(|(row, waits)| format!("{}<{}", row.id, waits.join("+")))
            .collect()
    };
    assert_eq!(
        planned(&rows, None),
        [
            "core.panel<",
            "core.drawer<core.panel",
            "core.tabs<core.drawer",
            "core.knob<",
            "core.mode<core.panel"
        ]
    );
    assert_eq!(planned(&rows, Some("M6")), ["core.mode<core.panel"]);
    // A finished row leaves the plan for its milestone, and holds nothing.
    let done = [
        row("core.panel", "M6", &[], true),
        row("core.drawer", "M5", &["core.panel"], false),
    ];
    assert_eq!(planned(&done, None), ["core.drawer<"]);
    let places: Vec<_> = done.iter().map(place).collect();
    assert_eq!(places, [Ok(6), Ok(u8::MAX)]);

    let broken = [
        row("core.a", "M5", &["core.b"], true),
        row("core.b", "M6", &["core.a"], false),
        row("core.c", "M5", &["core.gone", "core.c"], false),
    ];
    let problems = need_problems(&broken);
    for expected in [
        "core.a: needs `core.b`, which comes later (M6)",
        "core.a: passes before its need `core.b`",
        "core.c: needs `core.gone`, which is not a row",
        "core.c: needs itself",
        "core.a: its needs form a cycle",
        "core.b: its needs form a cycle",
    ] {
        assert!(
            problems.iter().any(|p| p == expected),
            "{expected}: {problems:?}"
        );
    }
}

#[test]
fn ledger_verify_splits_release_rows_from_the_rest() {
    let release = "cargo test --release -p confu-render --test golden";
    let oracle = "cargo xtask oracle legacy";
    let debug = "cargo test -p confu-app keys";
    for check in [release, oracle, debug] {
        assert!(Part::All.takes(check));
        assert_eq!(Part::Release.takes(check), check != debug);
    }
    let phone = "cargo xtask web browser phone";
    assert!(Part::Phone.takes(phone) && !Part::Phone.takes(debug));
    for part in [Part::All, Part::Release] {
        assert!(!part.takes(phone));
    }
}

/// A push skips only what the gate and the web tests run.
#[test]
fn a_push_reruns_the_journeys_and_the_oracle_only() {
    let journeys = "cargo xtask web browser";
    let oracle = "cargo xtask oracle diff descriptors";
    assert!(Part::Browser.takes(journeys) && !Part::Release.takes(journeys));
    assert!(Part::Oracle.takes(oracle) && Part::Release.takes(oracle));
    for check in [
        "cargo test -p confu-app keys",
        "cargo test --release -p confu-render",
        "cargo xtask web test pattern.D6",
        "cargo xtask web browser phone",
    ] {
        assert!(!Part::Browser.takes(check) && !Part::Oracle.takes(check));
    }
}

#[test]
fn core_ledger_verify_batches_checks() {
    let parse = |c: &'static str| {
        let words: Vec<&str> = c.split_whitespace().collect();
        TestCheck::parse(&words)
    };
    let golden = parse("test --release -p confu-render --test golden --test dsp_metrics").unwrap();
    let latency = parse("test --release -p confu-render --test latency whole_samples").unwrap();
    assert_eq!(golden.batch(), latency.batch());
    assert_eq!(parse("test -p a -- --test-threads 1"), None);
    assert_eq!(parse("xtask web"), None);
    let exact = parse("test -p b -p a -- --exact m::t").unwrap();
    assert_eq!(
        (exact.packages.clone(), exact.exact),
        (vec!["a", "b"], true)
    );
    assert_eq!(
        batch_args(&[&golden, &latency]).join(" "),
        "test --no-fail-fast --color never --profile ledger -p confu-render \
         --test dsp_metrics --test golden --test latency --"
    );
    let lib = parse("test -p a --lib one").unwrap();
    let two = parse("test -p a two").unwrap();
    assert_eq!(
        batch_args(&[&lib, &two]).join(" "),
        "test --no-fail-fast --color never -p a -- one two"
    );

    let log = "   Compiling confu-render v0.1.0\n\
               \x20    Running tests/golden.rs (target/release/deps/golden-0a1b)\n\
               running 2 tests\n\
               test golden_kick ... ok\n\
               test golden_snare ... FAILED\n\
               \x20    Running tests/latency.rs (target/release/deps/latency-9f)\n\
               test engine_latency_whole_samples ... ok\n\
               test engine_latency_other ... ignored\n\
               \x20    Running unittests src/lib.rs (target/release/deps/confu_render-77)\n\
               test tests::whole_samples_too ... ok\n\
               \x20  Doc-tests confu_render\n\
               test src/lib.rs - f (line 3) ... ok\n";
    let ran = results(log);
    assert_eq!(ran.len(), 5);
    assert_eq!(
        ran[1],
        Ran {
            binary: Binary::Test("golden".into()),
            test: "golden_snare".into(),
            ok: false
        }
    );
    assert_eq!(ran[3].binary, Binary::Lib);
    assert_eq!(ran[4].binary, Binary::Doc);
    assert_eq!(golden.judge(&ran).unwrap_err(), "failing: golden_snare");
    assert!(latency.judge(&ran).is_ok());
    // A filter counts only in the check's own targets.
    let only = parse("test --release -p confu-render --test pitch whole_samples").unwrap();
    assert_eq!(only.judge(&ran).unwrap_err(), "ran no test");
    let all = parse("test --release -p confu-render whole_samples").unwrap();
    assert!(all.judge(&ran).is_ok());
}

/// A test renamed since leaves its old name in a check, which the check's
/// other tests must not hide.
#[test]
fn core_ledger_check_runs_every_test_it_names() {
    let gone = "test -p xtask -- core_milestone_waits no_test_has_this_name";
    let words: Vec<&str> = gone.split_whitespace().collect();
    let why = "no test is named no_test_has_this_name";
    let ran = results(
        "     Running unittests src/main.rs (target/debug/deps/xtask-1)\n\
         test ledger::tests::core_milestone_waits_for_owner ... ok\n",
    );
    let check = TestCheck::parse(&words).unwrap();
    assert_eq!(check.judge(&ran).unwrap_err(), why);
    assert!(run_check(&words).unwrap_err().ends_with(why));
}

#[test]
fn oracle_verdicts_proposed_fails_parity() {
    let proposed = ["render/a".to_string()];
    assert!(
        unfinished(&[], &[], &proposed, PARITY - 1)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        unfinished(&[], &[], &proposed, PARITY).unwrap(),
        ["oracle render/a is proposed: it waits for the owner's approval"]
    );
}

/// The gate's one run proves the rows: a name no test carries fails its row,
/// also when the results come from the parts of CI, each in a file.
#[test]
fn core_ledger_judges_the_gates_own_results() {
    let dir = root().join("target/xtask-tests/proof");
    let _ = std::fs::remove_dir_all(&dir);
    let save = |part: &str, package: &str, binary: &Binary, log: &str| {
        let program = Program {
            package,
            binary,
            log,
        };
        save_proof(&dir.join(part), [program].into_iter()).unwrap();
    };
    let app = "running 3 tests\ntest keys::a_key_plays ... ok\n\
               test keys::panics - should panic ... ok\n\
               test open_time ... ignored, timed in a release build\n\n\
               test result: ok. 2 passed; 0 failed; 1 ignored\n";
    save("app.txt", "confu-app", &Binary::Test("app".into()), app);
    let wave = "test wave::draws ... ok\ntest wave::zooms ... FAILED\n";
    save("tests.txt", "confu-media", &Binary::Lib, wave);
    std::fs::write(dir.join("web.tap"), "ok 1 - input.tab: leaves\n").unwrap();

    let proof = proof::read(&dir).unwrap();
    assert_eq!(proof.count(), 5);
    let judge = |check: &str| {
        let args: Vec<&str> = check.split(' ').collect();
        proof.judge(&args)
    };
    let holds = |check: &str| judge(check).unwrap();
    assert_eq!(holds("test -p confu-app --test app keys::"), Ok(()));
    assert_eq!(
        holds("test -p confu-app -p confu-media -- a_key draws"),
        Ok(())
    );
    let gone = holds("test -p confu-app -- a_key the_old_name");
    assert_eq!(gone.unwrap_err(), "no test is named the_old_name");
    assert!(holds("test -p confu-media wave").is_err(), "one failed");
    assert!(holds("test -p confu-media a_key").is_err(), "not its crate");
    // Left out of a debug build: only a release row may name it.
    assert!(holds("test -p confu-app open_time").is_err());
    assert_eq!(holds("test --release -p confu-app open_time"), Ok(()));
    assert_eq!(holds("xtask web test input.tab"), Ok(()));
    assert!(holds("xtask web test input").is_err());
    assert!(judge("xtask web browser").is_none(), "the journeys do");
}
