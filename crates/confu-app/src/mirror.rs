//! The web mirror (D6): the accessibility tree a frame builds, sent to
//! the page as the changes since the last frame, for the page's hidden
//! controls a screen reader and the Tab key walk.
//!
//! egui builds the whole tree each frame; the mirror keeps what it last
//! sent and writes only what moved, under small numbers of its own: a
//! still frame writes nothing. A node the page shows has a parent and the
//! sibling it follows, so the page keeps one element per node in tree
//! order. Unnamed containers pass their children up. A change to a value
//! alone, on a node without the focus, waits for the next quarter of a
//! second: meters, load and position move the page four times a second
//! at most. The page acts back through [`Mirror::event`].

use std::collections::{HashMap, HashSet};

use egui::Event;
use egui::accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId, Role, Toggled, TreeId, TreeUpdate,
};

use crate::wire::{self, output};

/// What the page makes of a node.
pub mod kind {
    /// A named container.
    pub const GROUP: u32 = 0;
    /// A button; a pressed state when it has one.
    pub const BUTTON: u32 = 1;
    /// A check box or a switch.
    pub const CHECK: u32 = 2;
    /// One of a set of choices.
    pub const RADIO: u32 = 3;
    /// A tab, and the list that holds tabs.
    pub const TAB: u32 = 4;
    /// The list of tabs.
    pub const TABS: u32 = 5;
    /// A value in a range: a knob, a fader, a slider, a number.
    pub const RANGE: u32 = 6;
    /// A level that takes no focus.
    pub const METER: u32 = 7;
    /// A text field.
    pub const FIELD: u32 = 8;
    /// Text to read.
    pub const TEXT: u32 = 9;
    /// The status line, for the page's one live region.
    pub const STATUS: u32 = 10;
    /// A named dialog that contains controls.
    pub const DIALOG: u32 = 11;
    /// A named section that contains controls.
    pub const REGION: u32 = 12;
    /// A named figure, such as a preview graph.
    pub const FIGURE: u32 = 13;
}

/// Flags a node carries.
pub mod flag {
    /// Tab reaches it.
    pub const FOCUSABLE: u32 = 1;
    /// Shown but not usable.
    pub const DISABLED: u32 = 2;
    /// It has a pressed or checked state.
    pub const TOGGLES: u32 = 4;
    /// Pressed or checked.
    pub const ON: u32 = 8;
    /// The choice its set has.
    pub const SELECTED: u32 = 16;
}

/// What the page asks of a node: `id, action: u32, value: f64`.
pub mod act {
    /// Press it.
    pub const CLICK: u32 = 0;
    /// Give it the keyboard.
    pub const FOCUS: u32 = 1;
    /// Set its value to `value`.
    pub const SET: u32 = 2;
    /// One step up.
    pub const UP: u32 = 3;
    /// One step down.
    pub const DOWN: u32 = 4;
}

/// Milliseconds between the value-only changes the page gets.
const TICK_MS: f64 = 250.0;

/// A node as the page was last told it.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    parent: u32,
    after: u32,
    kind: u32,
    flags: u32,
    /// `x, y, width, height` in the page's pixels.
    rect: [f32; 4],
    /// `value, min, max, step`, NaN where the node has none, as bits so
    /// that a missing one equals itself.
    range: [u64; 4],
    name: String,
    value: String,
    tip: String,
}

impl Shown {
    /// Whether `self` differs from `was` in what a value change moves
    /// alone.
    fn moved_value_only(&self, was: &Self) -> bool {
        Self {
            value: was.value.clone(),
            range: was.range,
            ..self.clone()
        } == *was
    }
}

/// The page's copy of the tree, as last sent.
#[derive(Debug, Default)]
pub struct Mirror {
    numbers: HashMap<NodeId, u32>,
    nodes: HashMap<NodeId, (u32, Shown)>,
    root: Option<NodeId>,
    focus: u32,
    next: u32,
    /// When the last value-only changes went out.
    ticked: f64,
}

impl Mirror {
    /// Writes the changes `update` makes, at `now` milliseconds, as
    /// records into `out`, with the page's `pixels` a CSS pixel. Returns
    /// how long until held-back changes are due, when some are.
    pub fn write(
        &mut self,
        update: &TreeUpdate,
        now: f64,
        pixels: f64,
        out: &mut Vec<u8>,
    ) -> Option<f64> {
        let all: HashMap<NodeId, &Node> = update.nodes.iter().map(|(id, n)| (*id, n)).collect();
        self.root = update.tree.as_ref().map(|t| t.root).or(self.root);
        let root = self.root.filter(|r| all.contains_key(r))?;
        // The root's transform takes points to the device's pixels.
        let scale =
            (all.get(&root).and_then(|n| n.transform())).map_or(1.0, |t| t.as_coeffs()[0]) / pixels;
        let tick = now - self.ticked >= TICK_MS;
        let mut walk = Walk {
            all: &all,
            scale,
            waits: all.values().any(|n| n.is_modal()),
            seen: HashSet::new(),
            order: Vec::new(),
        };
        walk.children(root, 0, self);
        let (mut held, mut ticked) = (false, false);
        let mut changes = Vec::new();
        let placed: HashSet<NodeId> = walk.order.iter().map(|(id, _)| *id).collect();
        for (id, shown) in walk.order {
            let number = self.number(id);
            match self.nodes.get(&id) {
                Some((_, was)) if *was == shown => continue,
                Some((_, was))
                    if !tick
                        && id != update.focus
                        && shown.kind != kind::STATUS
                        && shown.moved_value_only(was) =>
                {
                    held = true;
                    continue;
                }
                Some((_, was)) => ticked |= shown.moved_value_only(was),
                None => {}
            }
            changes.push((number, shown.clone()));
            self.nodes.insert(id, (number, shown));
        }
        let mut gone: Vec<u32> = (self.nodes.iter())
            .filter(|(id, _)| !placed.contains(*id))
            .map(|(_, (n, _))| *n)
            .collect();
        confu_json::few::sort(&mut gone);
        self.nodes.retain(|id, _| placed.contains(id));
        self.numbers.retain(|id, _| walk.seen.contains(id));
        if !gone.is_empty() {
            wire::record(out, output::MIRROR_GONE, |b| {
                for n in &gone {
                    b.extend_from_slice(&n.to_le_bytes());
                }
            });
        }
        for (number, shown) in &changes {
            wire::record(out, output::MIRROR_NODE, |b| node(b, *number, shown));
        }
        let focus = self.nodes.get(&update.focus).map_or(0, |(n, _)| *n);
        if focus != self.focus {
            self.focus = focus;
            wire::record(out, output::MIRROR_FOCUS, |b| {
                b.extend_from_slice(&focus.to_le_bytes())
            });
        }
        if ticked {
            self.ticked = now;
        }
        held.then(|| (self.ticked + TICK_MS - now).max(0.0))
    }

    /// The event the page's `action` on node `id` makes, with `value` for
    /// [`act::SET`]; none for a node the page no longer has.
    pub fn event(&self, id: u32, action: u32, value: f64) -> Option<Event> {
        let (&target_node, _) = self.nodes.iter().find(|(_, (n, _))| *n == id)?;
        let (action, data) = match action {
            act::CLICK => (Action::Click, None),
            act::FOCUS => (Action::Focus, None),
            act::SET => (Action::SetValue, Some(ActionData::NumericValue(value))),
            act::UP => (Action::Increment, None),
            act::DOWN => (Action::Decrement, None),
            _ => return None,
        };
        Some(Event::AccessKitActionRequest(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node,
            data,
        }))
    }

    /// The page's number for `id`, kept while the node lives.
    fn number(&mut self, id: NodeId) -> u32 {
        *self.numbers.entry(id).or_insert_with(|| {
            self.next += 1;
            self.next
        })
    }
}

/// One frame's walk of the tree, in order.
struct Walk<'a> {
    all: &'a HashMap<NodeId, &'a Node>,
    scale: f64,
    /// Whether what comes next lies under an open sheet: the page then
    /// gets the sheet and the status line alone.
    waits: bool,
    seen: HashSet<NodeId>,
    order: Vec<(NodeId, Shown)>,
}

impl Walk<'_> {
    /// Shows the children of `id` under the page's node `parent`, after
    /// `after`. Returns the last one shown.
    fn children(&mut self, id: NodeId, parent: u32, mirror: &mut Mirror) -> u32 {
        let Some(node) = self.all.get(&id) else {
            return 0;
        };
        let mut after = 0;
        for &child in node.children() {
            after = self.node(child, parent, after, mirror);
        }
        after
    }

    /// Shows `id` under `parent` after `after`, or its children in its
    /// place. Returns the last node shown at this level.
    fn node(&mut self, id: NodeId, parent: u32, after: u32, mirror: &mut Mirror) -> u32 {
        let Some(node) = self.all.get(&id).copied() else {
            return after;
        };
        if node.is_hidden() || !self.seen.insert(id) {
            return after;
        }
        if self.waits && node.is_modal() {
            self.waits = false;
            let last = self.node_shown(id, node, (parent, after), mirror);
            self.waits = true;
            return last;
        }
        self.node_shown(id, node, (parent, after), mirror)
    }

    /// Shows `node`, or its children where it has no place on the page.
    fn node_shown(
        &mut self,
        id: NodeId,
        node: &Node,
        (parent, after): (u32, u32),
        mirror: &mut Mirror,
    ) -> u32 {
        let name = self.name(node);
        let kind = kind_of(node, !name.is_empty()).filter(|&k| !self.waits || k == kind::STATUS);
        let Some(kind) = kind else {
            // Passed through: its children stand in its place.
            let mut last = after;
            for &child in node.children() {
                last = self.node(child, parent, last, mirror);
            }
            return last;
        };
        let number = mirror.number(id);
        let flags = flags(node);
        let rect = node.bounds().map_or([0.0; 4], |b| {
            let s = self.scale;
            [b.x0 * s, b.y0 * s, b.width() * s, b.height() * s]
                .map(|v| (v * 2.0).round() as f32 / 2.0)
        });
        let range = [
            node.numeric_value(),
            node.min_numeric_value(),
            node.max_numeric_value(),
            node.numeric_value_step(),
        ]
        .map(|v| v.unwrap_or(f64::NAN).to_bits());
        let shown = Shown {
            parent,
            after,
            kind,
            flags,
            rect,
            range,
            name,
            value: node.value().unwrap_or_default().to_owned(),
            tip: node.description().unwrap_or_default().to_owned(),
        };
        self.order.push((id, shown));
        self.children(id, number, mirror);
        number
    }

    /// A node's name: its label, or the text of the node that labels it.
    fn name(&self, node: &Node) -> String {
        if let Some(label) = node.label() {
            return label.to_owned();
        }
        (node.labelled_by().first())
            .and_then(|by| self.all.get(by))
            .and_then(|n| n.value().or(n.label()))
            .unwrap_or_default()
            .to_owned()
    }
}

/// What the page makes of `node`, or none to pass its children up.
fn kind_of(node: &Node, named: bool) -> Option<u32> {
    Some(match node.role() {
        Role::Button | Role::DefaultButton | Role::Link => kind::BUTTON,
        Role::CheckBox | Role::Switch => kind::CHECK,
        Role::RadioButton => kind::RADIO,
        Role::Tab => kind::TAB,
        Role::TabList => kind::TABS,
        Role::Dialog => kind::DIALOG,
        Role::Region if named => kind::REGION,
        Role::Figure if named => kind::FIGURE,
        Role::Image if named && !node.children().is_empty() => kind::FIGURE,
        Role::Slider | Role::SpinButton | Role::ScrollBar => kind::RANGE,
        Role::Meter | Role::ProgressIndicator => kind::METER,
        Role::TextInput | Role::MultilineTextInput | Role::SearchInput | Role::ComboBox => {
            kind::FIELD
        }
        Role::Status | Role::Alert => kind::STATUS,
        Role::Label | Role::Paragraph | Role::Heading | Role::Image
            if named || node.value().is_some() =>
        {
            kind::TEXT
        }
        _ if node.supports_action(Action::Click) => kind::BUTTON,
        _ if node.supports_action(Action::Focus) || named => kind::GROUP,
        _ => return None,
    })
}

fn flags(node: &Node) -> u32 {
    let mut flags = 0;
    if node.supports_action(Action::Focus) {
        flags |= flag::FOCUSABLE;
    }
    if node.is_disabled() {
        flags |= flag::DISABLED;
    }
    if let Some(t) = node.toggled() {
        flags |= flag::TOGGLES;
        if t == Toggled::True {
            flags |= flag::ON;
        }
    }
    if node.is_selected() == Some(true) {
        flags |= flag::SELECTED;
    }
    flags
}

/// A node's record: `id, parent, after, kind, flags: u32`, `x, y, width,
/// height: f32`, `value, min, max, step: f64`, then its name, value text
/// and tip, each as `len: u32` and UTF-8.
fn node(b: &mut Vec<u8>, number: u32, s: &Shown) {
    for n in [number, s.parent, s.after, s.kind, s.flags] {
        b.extend_from_slice(&n.to_le_bytes());
    }
    for v in s.rect {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for v in s.range {
        b.extend_from_slice(&f64::from_bits(v).to_le_bytes());
    }
    for text in [&s.name, &s.value, &s.tip] {
        b.extend_from_slice(&(text.len() as u32).to_le_bytes());
        b.extend_from_slice(text.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::{Rect, TreeInfo};

    use super::*;

    /// A record the mirror wrote: `(kind, id, parent, after, name, value)`
    /// for a node, the ids for gone ones, the id for the focus.
    #[derive(Debug, PartialEq)]
    enum Rec {
        Node(u32, u32, u32, u32, String, String),
        Gone(Vec<u32>),
        Focus(u32),
    }

    fn read(bytes: &[u8]) -> Vec<Rec> {
        let (mut at, mut recs) = (0, Vec::new());
        let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        while at < bytes.len() {
            let kind = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
            let len = u32_at(bytes, at + 4) as usize;
            let b = &bytes[at + 8..at + 8 + len];
            recs.push(match kind {
                output::MIRROR_NODE => {
                    let mut i = 68;
                    let mut text = || {
                        let n = u32_at(b, i) as usize;
                        let t = String::from_utf8(b[i + 4..i + 4 + n].to_vec()).unwrap();
                        i += 4 + n;
                        t
                    };
                    let (name, value) = (text(), text());
                    Rec::Node(
                        u32_at(b, 12),
                        u32_at(b, 0),
                        u32_at(b, 4),
                        u32_at(b, 8),
                        name,
                        value,
                    )
                }
                output::MIRROR_GONE => Rec::Gone(b.chunks(4).map(|c| u32_at(c, 0)).collect()),
                output::MIRROR_FOCUS => Rec::Focus(u32_at(b, 0)),
                k => panic!("kind {k}"),
            });
            at += (8 + len).next_multiple_of(4);
        }
        recs
    }

    /// A tree: a window holding an unnamed pane that holds Play, a
    /// position readout and a fader, then the status line.
    fn tree(position: &str, level: f64, focus: u64, play: bool) -> TreeUpdate {
        let node = |role, label: Option<&str>, value: Option<&str>| {
            let mut n = Node::new(role);
            if let Some(l) = label {
                n.set_label(l);
            }
            if let Some(v) = value {
                n.set_value(v);
            }
            n.set_bounds(Rect::new(10.0, 20.0, 30.0, 40.0));
            n
        };
        let mut window = node(Role::Window, None, None);
        window.set_children(vec![NodeId(2), NodeId(6)]);
        window.set_transform(egui::accesskit::Affine::scale(2.0));
        let mut pane = node(Role::Pane, None, None);
        pane.set_children(if play {
            vec![NodeId(3), NodeId(4), NodeId(5)]
        } else {
            vec![NodeId(4), NodeId(5)]
        });
        let mut button = node(Role::Button, Some("Play"), None);
        button.add_action(Action::Focus);
        button.add_action(Action::Click);
        let mut fader = node(Role::Slider, Some("Level"), Some("-6 dB"));
        fader.set_numeric_value(level);
        fader.add_action(Action::Focus);
        let nodes = vec![
            (NodeId(1), window),
            (NodeId(2), pane),
            (
                NodeId(4),
                node(Role::Label, Some("Position"), Some(position)),
            ),
            (NodeId(5), fader),
            (NodeId(6), node(Role::Status, None, Some(""))),
        ];
        let mut update = TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(NodeId(1))),
            tree_id: TreeId::ROOT,
            focus: NodeId(focus),
        };
        if play {
            update.nodes.push((NodeId(3), button));
        }
        update
    }

    fn write(m: &mut Mirror, update: &TreeUpdate, now: f64) -> (Vec<Rec>, Option<f64>) {
        let mut out = Vec::new();
        let due = m.write(update, now, 1.0, &mut out);
        (read(&out), due)
    }

    /// Text is written whole and lies boxed on the page, so controls in it
    /// would go, or lie beside where they show.
    #[test]
    fn a_picture_that_holds_controls_is_a_figure() {
        let mut picture = Node::new(Role::Image);
        picture.set_label("Wave");
        assert_eq!(kind_of(&picture, true), Some(kind::TEXT));
        picture.set_children(vec![NodeId(2)]);
        assert_eq!(kind_of(&picture, true), Some(kind::FIGURE));
    }

    /// Tab and a screen reader stay in an open sheet: what waits under it
    /// is off the page until it closes. The status line still speaks.
    #[test]
    fn under_a_sheet_the_page_holds_the_sheet_alone() {
        let mut m = Mirror::default();
        let names = |recs: &[Rec]| -> Vec<String> {
            (recs.iter())
                .filter_map(|r| match r {
                    Rec::Node(_, _, _, _, name, _) => Some(name.clone()),
                    _ => None,
                })
                .collect()
        };
        let mut open = tree("1.1", 0.5, 1, true);
        let mut close = Node::new(Role::Button);
        close.set_label("Close");
        let mut sheet = Node::new(Role::Dialog);
        sheet.set_label("Settings");
        sheet.set_modal();
        sheet.set_children(vec![NodeId(8)]);
        open.nodes[0]
            .1
            .set_children(vec![NodeId(2), NodeId(7), NodeId(6)]);
        open.nodes.extend([(NodeId(7), sheet), (NodeId(8), close)]);
        write(&mut m, &tree("1.1", 0.5, 1, true), 0.0);
        let (sent, _) = write(&mut m, &open, 16.0);
        assert_eq!(names(&sent), ["Settings", "Close", ""]);
        assert_eq!(sent[0], Rec::Gone(vec![1, 2, 3]));
        let (back, _) = write(&mut m, &tree("1.1", 0.5, 1, true), 32.0);
        assert_eq!(names(&back), ["Play", "Position", "Level", ""]);
    }

    #[test]
    fn the_page_gets_the_tree_in_order_then_only_what_moved() {
        let mut m = Mirror::default();
        let node = |kind, id, parent, after, name: &str, value: &str| {
            Rec::Node(kind, id, parent, after, name.into(), value.into())
        };
        let (first, _) = write(&mut m, &tree("1.1", 0.5, 1, true), 0.0);
        // The window and its pane pass their children up.
        assert_eq!(
            first,
            [
                node(kind::BUTTON, 1, 0, 0, "Play", ""),
                node(kind::TEXT, 2, 0, 1, "Position", "1.1"),
                node(kind::RANGE, 3, 0, 2, "Level", "-6 dB"),
                node(kind::STATUS, 4, 0, 3, "", ""),
            ]
        );
        assert_eq!(
            write(&mut m, &tree("1.1", 0.5, 1, true), 16.0),
            (vec![], None),
            "still"
        );
        // Its bounds are in the page's CSS pixels: at two pixels a point
        // and four a CSS pixel, a point is half a CSS pixel.
        let mut out = Vec::new();
        Mirror::default().write(&tree("1.1", 0.5, 1, true), 0.0, 4.0, &mut out);
        let x = f32::from_le_bytes(out[8 + 20..8 + 24].try_into().unwrap());
        assert_eq!(x, 5.0);
        // The focus goes to the fader.
        assert_eq!(
            write(&mut m, &tree("1.1", 0.5, 5, true), 32.0).0,
            [Rec::Focus(3)]
        );
        // A position moving alone waits for the quarter second, and asks
        // for a frame then.
        let (held, due) = write(&mut m, &tree("1.2", 0.5, 5, true), 48.0);
        assert_eq!((held, due), (vec![], Some(250.0 - 48.0)));
        let (sent, due) = write(&mut m, &tree("1.2", 0.5, 5, true), 250.0);
        assert_eq!(
            (sent, due),
            (vec![node(kind::TEXT, 2, 0, 1, "Position", "1.2")], None)
        );
        // The focused fader's own value goes at once.
        let (sent, _) = write(&mut m, &tree("1.2", 0.7, 5, true), 260.0);
        assert_eq!(sent, [node(kind::RANGE, 3, 0, 2, "Level", "-6 dB")]);
        // Play goes: the page drops it, and what followed it moves up.
        let (sent, _) = write(&mut m, &tree("1.2", 0.7, 5, false), 600.0);
        assert_eq!(
            sent,
            [
                Rec::Gone(vec![1]),
                node(kind::TEXT, 2, 0, 0, "Position", "1.2")
            ]
        );
        // The page's numbers act on the nodes they name.
        let Some(Event::AccessKitActionRequest(r)) = m.event(3, act::SET, 0.25) else {
            panic!("an action");
        };
        assert_eq!((r.action, r.target_node), (Action::SetValue, NodeId(5)));
        assert_eq!(r.data, Some(ActionData::NumericValue(0.25)));
        assert!(m.event(1, act::CLICK, 0.0).is_none(), "gone");
        assert!(m.event(3, 99, 0.0).is_none(), "no such action");
    }
}
