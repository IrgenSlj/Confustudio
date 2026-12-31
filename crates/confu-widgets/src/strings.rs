//! Every word the interface shows, in one table (D7): a control's name,
//! the tip that explains it, the names of the key commands and their
//! groups. A tip may link into the manual the way the manual links to
//! itself, a bracketed word and a `#` heading anchor; `xtask check` holds
//! each link to a section the Short reading shows. A `{}` in a name takes
//! the one value [`Text::with`] gives it.

macro_rules! strings {
    ($($id:ident: $name:literal $(, $tip:literal)?;)*) => {
        /// A string in the table.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Text {
            $(#[doc = $name] $id,)*
        }

        impl Text {
            /// Every string, in table order.
            pub const ALL: &[Text] = &[$(Text::$id,)*];

            /// What the interface calls it.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Text::$id => $name,)*
                }
            }

            /// What it does, in a sentence or two, for a tip.
            pub const fn tip(self) -> Option<&'static str> {
                match self {
                    $(Text::$id => strings!(@tip $($tip)?),)*
                }
            }
        }
    };
    // A part of the table in a file of its own: `$name` puts its rows before
    // those of the file that goes on `@after` it. `$d` is a dollar sign.
    (@part $name:ident $d:tt $($rows:tt)*) => {
        macro_rules! $name {
            ($d($d more:tt)*) => { strings! { $($rows)* $d($d more)* } };
        }
    };
    (@after $name:ident $($rows:tt)*) => { $name! { $($rows)* } };
    (@tip) => { None };
    (@tip $tip:literal) => { Some($tip) };
}

pub mod page;
mod words;

pub use words::Text;

impl Text {
    /// The name with `value` in its `{}`.
    pub fn with(self, value: impl core::fmt::Display) -> String {
        self.name().replacen("{}", &value.to_string(), 1)
    }

    /// The tip as plain text and the manual section it links to, if any.
    pub fn tip_parts(self) -> Option<(String, Option<&'static str>)> {
        let tip = self.tip()?;
        let mut text = String::new();
        let mut section = None;
        let mut rest = tip;
        while let Some(open) = rest.find('[') {
            let Some((word, after)) = rest[open + 1..].split_once("](#") else {
                break;
            };
            let Some((slug, tail)) = after.split_once(')') else {
                break;
            };
            text.push_str(&rest[..open]);
            text.push_str(word);
            section = Some(slug);
            rest = tail;
        }
        text.push_str(rest);
        Some((text, section))
    }
}
