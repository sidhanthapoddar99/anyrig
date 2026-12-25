//! A window without a terminal: it takes numbers and keys, and gives back what a person would see.

use anyrig_config::Kind;
use anyrig_inventory::view::Snapshot;
use anyrig_pages::SECTIONS;
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use jiff::tz::TimeZone;
use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::{Value, json};

use super::samples;
use crate::{
    app::{
        App, Terminal,
        msg::{Effect, Msg},
        work::Answer,
    },
    events::place,
    shell,
    theme::{Depth, Ground},
};

pub(crate) struct Stage {
    pub(crate) app: App,
    /// What the page asked for when it opened.
    pub(crate) began: Vec<Effect>,
    size: (u16, u16),
}

impl Stage {
    /// A dark window with every colour, on the page at this address.
    pub(crate) fn new(snapshot: Snapshot, size: (u16, u16), page: &str) -> Self {
        Self::with(Some(snapshot), size, page, (Depth::Full, None))
    }

    pub(crate) fn with(
        snapshot: Option<Snapshot>,
        size: (u16, u16),
        page: &str,
        (depth, ground): (Depth, Option<Ground>),
    ) -> Self {
        let terminal = Terminal {
            depth,
            ground,
            size,
        };
        let place = place(page).expect("a page");
        let mut app = App::new(
            terminal,
            TimeZone::UTC,
            samples::now(),
            place,
            "k".to_owned(),
        );
        let read = snapshot.map(|snapshot| app.take(Msg::Read(Ok(Box::new(snapshot)))));
        Self {
            app,
            began: read.unwrap_or_default(),
            size,
        }
    }

    /// Gives the answer to what the page asked when it was opened.
    pub(crate) fn hears(&mut self, answer: Answer) {
        let number = self.began.iter().find_map(|effect| match effect {
            Effect::Ask { number, .. } => Some(*number),
            _ => None,
        });
        self.app.take(Msg::Heard {
            number: number.expect("a question"),
            answer: Box::new(answer),
        });
    }

    pub(crate) fn key(&mut self, code: KeyCode) -> Vec<Effect> {
        let event = KeyEvent::new(code, KeyModifiers::NONE);
        let effects = self.app.take(Msg::Key(event));
        for effect in &effects {
            if let Effect::Change { key, value } = effect {
                self.answer(key, value);
            }
        }
        effects
    }

    /// Makes the change as the config would, unless the value is of a kind that it refuses.
    fn answer(&mut self, key: &str, value: &Value) {
        let mut snapshot = self.app.snapshot.clone().expect("a snapshot");
        let mut fields = snapshot.settings.fields.iter_mut();
        let field = fields.find(|it| it.field.key == key).expect("a setting");
        let new = match (field.field.kind, value) {
            (_, Value::Null) => Some(field.default.clone()),
            (Kind::Dollars, Value::String(text)) => Usd::parse(text).map(|it| json!(it.micros())),
            (Kind::Hours { most }, value) => {
                let hours = value
                    .as_u64()
                    .filter(|it| (1..=u64::from(most)).contains(it));
                hours.map(|it| json!(it))
            }
            (Kind::Minutes { least, most }, value) => {
                let minutes = value
                    .as_u64()
                    .filter(|it| (u64::from(least)..=u64::from(most)).contains(it));
                minutes.map(|it| json!(it))
            }
            (_, value) => Some(value.clone()),
        };
        let done = match new {
            Some(new) => {
                field.value = new;
                field.line = (!value.is_null()).then_some(12);
                Ok(Ok(snapshot))
            }
            None => Err(Refusal::new(
                Cause::Usage,
                format!("{key} does not take {value}"),
                "Give another value",
            )),
        };
        self.app.take(Msg::Changed(done));
    }

    /// Letters one after the other.
    pub(crate) fn keys(&mut self, letters: &str) -> Vec<Effect> {
        let effects = letters.chars().map(|c| self.key(KeyCode::Char(c)));
        effects.collect::<Vec<_>>().concat()
    }

    pub(crate) fn mouse(&mut self, kind: MouseEventKind, (x, y): (u16, u16)) -> Vec<Effect> {
        self.app.take(Msg::Mouse(MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        }))
    }

    /// Clicks on the first place where these words stand.
    pub(crate) fn click(&mut self, words: &str) -> Vec<Effect> {
        let at = self.find(words);
        self.mouse(MouseEventKind::Down(MouseButton::Left), at)
    }

    pub(crate) fn find(&self, words: &str) -> (u16, u16) {
        let text = self.text();
        let found = text.lines().enumerate().find_map(|(y, line)| {
            let at = line.find(words)?;
            Some((line[..at].chars().count(), y))
        });
        let (x, y) = found.unwrap_or_else(|| panic!("no “{words}” in\n{text}"));
        (
            u16::try_from(x).expect("a column"),
            u16::try_from(y).expect("a row"),
        )
    }

    pub(crate) fn buffer(&self) -> Buffer {
        let mut buffer = Buffer::empty(Rect::new(0, 0, self.size.0, self.size.1));
        shell::draw(&self.app, &mut buffer);
        buffer
    }

    /// The window as text, without the spaces at the ends of the lines.
    pub(crate) fn text(&self) -> String {
        let buffer = self.buffer();
        let width = usize::from(self.size.0);
        let mut text = String::new();
        for row in buffer.content().chunks(width) {
            let mut skip = 0;
            let mut line = String::new();
            for cell in row {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                line.push_str(cell.symbol());
                skip = crate::text::width(cell.symbol()).saturating_sub(1);
            }
            text.push_str(line.trim_end());
            text.push('\n');
        }
        text
    }

    pub(crate) fn selected(&self) -> String {
        let level = self.app.level().expect("a level");
        level.selected.clone().unwrap_or_default()
    }

    pub(crate) fn has(&self, words: &str) -> bool {
        self.text().contains(words)
    }

    /// Fails with the whole window when the words are not there.
    #[track_caller]
    pub(crate) fn shows(&self, words: &str) {
        assert!(self.has(words), "no “{words}” in\n{}", self.text());
    }
}

/// The address of every page.
pub(crate) fn addresses() -> impl Iterator<Item = String> {
    SECTIONS.iter().flat_map(|section| {
        let pages = section.pages.iter();
        pages.map(|page| format!("{}/{}", section.id, page.id))
    })
}
