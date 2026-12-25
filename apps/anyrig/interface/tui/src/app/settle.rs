//! Works out what stands on the screen after every change: the layout, the lines of the page, and the
//! selected row. Drawing and the mouse both use this one result.

use super::{App, level::Level};
use crate::{
    pages::{self, Cx, Details, View, settings, start},
    shell::layout::{Layout, Shape},
    text,
    theme::{Role, Theme},
    widgets::{Block, Boxed, Item, Sheet},
};

/// From this width of a page on, the details of the selected row stand beside the table.
const BESIDE: u16 = 132;

/// The page as it stands on the screen now.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shown {
    pub(crate) layout: Layout,
    pub(crate) main: Sheet,
    pub(crate) side: Sheet,
    pub(crate) foot: Sheet,
    /// The name of the opened row.
    pub(crate) crumb: Option<String>,
}

impl App {
    pub(super) fn settle(&mut self) {
        let mut level = std::mem::take(self.level_mut());
        self.shown = self.show(&mut level);
        let in_sight = &self.shown.main.columns;
        if !in_sight.is_empty() && level.sort.is_some_and(|(at, _)| !in_sight.contains(&at)) {
            // The window got narrower. An order that nobody can see would look like none.
            level.sort = None;
            self.shown = self.show(&mut level);
        }
        *self.level_mut() = level;
    }

    fn show(&self, level: &mut Level) -> Shown {
        let mut shape = Shape {
            tabs: self.section().pages.len() > 1,
            in_menu: self.in_menu,
            ..Shape::default()
        };
        let mut layout = Layout::of(self.terminal.size, shape);
        if layout.is_small {
            return Shown {
                layout,
                ..Shown::default()
            };
        }
        let theme = self.theme();
        let (crumb, view) = self.view(level);
        if view.beside && level.item.is_none() && layout.body.width >= BESIDE {
            shape.side = true;
            layout = Layout::of(self.terminal.size, shape);
        }
        let mut main = Sheet::of(&view.blocks, usize::from(layout.body.width), theme);
        if shape.side && main.rows().next().is_none() {
            // Nothing is selected, so there is nothing to say beside it.
            shape.side = false;
            layout = Layout::of(self.terminal.size, shape);
            main = Sheet::of(&view.blocks, usize::from(layout.body.width), theme);
        }
        if self.is_filling(level) {
            // The page is measured beside its foot at once. Else it would seem to fit and lose its place.
            let foot = self.foot(level, usize::from(layout.body.width), theme);
            shape.foot = u16::try_from(foot.lines.len()).unwrap_or(u16::MAX);
            shape.keeps_foot = true;
            layout = Layout::of(self.terminal.size, shape);
        }
        let top = level.top;
        level.settle(&main, usize::from(layout.body.height));
        let foot = self.foot(level, usize::from(layout.body.width), theme);
        if !foot.lines.is_empty() {
            // Without its foot the page may have fitted, and that took its place away.
            level.top = top;
            shape.foot = u16::try_from(foot.lines.len()).unwrap_or(u16::MAX);
            layout = Layout::of(self.terminal.size, shape);
            level.settle(&main, usize::from(layout.body.height));
        }
        let side = layout
            .side
            .map(|area| self.side(level, usize::from(area.width), theme));
        Shown {
            layout,
            main,
            side: side.unwrap_or_default(),
            foot,
            crumb,
        }
    }

    fn view(&self, level: &Level) -> (Option<String>, View) {
        let theme = self.theme();
        if let Some(view) = pages::planned(self.page(), theme) {
            return (None, view);
        }
        if self.section().id == "help" {
            return (None, pages::help(self.snapshot.as_deref()));
        }
        let Some(cx) = self.cx(level) else {
            return (None, pages::without(self.failure.as_ref()));
        };
        let Some(item) = &level.item else {
            return (None, pages::view(self.section(), self.page(), &cx));
        };
        let details = pages::details(item, &cx).unwrap_or_else(gone);
        let view = View {
            blocks: details.blocks,
            ..View::default()
        };
        (Some(details.title), view)
    }

    pub(crate) fn cx<'a>(&'a self, level: &'a Level) -> Option<Cx<'a>> {
        Some(Cx {
            theme: self.theme(),
            now: self.now,
            times: self.times(),
            snapshot: self.snapshot.as_deref()?,
            desk: &self.desk,
            selected: level.selected.as_deref(),
            opened: level.item.as_deref(),
            find: &level.find,
            sort: level.sort,
        })
    }

    /// What stands below a page: about the selected setting, or the price of a new server.
    fn foot(&self, level: &Level, width: usize, theme: Theme) -> Sheet {
        if self.is_filling(level) {
            let costs = self.cx(level).map(|cx| start::costs(&cx));
            return costs.map_or_else(Sheet::default, |block| Sheet::of(&[block], width, theme));
        }
        let selected = level.selected.as_deref();
        let is_settings = self.section().id == "settings";
        let about = selected
            .filter(|_| is_settings)
            .zip(self.cx(level))
            .and_then(|(key, cx)| settings::about(key, &cx));
        about.map_or_else(Sheet::default, |block| Sheet::of(&[block], width, theme))
    }

    /// Whether the form of a new server stands on the page.
    fn is_filling(&self, level: &Level) -> bool {
        (self.section().id, self.page().id) == ("servers", "start") && level.item.is_none()
    }

    fn side(&self, level: &Level, width: usize, theme: Theme) -> Sheet {
        let details = level
            .selected
            .as_deref()
            .zip(self.cx(level))
            .and_then(|(id, cx)| pages::details(id, &cx));
        let Some(mut details) = details else {
            return Sheet::default();
        };
        let title = Item::Line(ratatui::text::Line::styled(
            text::clip(&details.title, width),
            theme.bold(),
        ));
        details
            .blocks
            .insert(0, Block::Boxed(Boxed::new("Selected", vec![title])));
        Sheet::of(&details.blocks, width, theme)
    }
}

/// The opened row is in no list any more.
fn gone() -> Details {
    let words = "This is no longer there. Esc goes back.".to_owned();
    Details {
        title: "Gone".to_owned(),
        blocks: vec![Block::Boxed(Boxed::new(
            "",
            vec![Item::Words(words, Role::Dim)],
        ))],
    }
}
