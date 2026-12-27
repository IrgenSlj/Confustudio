//! `doc.arrange`: the order and the length of the song's sections.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::{Command, MAX_BARS, Project, Row, SONG_ROWS};

use super::page::sections;
use super::{Edit, REVISION, patterns, pick, text};
use crate::envelope::Params;
use crate::error::{Code, Error};

/// The bars of a pattern that becomes a section.
const BARS: u32 = 4;

/// The edit `doc.arrange` asks for.
pub(crate) fn arrange(project: &Project, params: &[(String, Value)]) -> Result<Edit, Error> {
    let p = Params::new(
        params,
        &["section", "do", "before", "after", "bars", REVISION],
    )?;
    made(project, &p).map_err(|e| Error {
        message: format!("{} Nothing was changed.", e.sentence()),
        ..e
    })
}

fn made(project: &Project, p: &Params) -> Result<Edit, Error> {
    let songs = project.songs().first();
    let song = songs.ok_or_else(|| Error::new(Code::NotFound, "The project has no song."))?;
    let given = |key| Ok::<_, Error>(text(p, key)?.filter(|name| !name.trim().is_empty()));
    let asked = Params::need("section", given("section")?)?;
    let word = Params::need("do", given("do")?)?.to_lowercase();
    let bars = p.integer("bars", u64::from(MAX_BARS))?;
    // Some callers fill in every field: no section has 0 bars.
    let bars = bars.filter(|&n| n > 0).map(|n| n as u32);
    let names = sections(project, song);
    let mut rows = song.rows.clone();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    let mut at = section(&names, &asked);
    if word == "copy" && at.is_err() {
        // A pattern the song does not play yet.
        if let Ok(i) = pick("pattern", &patterns(project), &asked) {
            rows.push(Row::new(project.patterns()[i].id, bars.unwrap_or(BARS)));
            at = Ok(rows.len() - 1);
        }
    }
    let at = at?;
    if let Some(bars) = bars {
        rows.push(Row {
            bars,
            ..rows[at].clone()
        });
    }
    let new = if bars.is_some() { rows.len() - 1 } else { at };
    let to = match (given("before")?, given("after")?) {
        (Some(before), None) => Some((section(&names, &before).map_err(|e| e.at("before"))?, 0)),
        (None, Some(after)) => Some((section(&names, &after).map_err(|e| e.at("after"))?, 1)),
        (None, None) => None,
        _ => {
            return Err(Error::params(
                "before",
                "Give `before` or `after`, not both.",
            ));
        }
    };
    let place = |order: &[usize], (next, by): (usize, usize)| {
        order.iter().position(|&i| i == next).map(|i| i + by)
    };
    match word.as_str() {
        "bars" if bars.is_none() => return Err(Error::params("bars", "Say how many `bars`.")),
        "bars" => order[at] = new,
        "remove" => {
            order.remove(at);
        }
        "move" => {
            let to = to.ok_or_else(|| {
                Error::params(
                    "before",
                    "Say where: `before` or `after` a section, by name.",
                )
            })?;
            if to.0 != at {
                order.remove(at);
                let i = place(&order, to).unwrap_or(order.len());
                order.insert(i, new);
            }
        }
        "copy" => {
            let to = to.or((at < names.len()).then_some((at, 1)));
            let i = to.and_then(|to| place(&order, to)).unwrap_or(order.len());
            order.insert(i, new);
        }
        _ => return Err(Error::params("do", "`do` is move, copy, remove or bars.")),
    }
    if order.len() > SONG_ROWS {
        let message = format!("A song has at most {SONG_ROWS} sections.");
        return Err(Error::new(Code::OutOfRange, message).at("section"));
    }
    let rows: Vec<Row> = order.iter().map(|&i| rows[i].clone()).collect();
    let command = Command::SetRows {
        song: song.id,
        rows,
    };
    let mut after = project.clone();
    (command.clone().admit(&mut after)).map_err(|e| Error::project(e, ""))?;
    let song = &after.songs()[0];
    let list: Vec<String> = (song.rows.iter().zip(sections(&after, song)).enumerate())
        .map(|(i, (row, name))| format!("{} {name} ({})", i + 1, row.bars))
        .collect();
    let said = match list.is_empty() {
        true => "The song has no sections now.".to_string(),
        false => format!("The song is now, with bars: {}.", list.join(", ")),
    };
    Ok(Edit {
        commands: [command].into(),
        said,
    })
}

/// The place of the section called `asked`: by its name, its number, or
/// both as a page writes them.
fn section(names: &[String], asked: &str) -> Result<usize, Error> {
    let asked = asked.trim();
    pick("section", names, asked).or_else(|e| {
        let (number, name) = asked.split_once(' ').unwrap_or((asked, ""));
        let at = number.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        at.filter(|&i| {
            let named = names.get(i);
            named.is_some_and(|n| name.is_empty() || n.eq_ignore_ascii_case(name.trim()))
        })
        .ok_or(e)
    })
}
