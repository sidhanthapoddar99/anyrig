//! What a person answers in a box, and what the engine says to the questions that went out.

use anyrig_actions::{form::Wrong, jobs::Job};
use anyrig_types::cause::Refusal;

use super::{
    Answer, Ask, JOB,
    boxes::{Longer, Stage},
};
use crate::app::{App, edit::Dialog, keys::Act, level::Level, msg::Effect};

impl App {
    /// A key in a box of this module.
    pub(in crate::app) fn answer_box(&mut self, act: Act, dialog: Dialog) -> Vec<Effect> {
        let number = self.desk.number();
        match (act, dialog) {
            (Act::Keep, Dialog::Choose(choose)) => {
                let Some(value) = choose.value() else {
                    // A need that nothing has. The box stays, so that the person can correct it.
                    self.dialog = Some(Dialog::Choose(choose));
                    return Vec::new();
                };
                return self.set(choose.field, value);
            }
            (Act::Keep, Dialog::Sure(mut sure)) => {
                sure.stage = Stage::Sent;
                let ask = Ask::Start {
                    key: sure.key.clone(),
                    form: match &sure.quote.form {
                        Some(filled) => filled.clone(),
                        None => self.desk.form.form.clone(),
                    },
                    most: sure.quote.most,
                    project: sure.quote.project.clone(),
                };
                self.dialog = Some(Dialog::Sure(sure));
                return vec![Effect::Ask {
                    number,
                    ask: Box::new(ask),
                }];
            }
            (Act::Keep, Dialog::Longer(longer)) => return self.go_on(longer, number),
            (Act::Keep, Dialog::Ending(mut ending)) => {
                let is_meant = ending.is_meant();
                if is_meant {
                    ending.stage = Stage::Sent;
                }
                let ask = Ask::End {
                    key: ending.key.clone(),
                    ids: ending.ids.clone(),
                    typed: ending.typed.clone(),
                };
                self.dialog = Some(Dialog::Ending(ending));
                if is_meant {
                    return vec![Effect::Ask {
                        number,
                        ask: Box::new(ask),
                    }];
                }
            }
            (Act::Keep, Dialog::Kept(mut its)) => {
                let effects = its.go_on(number);
                self.dialog = Some(Dialog::Kept(its));
                return effects;
            }
            (Act::Leave, Dialog::Kept(mut its)) if its.stage == Stage::Asking => {
                its.stage = Stage::Open;
                self.dialog = Some(Dialog::Kept(its));
            }
            (Act::Keep, Dialog::Stop { key, .. }) => {
                let ask = Ask::Stop(key);
                return vec![Effect::Ask {
                    number,
                    ask: Box::new(ask),
                }];
            }
            (Act::Keep, Dialog::Leave) => return vec![Effect::Quit],
            (Act::Keep, Dialog::Pay(agreed)) => return self.pays(agreed),
            // From the question back to the time.
            (Act::Leave, Dialog::Longer(mut longer)) if longer.stage == Stage::Asking => {
                longer.stage = Stage::Open;
                self.dialog = Some(Dialog::Longer(longer));
            }
            (Act::Erase | Act::EraseAll | Act::Pick(_), dialog) => {
                return self.correct(act, dialog, number);
            }
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn go_on(&mut self, mut longer: Box<Longer>, number: u64) -> Vec<Effect> {
        let ready = longer
            .ready()
            .and_then(|quote| Some((quote.end?, quote.most)));
        let mut effects = Vec::new();
        match (ready, longer.stage) {
            (Some((end, most)), Stage::Asking) => {
                longer.stage = Stage::Sent;
                let ask = Ask::Longer {
                    key: longer.key.clone(),
                    id: longer.id.clone(),
                    end,
                    most,
                };
                effects.push(Effect::Ask {
                    number,
                    ask: Box::new(ask),
                });
            }
            (Some(_), Stage::Open) => longer.stage = Stage::Asking,
            _ => {}
        }
        self.dialog = Some(Dialog::Longer(longer));
        effects
    }

    pub(super) fn correct(&mut self, act: Act, mut dialog: Dialog, number: u64) -> Vec<Effect> {
        let erase = |text: &mut String| {
            if act == Act::Erase {
                text.pop();
            } else {
                text.clear();
            }
        };
        let mut effects = Vec::new();
        match (&mut dialog, act) {
            (Dialog::Choose(choose), Act::Pick(by)) => choose.step(by),
            (Dialog::Choose(choose), _) => {
                choose.typed.as_mut().map(erase);
                choose.is_typed();
            }
            (Dialog::Longer(longer), Act::Erase | Act::EraseAll) => {
                erase(&mut longer.time);
                effects = price_of(longer, number);
            }
            (Dialog::Ending(ending), Act::Erase | Act::EraseAll) => {
                erase(&mut ending.typed);
                ending.refusal = None;
            }
            (Dialog::Kept(its), Act::Erase | Act::EraseAll) => {
                erase(&mut its.typed);
                effects = its.changed(number);
            }
            _ => {}
        }
        self.dialog = Some(dialog);
        effects
    }

    /// What the engine said. An answer to an older question changes nothing.
    pub(in crate::app) fn heard(&mut self, number: u64, answer: Answer) -> Vec<Effect> {
        let Some(answer) = self.seen(number, answer) else {
            return Vec::new();
        };
        match (answer, &mut self.dialog) {
            (Answer::Quote(quote), Some(Dialog::Longer(longer)))
                if longer.waits_for == Some(number) =>
            {
                longer.waits_for = None;
                match quote {
                    Ok(quote) => {
                        longer.quote = Some(*quote);
                        longer.wrong = None;
                    }
                    Err(wrong) => longer.wrong = Some(wrong),
                }
            }
            (Answer::Quote(quote), _) => self.desk.form.heard(number, quote.map(|quote| *quote)),
            (Answer::Offers(offers), Some(Dialog::Choose(choose)))
                if choose.waits_for == Some(number) =>
            {
                choose.waits_for = None;
                let will_do = self.desk.form.how().allowed();
                match offers {
                    Ok(mut offers) => {
                        offers.retain(|one| will_do.takes(one.capacity));
                        choose.offered(offers);
                    }
                    Err(wrong) => choose.refusal = Some(wrong.refusal),
                }
            }
            (Answer::EndQuote(quote), Some(Dialog::Ending(ending)))
                if ending.waits_for == Some(number) =>
            {
                ending.waits_for = None;
                match quote {
                    Ok(quote) => ending.quote = Some(quote),
                    Err(why) => ending.refusal = Some(why),
                }
            }
            (Answer::KeptQuote(quote), Some(Dialog::Kept(its)))
                if its.waits_for == Some(number) =>
            {
                its.heard(quote);
            }
            (Answer::Begun(begun), _) => return self.begun(begun),
            (Answer::Told(Err(why)), _) => self.told(why),
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn told(&mut self, why: Refusal) {
        if self.dialog.is_none() {
            self.dialog = Some(Dialog::Notice(why));
        }
    }

    /// The work goes on by itself from here. Its page shows how far it is.
    pub(super) fn begun(&mut self, begun: Result<Box<Job>, Wrong>) -> Vec<Effect> {
        let dialog = self.dialog.take();
        match (begun, dialog) {
            (Ok(job), dialog) => {
                match dialog {
                    Some(Dialog::Sure(_)) => self.desk.form.begun(),
                    Some(Dialog::Ending(_)) => self.desk.picked.clear(),
                    Some(Dialog::Longer(_) | Dialog::Kept(_)) => {}
                    // The person has gone on to something else, and that stays open.
                    other => {
                        self.dialog = other;
                        return Vec::new();
                    }
                }
                let row = format!("{JOB}{}", job.key);
                if self.desk.job(&row).is_none() {
                    self.desk.jobs.insert(0, *job);
                }
                let here = self.here();
                self.levels.entry(here).or_default().push(Level::of(row));
                self.ask_for_the_price()
            }
            (Err(wrong), Some(Dialog::Sure(_))) => {
                self.desk.form.refused(wrong);
                Vec::new()
            }
            (Err(wrong), Some(Dialog::Longer(mut longer))) => {
                longer.stage = Stage::Open;
                longer.wrong = Some(wrong);
                self.dialog = Some(Dialog::Longer(longer));
                Vec::new()
            }
            (Err(wrong), Some(Dialog::Ending(mut ending))) => {
                ending.stage = Stage::Open;
                ending.refusal = Some(wrong.refusal);
                self.dialog = Some(Dialog::Ending(ending));
                Vec::new()
            }
            (Err(wrong), Some(Dialog::Kept(mut its))) => {
                its.stage = Stage::Open;
                its.refusal = Some(wrong.refusal);
                self.dialog = Some(Dialog::Kept(its));
                Vec::new()
            }
            (Err(wrong), _) => {
                self.dialog = Some(Dialog::Notice(wrong.refusal));
                Vec::new()
            }
        }
    }

    /// Leaves at once when nothing is at work. Otherwise the person is told first what that would stop.
    pub(in crate::app) fn quit(&mut self) -> Vec<Effect> {
        if !self.desk.is_at_work() || matches!(self.dialog, Some(Dialog::Leave)) {
            return vec![Effect::Quit];
        }
        self.dialog = Some(Dialog::Leave);
        Vec::new()
    }
}

/// Asks what this much more time would do.
pub(super) fn price_of(longer: &mut Longer, number: u64) -> Vec<Effect> {
    longer.wrong = None;
    if longer.time.trim().is_empty() {
        longer.quote = None;
        longer.waits_for = None;
        return Vec::new();
    }
    longer.waits_for = Some(number);
    let ask = Ask::QuoteLonger {
        id: longer.id.clone(),
        time: longer.time.clone(),
    };
    vec![Effect::Ask {
        number,
        ask: Box::new(ask),
    }]
}
