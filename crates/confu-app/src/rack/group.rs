//! A group's own row in the rack: its name to type, the key that folds its
//! tracks on the strip, and Ungroup, which asks once more. The tracks stay,
//! loose; each is one undo step, but folding, which is the device's.

use confu_song::{BlockId, Command, GROUP_NAME, Project, TopologyEdit};
use confu_widgets::strings::Text;
use egui::{Id, Rect, Ui, vec2};

use crate::action::Action;
use crate::actions::{Field, key};
use crate::asks::{Asks, pressed};
use crate::mode::Cx;

/// The name's part of the row; the two keys share the rest.
const NAME: f32 = 0.34;

/// What the row holds between frames.
#[derive(Default)]
pub(super) struct Row {
    name: Field,
    /// The group Ungroup asks about.
    asked: Option<BlockId>,
}

impl Row {
    /// Whether Ungroup asks.
    pub fn asks(&self) -> bool {
        self.asked.is_some()
    }

    /// Takes the question back.
    pub fn unask(&mut self) {
        self.asked = None;
    }

    /// The row of `group` in `row`, its tracks folded away or not.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        (cx, group, folded): (&Cx<'_>, BlockId, bool),
        asks: &mut Asks,
    ) {
        let topology = cx.session.project().topology();
        let Some(named) = topology.group(group) else {
            return;
        };
        self.asked = self.asked.filter(|&asked| asked == group);
        let (gap, tokens) = (cx.tokens.sizes.space_2, cx.tokens);
        let name = row.with_max_x(row.left() + NAME * row.width() - gap);
        let field = (Id::unique("group name"), Text::GroupName, GROUP_NAME);
        let typed = (self.name).show(ui, name, field, (group, &named.name), tokens);
        if let Some(name) = typed {
            let rename = TopologyEdit::RenameGroup { group, name };
            asks.actions.push(Action::Edit(Command::Topology(rename)));
        }
        let width = (row.right() - name.right() - gap) / 2.0 - gap / 2.0;
        let fold =
            Rect::from_min_size(name.right_top() + vec2(gap, 0.0), vec2(width, row.height()));
        let words = if folded {
            Text::UnfoldGroup
        } else {
            Text::FoldGroup
        };
        let words = ("fold group", words.name());
        if pressed(ui, &key(ui, fold, words, (true, false), tokens)) {
            asks.actions.push(Action::Fold(group));
        }
        let sure = self.asks();
        let words = if sure {
            Text::UngroupSure
        } else {
            Text::Ungroup
        };
        let last = fold.translate(vec2(width + gap, 0.0));
        let r = key(ui, last, ("ungroup", words.name()), (true, sure), tokens);
        if !pressed(ui, &r) {
            return;
        }
        if !sure {
            self.asked = Some(group);
            return;
        }
        self.asked = None;
        asks.actions.extend(ungroup(cx.session.project(), group));
    }
}

/// Lets go of the tracks of `group`, selects its first and says so.
pub(crate) fn ungroup(project: &Project, group: BlockId) -> Vec<Action> {
    let first = crate::strip::places::members(project, group).next();
    let said = project.topology().group(group).map(|named| &named.name);
    let ungroup = Command::Topology(TopologyEdit::Ungroup(group));
    (first
        .map(|t| Action::Select(confu_session::Select::Track(t.seq)))
        .into_iter())
    .chain(said.map(|name| Action::Say(Text::Ungrouped.with(name))))
    .fold(vec![Action::Edit(ungroup)], |mut all, action| {
        all.push(action);
        all
    })
}
