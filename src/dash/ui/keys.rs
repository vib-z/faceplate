//! Every key the dashboard answers, in one table. The help overlay prints
//! it, the footer takes its hints from it, and the command palette offers
//! the commands it can press. A new dashboard-wide key gets a row here; a
//! key that only one kind of panel answers goes in `local_keys`.

use crossterm::event::KeyCode;

use super::Dash;
use crate::dash::spec::Kind;

pub(super) struct Binding {
    /// As help prints it.
    pub keys: &'static str,
    pub what: &'static str,
    /// The key the command palette presses for it. `None` for keys that
    /// need a target, such as arrows or the wheel.
    pub press: Option<KeyCode>,
    /// The footer hint and its rank: a short footer drops the highest rank
    /// first.
    pub hint: Option<(&'static str, u8)>,
}

const fn row(keys: &'static str, what: &'static str) -> Binding {
    Binding {
        keys,
        what,
        press: None,
        hint: None,
    }
}

const fn cmd(keys: &'static str, what: &'static str, key: KeyCode) -> Binding {
    Binding {
        keys,
        what,
        press: Some(key),
        hint: None,
    }
}

pub(super) const BINDINGS: &[Binding] = &[
    row("Tab, Shift-Tab", "move between panels (or click one)"),
    cmd(
        "z",
        "zoom the focused panel to the whole pane (or double-click its title); z or Esc goes back",
        KeyCode::Char('z'),
    ),
    cmd(
        "m",
        "open the next folded panel (or click its name on the more line)",
        KeyCode::Char('m'),
    ),
    Binding {
        hint: Some((": commands", 4)),
        ..cmd(
            ":  or  Ctrl-P",
            "commands: find a panel, an action or a key by name",
            KeyCode::Char(':'),
        )
    },
    row(
        "↑ ↓ ← →  j k h l",
        "select a bar, slice, point or row (or click it)",
    ),
    row(
        "PgUp PgDn Home End",
        "move the selection a page, or to either end",
    ),
    row("/", "filter the focused panel, where it lists items"),
    row(
        "1-9",
        "go to page N, when the dashboard has pages (a spec action on the digit wins)",
    ),
    cmd(
        "Enter",
        "details of the selected item: [ ] walk the rows, c copies",
        KeyCode::Enter,
    ),
    row("pointer", "hover shows the exact value"),
    row("wheel", "scroll the panel under the pointer"),
    cmd(
        "r  or  ⟳ refresh",
        "refresh every source",
        KeyCode::Char('r'),
    ),
    cmd(
        "R",
        "refresh the focused panel's source",
        KeyCode::Char('R'),
    ),
    cmd("@", "messages: every toast so far", KeyCode::Char('@')),
    Binding {
        hint: Some(("? help", 1)),
        ..cmd("?", "this list", KeyCode::Char('?'))
    },
    Binding {
        hint: Some(("q quit", 2)),
        ..cmd("q", "quit (Esc only backs out)", KeyCode::Char('q'))
    },
];

impl Dash {
    /// Keys the focused panel answers beyond the table above, for help. A
    /// new kind with keys of its own adds an arm.
    pub(super) fn local_keys(&self, i: usize) -> Vec<(&'static str, &'static str)> {
        let mut keys = self.core_keys(i);
        keys.extend(self.chart_keys(i));
        keys.extend(self.block_keys(i));
        keys.extend(self.card_keys(i));
        keys.extend(self.motion2_keys(i));
        keys
    }

    fn core_keys(&self, i: usize) -> Vec<(&'static str, &'static str)> {
        match self.dash.panels.get(i).map(|p| p.kind) {
            Some(Kind::Table | Kind::List) => vec![
                ("↑ ↓", "select a row"),
                ("PgUp PgDn", "a page of rows"),
                ("Enter", "the selected row, every field"),
            ],
            Some(Kind::Bar | Kind::Pie | Kind::Line | Kind::Sparkline) => vec![
                (
                    "← →",
                    "select a bar, slice or point; its value shows on the edge",
                ),
                ("Enter", "the rows behind it"),
            ],
            Some(Kind::Toggle) if self.flips(i) => vec![("space", "flip the selected switch (asks first)")],
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::BINDINGS;

    #[test]
    fn help_never_says_esc_quits() {
        let q = BINDINGS.iter().find(|b| b.keys == "q").unwrap();
        assert!(!q.what.contains("Esc too"), "{}", q.what);
    }
}
