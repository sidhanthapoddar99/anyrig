//! What the screen knows. [`App::take`] is the only place where that changes. It reads no file and no
//! clock, and drawing changes nothing.

mod act;
mod can;
pub(crate) mod edit;
pub(crate) mod keys;
pub(crate) mod level;
mod mouse;
pub(crate) mod msg;
mod settle;
pub(crate) mod work;

use std::collections::BTreeMap;

use anyrig_config::Project;
use anyrig_inventory::view::{SettingView, Snapshot};
use anyrig_pages::{Page, SECTIONS, Section};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::Times,
};
use crossterm::event::{KeyCode, KeyModifiers};
use jiff::{Timestamp, tz::TimeZone};
use serde_json::Value;

use self::{
    edit::{Dialog, Stage, What},
    keys::Place,
    level::Level,
    msg::{Effect, Msg},
    settle::Shown,
    work::{Desk, boxes},
};
use crate::{
    pages::{jobs, settings},
    shell::layout::is_narrow,
    theme::{Depth, Ground, Role, Theme},
};

/// The setting that the terminal UI follows while the person still moves over its words.
const THEME: &str = "tui.theme";

/// What the terminal can do, asked once at the start.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Terminal {
    pub(crate) depth: Depth,
    /// Its own background, when it said so.
    pub(crate) ground: Option<Ground>,
    pub(crate) size: (u16, u16),
}

pub(crate) struct App {
    terminal: Terminal,
    zone: TimeZone,
    pub(crate) now: Timestamp,
    pub(crate) snapshot: Option<Box<Snapshot>>,
    /// Why the last try to read failed. The old numbers stay.
    pub(crate) failure: Option<Refusal>,
    pub(crate) section: usize,
    /// The page that is open in each section.
    tabs: Vec<usize>,
    /// Whether the menu has the keys, and not the page.
    pub(crate) in_menu: bool,
    /// The levels of each page that was opened. There is always one, the page itself.
    levels: BTreeMap<(usize, usize), Vec<Level>>,
    pub(crate) searching: bool,
    pub(crate) dialog: Option<Dialog>,
    /// The setting whose change is on its way.
    saving: Option<&'static str>,
    /// The colours that the person looks at before choosing them.
    preview: Option<String>,
    /// The last thing that was done, in a sentence.
    pub(crate) said: Option<String>,
    pub(crate) mouse_at: Option<(u16, u16)>,
    mouse_on: bool,
    /// Where the click was that opened the question on the screen.
    asked_by: Option<(u16, u16)>,
    /// What the person starts, extends and ends.
    pub(crate) desk: Desk,
    /// Where the person was before they asked for help.
    before_help: Option<usize>,
    pub(crate) shown: Shown,
    changed: bool,
}

impl App {
    pub(crate) fn new(
        terminal: Terminal,
        zone: TimeZone,
        now: Timestamp,
        (section, page): (usize, usize),
        // What the keys of this screen's requests begin with.
        seed: String,
    ) -> Self {
        let mut tabs = vec![0; SECTIONS.len()];
        tabs[section] = page;
        let mut app = Self {
            terminal,
            zone,
            now,
            snapshot: None,
            failure: None,
            section,
            tabs,
            // A slim menu shows no names, so a person who asked for no page sees them first.
            in_menu: is_narrow(terminal.size.0) && (section, page) == (0, 0),
            levels: BTreeMap::new(),
            searching: false,
            dialog: None,
            saving: None,
            preview: None,
            said: None,
            mouse_at: None,
            mouse_on: false,
            asked_by: None,
            desk: Desk::new(seed, now),
            before_help: None,
            shown: Shown::default(),
            changed: true,
        };
        app.settle();
        app
    }

    /// Takes one message and gives back what has to be done outside.
    pub(crate) fn take(&mut self, msg: Msg) -> Vec<Effect> {
        let mut effects = match msg {
            Msg::Tick(now) => {
                // The screen shows whole seconds.
                if now.as_second() == self.now.as_second() {
                    return Vec::new();
                }
                self.now = now;
                self.keep_the_price()
            }
            Msg::Zone(zone) => {
                self.zone = zone;
                Vec::new()
            }
            Msg::Resized(width, height) => {
                self.terminal.size = (width, height);
                self.mouse_at = None;
                Vec::new()
            }
            Msg::Key(event) => match keys::read(self, event) {
                Some(act) => self.act(act),
                None => {
                    if let (KeyCode::Char(c), false) =
                        (event.code, event.modifiers.contains(KeyModifiers::CONTROL))
                    {
                        self.write(&c.to_string())
                    } else {
                        Vec::new()
                    }
                }
            },
            // A paste is text and never a row of keys, so it does nothing where nothing is typed.
            Msg::Paste(text) => self.write(&text),
            Msg::Mouse(event) => match self.mouse(event) {
                Some(effects) => effects,
                None => return Vec::new(),
            },
            Msg::Read(read) => {
                let mut effects = self.read(read);
                effects.extend(self.look_at_own());
                effects
            }
            Msg::Changed(result) => self.finish(result),
            Msg::Jobs(jobs) => {
                self.desk.jobs = jobs;
                Vec::new()
            }
            Msg::Heard { number, answer } => self.heard(number, *answer),
        };
        self.changed = true;
        self.settle();
        // A page that shows what the providers say asks them once, when it is opened first.
        effects.extend(self.look(false));
        if let Some(open) = self.level().and_then(|level| level.item.clone()) {
            self.desk.is_seen(&open);
        }
        effects
    }

    /// Whether anything is new since the last time this was asked.
    pub(crate) const fn take_changed(&mut self) -> bool {
        std::mem::replace(&mut self.changed, false)
    }

    fn read(&mut self, read: Result<Box<Snapshot>, Refusal>) -> Vec<Effect> {
        let mut is_narrowed = false;
        match read {
            Err(refusal) => self.failure = Some(refusal),
            Ok(new) => {
                self.failure = None;
                // A read that began before a change can end after it.
                let is_older = |old: &Snapshot| new.read_at < old.read_at;
                if !self.snapshot.as_deref().is_some_and(is_older) {
                    let before = self.snapshot.as_deref().map(narrowed);
                    is_narrowed = before.is_some_and(|before| before != narrowed(&new));
                    let servers = new.servers.iter().filter(|server| server.open);
                    let open: Vec<_> = servers.map(|server| server.id.as_str()).collect();
                    self.desk.picked.retain(|id| open.contains(&id.as_str()));
                    self.snapshot = Some(new);
                }
            }
        }
        let mut effects = if is_narrowed && self.is_on_the_form() {
            // The price stood there under another project file, or under none.
            self.ask_for_the_price()
        } else {
            Vec::new()
        };
        let wanted = self.setting("tui.mouse").is_some_and(|it| it.value == true);
        if wanted != self.mouse_on {
            self.mouse_on = wanted;
            self.mouse_at = None;
            effects.push(Effect::Mouse(wanted));
        }
        effects
    }

    /// Text that was typed or pasted. It counts only where text is asked for.
    fn write(&mut self, text: &str) -> Vec<Effect> {
        let text = anyrig_types::words::clean(text);
        if let Some(effects) = self.write_here(&text) {
            return effects;
        }
        match self.place() {
            Place::Search => {
                self.level_mut().find.push_str(&text);
            }
            Place::Input => {
                if let Some(Dialog::Edit(edit)) = &mut self.dialog
                    && let What::Text(old) = &mut edit.what
                {
                    if std::mem::take(&mut edit.marked) {
                        old.clear();
                    }
                    old.push_str(&text);
                    edit.refusal = None;
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// Which part of the screen has the keys.
    pub(crate) fn place(&self) -> Place {
        if self.shown.layout.is_small {
            return Place::Small;
        }
        let of = |stage, open| match stage {
            boxes::Stage::Open => open,
            boxes::Stage::Asking => Place::Question,
            boxes::Stage::Sent => Place::Saving,
        };
        match &self.dialog {
            Some(Dialog::Notice(_)) => Place::Notice,
            Some(Dialog::Stop { .. } | Dialog::Leave | Dialog::Pay(_)) => Place::Question,
            Some(Dialog::Sure(sure)) => of(sure.stage, Place::Question),
            Some(Dialog::Longer(longer)) => of(longer.stage, Place::Input),
            Some(Dialog::Ending(ending)) => of(ending.stage, Place::Input),
            Some(Dialog::Kept(its)) => of(its.stage, Place::Input),
            Some(Dialog::Choose(choose)) if choose.typed.is_some() => Place::Lookup,
            Some(Dialog::Choose(_)) => Place::Choice,
            Some(Dialog::Edit(edit)) => match (edit.stage, &edit.what) {
                (Stage::Saving, _) => Place::Saving,
                (Stage::Asking, _) => Place::Question,
                (Stage::Open, What::Text(_)) => Place::Input,
                (Stage::Open, _) => Place::Choice,
            },
            None if self.searching => Place::Search,
            None if self.desk.form.typing.is_some() => Place::Field,
            None if self.in_menu => Place::Menu,
            None => Place::Page,
        }
    }

    pub(crate) fn section(&self) -> &'static Section {
        &SECTIONS[self.section]
    }

    /// The number of the page that is open in the section.
    pub(crate) fn tab(&self) -> usize {
        self.tabs[self.section]
    }

    pub(crate) fn page(&self) -> &'static Page {
        &self.section().pages[self.tab()]
    }

    fn here(&self) -> (usize, usize) {
        (self.section, self.tab())
    }

    pub(crate) fn level(&self) -> Option<&Level> {
        self.levels.get(&self.here())?.last()
    }

    fn level_mut(&mut self) -> &mut Level {
        let here = self.here();
        let levels = self.levels.entry(here).or_default();
        if levels.is_empty() {
            levels.push(Level::default());
        }
        let last = levels.len() - 1;
        &mut levels[last]
    }

    pub(crate) fn setting(&self, key: &str) -> Option<&SettingView> {
        let fields = &self.snapshot.as_ref()?.settings.fields;
        fields.iter().find(|setting| setting.field.key == key)
    }

    /// The setting in the selected row.
    pub(crate) fn selected_setting(&self) -> Option<&SettingView> {
        if self.section().id != "settings" {
            return None;
        }
        let height = usize::from(self.shown.layout.body.height);
        self.setting(self.level()?.seen(&self.shown.main, height)?)
    }

    pub(crate) fn theme(&self) -> Theme {
        let set = self
            .setting(THEME)
            .and_then(|setting| setting.value.as_str());
        let ground = match self.preview.as_deref().or(set) {
            Some("light") => Ground::Light,
            Some("dark") => Ground::Dark,
            _ => self.terminal.ground.unwrap_or(Ground::Dark),
        };
        Theme {
            ground,
            depth: self.terminal.depth,
        }
    }

    pub(crate) fn times(&self) -> Times {
        let clock = self.setting("tui.clock").map(|setting| &setting.value);
        Times {
            zone: self.zone.clone(),
            twelve_hours: clock == Some(&Value::from("12-hour")),
        }
    }

    /// The footer's words about the last thing that was done, and what they mean.
    pub(crate) fn message(&self) -> Option<(String, Role)> {
        if let (Some(failure), Some(_)) = (&self.failure, &self.snapshot) {
            let words = format!("▲ These numbers are old. {}", failure.message);
            return Some((words, Role::Bad));
        }
        if let Some(words) = &self.said {
            return Some((words.clone(), Role::Dim));
        }
        let level = self.level().and_then(|level| level.item.as_deref());
        let job = self.desk.news()?;
        // Its own page says all of it.
        let is_open = level.and_then(|row| self.desk.job(row)) == Some(job);
        (!is_open).then(|| jobs::news(job))
    }

    fn finish(&mut self, result: Result<Result<Box<Snapshot>, Refusal>, Refusal>) -> Vec<Effect> {
        let key = self.saving.take();
        let dialog = self.dialog.take();
        match (result, dialog) {
            (Ok(read), _) => {
                let effects = self.read(read);
                self.preview = None;
                self.said = key.and_then(|key| self.setting(key)).map(settings::changed);
                effects
            }
            (Err(refusal), Some(Dialog::Edit(mut edit))) if !matches!(edit.what, What::Set(_)) => {
                edit.stage = Stage::Open;
                edit.refusal = Some(refusal);
                self.dialog = Some(Dialog::Edit(edit));
                Vec::new()
            }
            (Err(refusal), _) => {
                self.dialog = Some(Dialog::Notice(refusal));
                Vec::new()
            }
        }
    }
}

/// What of the project file changes a start: the file in force, or what is wrong with it.
fn narrowed(snapshot: &Snapshot) -> (Option<Project>, Vec<Refusal>) {
    let wrong = snapshot.problems.iter().map(|problem| &problem.refusal);
    let wrong = wrong.filter(|why| why.cause == Cause::Project).cloned();
    (snapshot.project.clone(), wrong.collect())
}
