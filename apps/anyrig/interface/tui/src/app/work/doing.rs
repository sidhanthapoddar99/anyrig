//! What the keys do on the form, on a server and on the work that goes on.

use anyrig_actions::{
    form::Field,
    jobs::{Job, Kind, State},
};
use anyrig_inventory::view::ServerView;
use anyrig_types::{id::RecordId, words::clean};

use super::{
    Ask, BUTTON,
    boxes::{Ending, Longer, Stage, Sure},
    row_of,
};
use crate::{
    app::{App, edit::Dialog, keys::Act, msg::Effect},
    pages::groups,
};

/// The page of the form.
const FORM: (&str, &str) = ("servers", "start");

impl App {
    pub(in crate::app) fn is_on_the_form(&self) -> bool {
        (self.section().id, self.page().id) == FORM
            && self.level().is_some_and(|level| level.item.is_none())
    }

    /// The row that the keys act on, when it can be seen.
    pub(super) fn row(&self) -> Option<&str> {
        let level = self.level()?;
        if let Some(item) = &level.item {
            return Some(item);
        }
        level.seen(&self.shown.main, usize::from(self.shown.layout.body.height))
    }

    /// The field of the form that is selected.
    pub(crate) fn field(&self) -> Option<Field> {
        let row = self.row().filter(|_| self.is_on_the_form())?;
        Field::ALL.into_iter().find(|field| row_of(*field) == row)
    }

    pub(crate) fn can_start(&self) -> bool {
        self.is_on_the_form() && self.row() == Some(BUTTON) && self.desk.form.ready().is_some()
    }

    /// The open server that is selected or opened, when this computer asked for it. Nothing else can be
    /// changed or ended from here.
    pub(super) fn server(&self) -> Option<&ServerView> {
        let row = self.row()?;
        let mut servers = self.snapshot.as_ref()?.servers.iter();
        servers.find(|server| server.id.as_str() == row && server.open && server.mine)
    }

    pub(crate) fn can_end(&self) -> bool {
        !self.wanted_ends().is_empty()
    }

    /// Only a server that has proved its end, and has not reached it, can get a later one.
    pub(crate) fn can_run_longer(&self) -> bool {
        self.server()
            .and_then(|server| server.proved_end)
            .is_some_and(|end| end > self.now)
    }

    pub(crate) fn can_pick(&self) -> bool {
        self.server().is_some() && self.level().is_some_and(|level| level.item.is_none())
    }

    /// The servers that were picked, or else the one that is selected, or those of the group that is. An opened one
    /// is meant alone.
    pub(super) fn wanted_ends(&self) -> Vec<RecordId> {
        let is_list = self.level().is_some_and(|level| level.item.is_none());
        let is_shown = self
            .shown
            .main
            .rows()
            .any(|(row, _)| self.desk.picked.contains(row));
        if is_list && is_shown {
            let ids = self.desk.picked.iter();
            return ids.filter_map(|id| id.parse().ok()).collect();
        }
        if let Some(group) = self.group() {
            return group;
        }
        self.server()
            .map(|server| server.id.clone())
            .into_iter()
            .collect()
    }

    /// The servers of the group that is selected or opened, as far as this computer can end them.
    fn group(&self) -> Option<Vec<RecordId>> {
        let snapshot = self.snapshot.as_ref()?;
        let group = groups::find(self.row()?, snapshot)?;
        let can_end =
            |server: &&ServerView| server.open && server.mine && group.servers.contains(&server.id);
        let its = snapshot.servers.iter().filter(can_end);
        Some(its.map(|server| server.id.clone()).collect())
    }

    pub(super) fn job(&self) -> Option<&Job> {
        self.desk.job(self.row()?)
    }

    pub(crate) fn can_stop(&self) -> bool {
        self.job()
            .is_some_and(|job| job.kind == Kind::Start && job.state == State::Running)
    }

    pub(crate) fn can_forget(&self) -> bool {
        self.job().is_some_and(|job| !job.state.is_at_work())
    }

    /// A key that begins something. Nothing starts, extends or ends here: each opens a box first.
    pub(in crate::app) fn begin(&mut self, act: Act) -> Vec<Effect> {
        if matches!(act, Act::Longer | Act::End)
            && let Some(effects) = self.begin_kept(act)
        {
            return effects;
        }
        match act {
            Act::Fill if self.can_start() => self.ask_for_the_start(),
            Act::Fill => return self.fill(),
            Act::Mark => {
                if let Some(id) = self.server().map(|server| server.id.to_string())
                    && !self.desk.picked.remove(&id)
                {
                    self.desk.picked.insert(id);
                }
            }
            Act::Longer => {
                let its = |server: &ServerView| {
                    let pays = (server.account.clone(), server.project.clone());
                    (server.id.clone(), clean(&server.name), pays)
                };
                if let Some((id, name, (account, project))) = self.server().map(its) {
                    self.dialog = Some(Dialog::Longer(Box::new(Longer {
                        key: self.desk.key(),
                        id,
                        name,
                        account,
                        project,
                        time: String::new(),
                        quote: None,
                        wrong: None,
                        waits_for: None,
                        stage: Stage::Open,
                    })));
                }
            }
            Act::End => return self.ask_for_the_word(),
            Act::Stop => {
                if let Some(job) = self.job() {
                    let (key, title) = (job.key.clone(), job.title.clone());
                    self.dialog = Some(Dialog::Stop { key, title });
                }
            }
            Act::Forget => {
                if let Some(key) = self.job().map(|job| job.key.clone()) {
                    self.close();
                    return vec![self.asks(Ask::Forget(key))];
                }
            }
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn asks(&mut self, ask: Ask) -> Effect {
        let number = self.desk.number();
        Effect::Ask {
            number,
            ask: Box::new(ask),
        }
    }

    pub(super) fn ask_for_the_start(&mut self) {
        if let Some(quote) = self.desk.form.ready().cloned() {
            self.dialog = Some(Dialog::Sure(Box::new(Sure {
                key: self.desk.key(),
                quote,
                stage: Stage::Open,
            })));
        }
    }

    pub(super) fn ask_for_the_word(&mut self) -> Vec<Effect> {
        let ids = self.wanted_ends();
        if ids.is_empty() {
            return Vec::new();
        }
        let number = self.desk.number();
        self.dialog = Some(Dialog::Ending(Box::new(Ending {
            key: self.desk.key(),
            ids: ids.clone(),
            typed: String::new(),
            quote: None,
            refusal: None,
            waits_for: Some(number),
            stage: Stage::Open,
        })));
        let ask = Ask::QuoteEnd(ids);
        vec![Effect::Ask {
            number,
            ask: Box::new(ask),
        }]
    }
}
