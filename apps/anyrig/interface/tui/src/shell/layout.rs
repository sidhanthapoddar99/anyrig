//! Where everything stands in a window of some size. Drawing and the mouse both ask here.

use ratatui::layout::Rect;

/// The smallest window that has room for every page.
pub(crate) const LEAST: (u16, u16) = (80, 22);
const MENU: u16 = 24;
/// The menu with keys and badges alone, and the width below which it is used.
const SLIM: u16 = 9;
const NARROW: u16 = 100;

/// What this page wants besides its own lines.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Shape {
    pub(crate) tabs: bool,
    pub(crate) side: bool,
    pub(crate) foot: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Layout {
    pub(crate) is_small: bool,
    pub(crate) header: Rect,
    pub(crate) menu: Rect,
    pub(crate) is_slim: bool,
    pub(crate) title: Rect,
    pub(crate) tabs: Option<Rect>,
    pub(crate) body: Rect,
    pub(crate) side: Option<Rect>,
    pub(crate) foot: Rect,
    pub(crate) message: Rect,
    pub(crate) keys: Rect,
}

impl Layout {
    pub(crate) fn of((width, height): (u16, u16), shape: Shape) -> Self {
        if width < LEAST.0 || height < LEAST.1 {
            return Self {
                is_small: true,
                ..Self::default()
            };
        }
        let is_slim = width < NARROW;
        let menu = Rect::new(0, 1, if is_slim { SLIM } else { MENU }, height - 3);
        // One column stays free on both sides of the page.
        let (x, wide) = (menu.right() + 1, width - menu.width - 2);
        let title = Rect::new(x, 1, wide, 1);
        let tabs = shape.tabs.then(|| Rect::new(x, 2, wide, 1));
        let top = if shape.tabs { 3 } else { 2 };
        let all = height - 2 - top;
        let foot = shape.foot.min(all / 2);
        let side = shape.side.then(|| {
            let its = wide * 2 / 5;
            Rect::new(x + wide - its, top, its, all - foot)
        });
        let body = side.map_or(wide, |side| wide - side.width - 1);
        Self {
            is_small: false,
            header: Rect::new(0, 0, width, 1),
            menu,
            is_slim,
            title,
            tabs,
            body: Rect::new(x, top, body, all - foot),
            side,
            foot: Rect::new(x, height - 2 - foot, wide, foot),
            message: Rect::new(0, height - 2, width, 1),
            keys: Rect::new(0, height - 1, width, 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_overlaps_and_nothing_leaves_the_window() {
        for (width, height) in [(80, 22), (99, 30), (100, 30), (200, 60)] {
            for (tabs, side, foot) in [(true, true, 0), (false, false, 7), (true, true, 99)] {
                let window = Rect::new(0, 0, width, height);
                let it = Layout::of((width, height), Shape { tabs, side, foot });
                let parts = [
                    it.header,
                    it.menu,
                    it.title,
                    it.body,
                    it.foot,
                    it.message,
                    it.keys,
                    it.tabs.unwrap_or_default(),
                    it.side.unwrap_or_default(),
                ];
                for (at, part) in parts.iter().enumerate() {
                    assert_eq!(window.union(*part), window, "{it:?}");
                    for other in &parts[..at] {
                        assert!(!part.intersects(*other), "{part:?} and {other:?}");
                    }
                }
            }
        }
        assert!(Layout::of((79, 22), Shape::default()).is_small);
        assert!(Layout::of((80, 21), Shape::default()).is_small);
    }
}
