//! D7: every word the interface shows comes from one table, written to
//! one standard.

use confu_widgets::strings::{Text, page::PAGE};

#[test]
fn pattern_d7_names_and_tips_read_alike() {
    for &t in Text::ALL {
        let name = t.name();
        assert!(!name.is_empty() && name.trim() == name, "{t:?}");
        assert!(!name.ends_with('.'), "{t:?}: a name is not a sentence");
        assert!(name.matches("{}").count() <= 1, "{t:?}: one value at most");
        assert!(!name.contains('{') || name.contains("{}"), "{t:?}");
        let Some(tip) = t.tip() else { continue };
        assert!(!tip.contains('{') && tip.trim() == tip, "{t:?}");
        let (text, _) = t.tip_parts().expect("a tip");
        let before_link = tip.rsplit_once(" [").map_or(tip, |(before, _)| before);
        assert!(
            before_link.ends_with('.'),
            "{t:?}: a tip is whole sentences"
        );
        assert!(!text.contains(['[', ']', '(', ')']), "{t:?}: {text}");
        assert!(text.len() <= 120, "{t:?}: a tip is short");
    }
}

#[test]
fn pattern_d7_a_tip_carries_its_manual_section() {
    assert_eq!(
        Text::Undo.tip_parts(),
        Some((
            "Take back the last edit. A whole gesture is one step. More".to_owned(),
            Some("you-cannot-break-it")
        ))
    );
    assert_eq!(
        Text::Play.tip_parts(),
        Some(("Play from where the playhead stands.".to_owned(), None))
    );
    assert_eq!(Text::Level.with("Kick"), "Kick level");
    assert_eq!(Text::Play.with(3), "Play");
}

/// The page's module of words holds the table and nothing else. After a
/// change to the table: `CONFU_BLESS=1 cargo test -p confu-widgets
/// audio_host_page_messages_in_strings`.
#[test]
fn audio_host_page_messages_in_strings() {
    let mut js = String::from(
        "// What the page says, written from crates/confu-widgets/src/strings/page.rs\n\
         // by that crate's test. Change the words there.\n\n\
         /** `words` with the next of `values` in each `{}`. */\n\
         export const fill = (words, ...values) => words.replace(/\\{\\}/g, () => values.shift());\n\n\
         export const WORDS = {\n",
    );
    for (i, (id, words)) in PAGE.iter().enumerate() {
        assert!(
            !PAGE[..i].iter().any(|(other, _)| other == id),
            "{id} twice"
        );
        assert!(!words.contains(['\'', '\\', '\n']), "{id}: plain words");
        assert!(!words.is_empty() && words.trim_end() == *words, "{id}");
        js += &format!("  {id}: '{words}',\n");
    }
    js += "};\n";
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../confu-web/js/words.js");
    if std::env::var_os("CONFU_BLESS").is_some() {
        std::fs::write(path, &js).expect("write words.js");
    }
    let kept = std::fs::read_to_string(path).expect("words.js");
    assert!(kept == js, "words.js is stale: rerun with CONFU_BLESS=1");
}
