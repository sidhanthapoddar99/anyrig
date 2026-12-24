//! The colours, and what each one means. White on black or black on white carries everything; a colour
//! stands only for a state, and always beside a sign or a word that says the same.

use ratatui::style::{Color, Modifier, Style};

/// What a piece of text or a line is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Text,
    /// Text that matters less. It is still easy to read.
    Dim,
    /// Borders and the empty part of a bar. Never text.
    Faint,
    Accent,
    Good,
    Warn,
    Bad,
    Info,
    Bar,
}

/// The background that a theme is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ground {
    Dark,
    Light,
}

/// How many colours the terminal has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Depth {
    Full,
    Cube,
    Sixteen,
    Nothing,
}

impl Depth {
    /// From `NO_COLOR`, `COLORTERM` and `TERM`, in that order.
    pub(crate) fn of(no_color: Option<&str>, colorterm: &str, term: &str) -> Self {
        if no_color.is_some_and(|it| !it.is_empty()) || term == "dumb" {
            Self::Nothing
        } else if colorterm == "truecolor" || colorterm == "24bit" || term.ends_with("-direct") {
            Self::Full
        } else if term.contains("256color") {
            Self::Cube
        } else {
            Self::Sixteen
        }
    }
}

type Rgb = (u8, u8, u8);

struct Palette {
    ground: Rgb,
    raised: Rgb,
    hover: Rgb,
    text: Rgb,
    dim: Rgb,
    faint: Rgb,
    accent: Rgb,
    good: Rgb,
    warn: Rgb,
    bad: Rgb,
    info: Rgb,
    bar: Rgb,
}

const DARK: Palette = Palette {
    ground: (0, 0, 0),
    raised: (44, 44, 44),
    hover: (24, 24, 24),
    text: (232, 232, 232),
    dim: (158, 158, 158),
    faint: (74, 74, 74),
    accent: (255, 255, 255),
    good: (84, 204, 124),
    warn: (240, 182, 72),
    bad: (255, 118, 112),
    info: (108, 188, 240),
    bar: (128, 146, 250),
};

const LIGHT: Palette = Palette {
    ground: (255, 255, 255),
    raised: (226, 226, 226),
    hover: (242, 242, 242),
    text: (24, 24, 24),
    dim: (88, 88, 88),
    faint: (190, 190, 190),
    accent: (0, 0, 0),
    good: (18, 104, 52),
    warn: (128, 78, 0),
    bad: (178, 26, 34),
    info: (0, 92, 148),
    bar: (66, 84, 214),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Theme {
    pub(crate) ground: Ground,
    pub(crate) depth: Depth,
}

impl Theme {
    const fn palette(self) -> &'static Palette {
        match self.ground {
            Ground::Dark => &DARK,
            Ground::Light => &LIGHT,
        }
    }

    fn color(self, (r, g, b): Rgb) -> Color {
        if self.depth == Depth::Full {
            Color::Rgb(r, g, b)
        } else {
            Color::Indexed(nearest((r, g, b)))
        }
    }

    /// The whole window's own style.
    pub(crate) fn base(self) -> Style {
        match (self.depth, self.ground) {
            (Depth::Nothing, _) => Style::new(),
            (Depth::Sixteen, Ground::Dark) => Style::new().fg(Color::Gray).bg(Color::Black),
            (Depth::Sixteen, Ground::Light) => Style::new().fg(Color::Black).bg(Color::White),
            _ => {
                let palette = self.palette();
                Style::new()
                    .fg(self.color(palette.text))
                    .bg(self.color(palette.ground))
            }
        }
    }

    pub(crate) fn style(self, role: Role) -> Style {
        match self.depth {
            Depth::Nothing => match role {
                Role::Dim | Role::Faint => Style::new().add_modifier(Modifier::DIM),
                Role::Accent | Role::Warn | Role::Bad => Style::new().add_modifier(Modifier::BOLD),
                Role::Text | Role::Good | Role::Info | Role::Bar => Style::new(),
            },
            Depth::Sixteen => Style::new().fg(self.named(role)),
            Depth::Full | Depth::Cube => {
                let palette = self.palette();
                Style::new().fg(self.color(match role {
                    Role::Text => palette.text,
                    Role::Dim => palette.dim,
                    Role::Faint => palette.faint,
                    Role::Accent => palette.accent,
                    Role::Good => palette.good,
                    Role::Warn => palette.warn,
                    Role::Bad => palette.bad,
                    Role::Info => palette.info,
                    Role::Bar => palette.bar,
                }))
            }
        }
    }

    /// The terminal's own sixteen. Dim text keeps the text's colour on the dark ground, because the grey
    /// below it cannot be read in many terminals.
    const fn named(self, role: Role) -> Color {
        match (self.ground, role) {
            (Ground::Dark, Role::Text | Role::Dim) => Color::Gray,
            (Ground::Dark, Role::Accent) => Color::White,
            (Ground::Dark, Role::Good) => Color::LightGreen,
            (Ground::Dark, Role::Warn) => Color::LightYellow,
            (Ground::Dark, Role::Bad) => Color::LightRed,
            (Ground::Dark, Role::Info) => Color::LightCyan,
            (Ground::Dark, Role::Bar) => Color::LightBlue,
            (Ground::Light, Role::Text | Role::Accent) => Color::Black,
            (_, Role::Dim | Role::Faint) => Color::DarkGray,
            (Ground::Light, Role::Good) => Color::Green,
            (Ground::Light, Role::Warn) => Color::Magenta,
            (Ground::Light, Role::Bad) => Color::Red,
            (Ground::Light, Role::Info | Role::Bar) => Color::Blue,
        }
    }

    pub(crate) fn bold(self) -> Style {
        self.style(Role::Accent).add_modifier(Modifier::BOLD)
    }

    /// Goes over the row that the keys act on.
    pub(crate) fn selected(self) -> Style {
        match self.depth {
            Depth::Nothing | Depth::Sixteen => Style::new().add_modifier(Modifier::REVERSED),
            _ => Style::new().bg(self.color(self.palette().raised)),
        }
    }

    /// Goes over what the mouse rests on.
    pub(crate) fn hovered(self) -> Style {
        match self.depth {
            Depth::Nothing | Depth::Sixteen => Style::new().add_modifier(Modifier::UNDERLINED),
            _ => Style::new().bg(self.color(self.palette().hover)),
        }
    }
}

/// The closest of the 256 colours that every such terminal has: the cube and the greys. The first 16
/// differ from one terminal to the next.
fn nearest(color: Rgb) -> u8 {
    let far = |index: u8| {
        let (r, g, b) = indexed(index);
        let step = |a: u8, b: u8| u32::from(a.abs_diff(b)).pow(2);
        step(r, color.0) + step(g, color.1) + step(b, color.2)
    };
    (16..=255).min_by_key(|index| far(*index)).unwrap_or(16)
}

/// The colour behind one of the numbers from 16.
fn indexed(index: u8) -> Rgb {
    if index >= 232 {
        let grey = 8 + (index - 232) * 10;
        return (grey, grey, grey);
    }
    let step = |n: u8| if n == 0 { 0 } else { 55 + n * 40 };
    let at = index.saturating_sub(16);
    (step(at / 36), step(at / 6 % 6), step(at % 6))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light_of(color: Rgb) -> f64 {
        let part = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(color.0) + 0.7152 * part(color.1) + 0.0722 * part(color.2)
    }

    /// The contrast of the web's guidelines. 4.5 is enough to read small text.
    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let (a, b) = (light_of(a), light_of(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn all_text_can_be_read_on_every_ground() {
        for palette in [&DARK, &LIGHT] {
            let texts = [
                palette.text,
                palette.dim,
                palette.accent,
                palette.good,
                palette.warn,
                palette.bad,
                palette.info,
            ];
            for text in texts {
                for ground in [palette.ground, palette.hover, palette.raised] {
                    let full = contrast(text, ground);
                    let cube = contrast(indexed(nearest(text)), indexed(nearest(ground)));
                    assert!(full >= 4.5, "{text:?} on {ground:?} has {full:.1}");
                    assert!(cube >= 4.5, "{text:?} on {ground:?} has {cube:.1} of 256");
                }
            }
        }
    }

    #[test]
    fn the_depth_comes_from_what_the_terminal_says() {
        assert_eq!(Depth::of(None, "truecolor", "xterm"), Depth::Full);
        assert_eq!(Depth::of(Some("1"), "truecolor", "xterm"), Depth::Nothing);
        assert_eq!(Depth::of(Some(""), "24bit", "xterm"), Depth::Full);
        assert_eq!(Depth::of(None, "", "xterm-256color"), Depth::Cube);
        assert_eq!(Depth::of(None, "", "linux"), Depth::Sixteen);
        assert_eq!(Depth::of(None, "", "dumb"), Depth::Nothing);
    }

    #[test]
    fn black_and_white_stay_exact_with_256_colours() {
        assert_eq!(indexed(nearest((0, 0, 0))), (0, 0, 0));
        assert_eq!(indexed(nearest((255, 255, 255))), (255, 255, 255));
    }
}
