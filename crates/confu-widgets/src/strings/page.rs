//! What the page around the interface says, also where the interface could
//! not start. The page cannot read this table, so a test writes it out as
//! `crates/confu-web/js/words.js`. Each `{}` takes the next value.

/// Every sentence and part of one, by the name the page uses.
pub const PAGE: &[(&str, &str)] = &[
    // The status line.
    (
        "PLAYING",
        "Playing. Load {}%, peak {}%{}. Dropouts {}. Late events {}.",
    ),
    (
        "STOPPED",
        "Stopped. Load {}%, peak {}%{}. Dropouts {}. Late events {}.",
    ),
    ("EASED", ", easing off"),
    ("LIGHT", ", light sound"),
    ("WAITS", ", the new engine power waits for a stop"),
    ("ENGINE", "Engine {}, protocol {}, {} Hz, blocks of {}{}."),
    // Starting.
    ("NO_INTERFACE", "The interface did not start: {}"),
    ("NO_ENGINE", "The engine did not start: {}"),
    ("NO_SONG", "the song did not open: {}"),
    ("NO_WEBGL", "this browser draws no WebGL2"),
    ("NO_THEME", "No theme named {}."),
    ("BAD_FRAME", "a frame record is broken at {}"),
    (
        "NO_FACE",
        "A preview face is unavailable. Use Retry preview faces to try again.",
    ),
    ("RETRY_FACES", "Retry preview faces"),
    (
        "BACKUP",
        "Your last song is damaged, so this is the copy kept before it. Your edits are kept again.",
    ),
    (
        "COPY",
        "Your last edits may not be in the tab that has the song now. They are in a copy you can save.",
    ),
    ("SAVE_COPY", "Save the copy"),
    ("SPOILT", "Save the damaged song"),
    ("SPOILT_NAME", "Damaged song.journal"),
    ("READER", "Screen reader"),
    // What a browser lacks.
    (
        "TOO_OLD",
        "This browser lacks {}; the studio needs a browser from 2023 or later.",
    ),
    ("AND", "{} and {}"),
    ("LACKS", "This browser has no {}."),
    ("OUTPUT_SELECT", "choosing the output"),
    ("AUDIO_INPUT", "audio input"),
    ("WAKE_LOCK", "keeping the screen on"),
    ("MEDIA_KEYS", "media keys"),
    (
        "NO_MIDI",
        "This browser has no MIDI: the pads and keys play, and a desktop browser plays a keyboard.",
    ),
    (
        "MIDI_BLOCKED",
        "MIDI is blocked for this page: allow it in the site settings to play a keyboard. The pads and keys play.",
    ),
    // The audio.
    (
        "INTERRUPTED",
        "The device took the audio. Tap anywhere to resume.",
    ),
    ("RECOVERED", "Recovered: {}."),
    ("AUDIO_STOPPED", "The audio stopped: {}. Reload the page."),
    ("SONG_REFUSED", "The engine refused the song: {}"),
    ("CUT_SHORT", "A malformed audio edit was cut short."),
    ("AUDIO_UNSTARTED", "the audio processor failed to start"),
    ("AUDIO_FAILED", "the audio processor failed"),
    ("AUDIO_STALLED", "the audio processor stalled"),
    ("LOAD_REFUSED", "the engine refused a load"),
    ("NO_HELLO", "the engine sent no hello"),
    (
        "OLD_ENGINE",
        "the engine applies records up to {}, the page sends {}: reload",
    ),
    (
        "WRONG_RATE",
        "the engine renders at {} Hz, the device plays {} Hz",
    ),
    // A take for the player.
    ("TAKE_LOADED", "PL-1 loaded {}."),
    (
        "TAKE_LOOSE",
        "PL-1 loaded {}, but there is no room to keep it here.",
    ),
    ("TAKE_GONE", "This browser no longer has it."),
    (
        "TAKE_FORGOTTEN",
        "{} is off the list. Its file is where it was.",
    ),
    ("TAKE_KEPT", "The recording stays. {}"),
    ("TAKE_REFUSED", "PL-1 could not load the take. {}"),
    ("TAKE_EARLY", "Wait for the audio engine to start."),
    (
        "TAKE_AGAIN",
        "The audio restarted. Try loading the take again.",
    ),
    ("TAKE_BUSY", "The engine is busy loading audio."),
    (
        "TAKE_CROWDED",
        "This device has no room for another take beside those on the decks.",
    ),
    ("TAKE_CLOSED", "The audio closed during the take upload."),
    (
        "SOUND_GONE",
        "A sound this song plays is not in this browser.",
    ),
    (
        "SOUND_CROWDED",
        "This device has no room for every sound of this song: one is silent.",
    ),
    ("SOUND_LOADED", "{} is loaded, and kept in this browser."),
    ("SOUND_LOOSE", "{} is loaded. Export the song to be safe."),
    ("SOUND_REFUSED", "The sound was not loaded. {}"),
    ("SOUND_UNREAD", "This browser cannot read that file."),
    ("TAKE_SIZE", "This device takes a sound of up to {} min."),
    ("NO_IMPORTER", "The take importer is unavailable."),
    // The song as sound.
    ("EXPORTED", "{} is ready to save."),
    ("UNEXPORTED", "The song was not exported. {}"),
    ("NO_EXPORT", "The exporter is unavailable."),
    // SHARE.
    ("TAKE_NAME", "CONFUstudio take.wav"),
    ("UNSHARED", "SHARE: {}"),
    (
        "TAKE_SHORT",
        "The take ended early, as the browser fell behind.",
    ),
    ("TAKE_NONE", "no whole bar has played yet."),
    // The microphone.
    ("MIC_NAME", "Recording.wav"),
    ("SAVE_SOUND", "Save the recording"),
    ("UNHEARD", "Nothing was recorded: {}"),
    ("NO_MIC", "this browser gives a page no microphone."),
    (
        "MIC_REFUSED",
        "the browser does not let this page use the microphone.",
    ),
    ("INPUT_SHUT", "The input stays closed: {}"),
    ("INPUT_GONE", "The input was unplugged."),
    // The song kept in the browser.
    ("KEPT", "Your song is kept in this browser."),
    (
        "UNKEPT",
        "Your song is not being kept: a reload loses it. {}",
    ),
    ("NO_ROOM", "The browser has no room left."),
    (
        "UNOPENED",
        "Your last song is safe but does not open here, so this one is not kept. {}",
    ),
    // The song as a file.
    (
        "TRACK_ADDED",
        "The track of {} is added. Undo takes it out.",
    ),
    ("SONG_SAVED", "{} is saved."),
    (
        "SONG_SAVED_WITHOUT",
        "{} is saved without {} of its sounds: this browser does not have them.",
    ),
    ("SONG_UNSAVED", "The file was not saved. {}"),
    (
        "SONG_OPENED",
        "{} is open. Undo brings back the song before it.",
    ),
    (
        "AGENT_CHANGED",
        "The agent changed the song. Undo takes it back.",
    ),
    (
        "SONG_NEWER",
        "{} is from a newer version: you can listen to it.",
    ),
    ("NO_OURS", "The song did not open. {}"),
    ("LONG_SONG", "It is too long for a song."),
    (
        "NO_SONG_FILES",
        "The part that reads song files is unavailable.",
    ),
    // The settings as a file.
    ("SAVED", "Settings saved to {}."),
    ("UNSAVED", "The settings were not saved. {}"),
    ("LOADED", "Settings loaded from {}."),
    ("UNLOADED", "{} was not loaded. {}"),
    ("NO_SCALE", "Choose its scale file (.scl) along with it."),
    ("NOT_SETTINGS", "It is not a CONFUstudio settings file."),
    (
        "NOT_CAP",
        "Choose a square PNG, at most 512 pixels wide and 180 KB, or a shared cap.",
    ),
    (
        "CAPS_FULL",
        "Twelve caps of your own are here. Delete one first.",
    ),
    ("CAP_ADDED", "{} is on the knob."),
];
