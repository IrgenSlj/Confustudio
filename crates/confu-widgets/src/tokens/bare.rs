//! A sheet without its comments, made as the crate compiles: they are for
//! the repository's readers, and a first visit would download them.

/// Copies `sheet` into `out` without its comments, but for their line ends,
/// so an error still names the right line. The length it takes.
const fn strip(sheet: &[u8], out: &mut [u8]) -> usize {
    let (mut from, mut to, mut inside) = (0, 0, false);
    while from < sheet.len() {
        let next = if from + 1 < sheet.len() {
            sheet[from + 1]
        } else {
            0
        };
        match (inside, sheet[from], next) {
            (false, b'/', b'*') | (true, b'*', b'/') => {
                inside = !inside;
                from += 2;
                continue;
            }
            (true, byte, _) if byte != b'\n' => {}
            (_, byte, _) => {
                out[to] = byte;
                to += 1;
            }
        }
        from += 1;
    }
    to
}

/// The length of `sheet`, of `N` bytes, without its comments.
#[must_use]
pub const fn length<const N: usize>(sheet: &str) -> usize {
    strip(sheet.as_bytes(), &mut [0; N])
}

/// `sheet` without its comments, `TO` bytes of its `N`.
#[must_use]
pub const fn bare<const N: usize, const TO: usize>(sheet: &str) -> [u8; TO] {
    let mut all = [0; N];
    strip(sheet.as_bytes(), &mut all);
    let mut out = [0; TO];
    let mut i = 0;
    while i < TO {
        out[i] = all[i];
        i += 1;
    }
    out
}

/// The sheet at a path, as [`include_str`] reads it, without its comments.
#[macro_export]
macro_rules! sheet {
    ($path:literal) => {{
        const SHEET: &str = include_str!($path);
        const LENGTH: usize = $crate::tokens::bare::length::<{ SHEET.len() }>(SHEET);
        static BARE: [u8; LENGTH] = $crate::tokens::bare::bare::<{ SHEET.len() }, LENGTH>(SHEET);
        match core::str::from_utf8(&BARE) {
            Ok(sheet) => sheet,
            Err(_) => panic!("a sheet is text"),
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::{bare, length};

    #[test]
    fn a_sheet_loses_its_comments_and_keeps_its_lines() {
        const SHEET: &str = "/* a\n b */:root {\n  --x: 1px; /* * / */\n}/**/\n";
        const TO: usize = length::<{ SHEET.len() }>(SHEET);
        let out = bare::<{ SHEET.len() }, TO>(SHEET);
        assert_eq!(&out, b"\n:root {\n  --x: 1px; \n}\n");
    }
}
