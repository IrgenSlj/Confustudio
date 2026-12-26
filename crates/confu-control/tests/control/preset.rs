//! `doc.preset`: a sound we ship, by its name, on several instruments.

use crate::server::{ask, error, open, result, server, text};

/// Three drums become a 909 in two calls: one list of names to read, one
/// step to make and to take back.
#[test]
fn a_preset_gives_several_blocks_a_kit_by_its_name() {
    let mut s = server();
    let mut c = open(&mut s);
    let blocks: Vec<u32> = (s.session().project().tracks().iter().take(3))
        .map(|t| t.target)
        .collect();
    let swaps: Vec<String> = (blocks.iter())
        .map(|b| format!(r#"{{"type":"replaceInstrument","block":{b},"module":"confu.kit"}}"#))
        .collect();
    let swaps = format!(
        r#"{{"expectedRevision":0,"commands":[{}]}}"#,
        swaps.join(",")
    );
    result(&ask(&mut s, &mut c, "doc.batch", &swaps));
    let plain = s.session().project().clone();

    let asked = format!(r#"{{"block":{}}}"#, blocks[0]);
    let controls = ask(&mut s, &mut c, "doc.controls", &asked);
    let names = result(&controls).get("presets").unwrap().as_array();
    let names: Vec<_> = names.unwrap().iter().filter_map(|n| n.as_str()).collect();
    assert!(
        names.contains(&"808") && names.contains(&"909"),
        "{names:?}"
    );

    let params = format!(r#"{{"expectedRevision":1,"blocks":{blocks:?},"name":"909"}}"#);
    result(&ask(&mut s, &mut c, "doc.preset", &params));
    let sounds = confu_modules::sounds("confu.kit");
    let (_, knobs) = sounds.iter().find(|s| s.0 == "909").unwrap();
    for &block in &blocks {
        for (id, value) in knobs {
            let project = s.session().project();
            let default = confu_song::descriptor("confu.kit").unwrap();
            let default = default.params.iter().find(|p| p.id == *id).unwrap().default;
            let stands = project.param(block, id).unwrap_or(f64::from(default));
            assert_eq!(stands, f64::from(*value), "{id}");
        }
    }
    // Another kit leaves nothing of the first behind.
    let direct = format!(r#"{{"expectedRevision":2,"blocks":{blocks:?},"name":"jungle"}}"#);
    result(&ask(&mut s, &mut c, "doc.preset", &direct));
    let through = s.session().project().clone();
    for revision in [3, 4] {
        let undo = format!(r#"{{"expectedRevision":{revision}}}"#);
        result(&ask(&mut s, &mut c, "doc.undo", &undo));
    }
    assert!(*s.session().project() == plain, "one step each");
    let again = format!(r#"{{"expectedRevision":5,"blocks":{blocks:?},"name":"Jungle"}}"#);
    result(&ask(&mut s, &mut c, "doc.preset", &again));
    assert!(*s.session().project() == through);
}

#[test]
fn a_wrong_preset_says_what_there_is_and_changes_nothing() {
    let mut s = server();
    let mut c = open(&mut s);
    let before = s.session().project().clone();
    let block = before.tracks()[0].target;
    for (blocks, name, code, path, says) in [
        (
            "[]".to_string(),
            "909",
            "invalid_params",
            "blocks",
            "a list",
        ),
        (
            "[999999]".to_string(),
            "909",
            "not_found",
            "blocks.0",
            "no block",
        ),
        (
            format!("[{block}]"),
            "909",
            "not_found",
            "name",
            "no sounds",
        ),
    ] {
        let params = format!(r#"{{"expectedRevision":0,"blocks":{blocks},"name":"{name}"}}"#);
        let refused = ask(&mut s, &mut c, "doc.preset", &params);
        let why = error(&refused);
        assert_eq!((text(why, &["code"]), text(why, &["path"])), (code, path));
        assert!(text(why, &["message"]).contains(says), "{refused}");
    }
    let kit = format!(r#"{{"type":"replaceInstrument","block":{block},"module":"confu.kit"}}"#);
    let kit = format!(r#"{{"expectedRevision":0,"commands":[{kit}]}}"#);
    result(&ask(&mut s, &mut c, "doc.batch", &kit));
    let params = format!(r#"{{"expectedRevision":1,"blocks":[{block}],"name":"999"}}"#);
    let refused = ask(&mut s, &mut c, "doc.preset", &params);
    assert!(text(error(&refused), &["message"]).contains("808, 909"));
    let stale = format!(r#"{{"expectedRevision":0,"blocks":[{block}],"name":"909"}}"#);
    let stale = ask(&mut s, &mut c, "doc.preset", &stale);
    assert_eq!(text(error(&stale), &["code"]), "stale_revision");
}
