//! The icon of a database type: its first letters on a soft tile.

use iced::widget::{container, text};
use iced::{Border, Color, Element, Theme};

use crate::ui::icon::Icon;
use crate::ui::style;
use datadam_core::domain::DriverKind;

pub const WIDTH: f32 = 24.0;
const HEIGHT: f32 = 18.0;
const LETTERS: f32 = 11.0;
/// How much of the colour of the letters is behind them, and around them.
const BEHIND: f32 = 0.15;
const AROUND: f32 = 0.5;

pub fn driver_icon<'a, M: 'a>(kind: DriverKind) -> Element<'a, M> {
    dimmed_driver_icon(kind, 1.0)
}

/// An `alpha` below 1 dims it.
pub fn dimmed_driver_icon<'a, M: 'a>(kind: DriverKind, alpha: f32) -> Element<'a, M> {
    tile(kind, move |theme| {
        named(kind).color(theme).scale_alpha(alpha)
    })
}

/// For on a primary button, in the colour of its text.
pub fn driver_icon_on_primary<'a, M: 'a>(kind: DriverKind) -> Element<'a, M> {
    tile(kind, |theme| theme.extended_palette().primary.base.text)
}

fn tile<'a, M: 'a>(kind: DriverKind, color: impl Fn(&Theme) -> Color + 'a) -> Element<'a, M> {
    let letters = match kind {
        DriverKind::MySql => "My",
        DriverKind::MariaDb => "Ma",
        DriverKind::Postgres => "Pg",
    };
    let letters = text(letters)
        .size(LETTERS)
        .font(style::BOLD)
        .wrapping(text::Wrapping::None);
    container(letters)
        .id(named(kind).id())
        .center_x(WIDTH)
        .center_y(HEIGHT)
        .style(move |theme| {
            let color = color(theme);
            container::Style {
                text_color: Some(color),
                background: Some(color.scale_alpha(BEHIND).into()),
                border: Border {
                    color: color.scale_alpha(AROUND),
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..container::Style::default()
            }
        })
        .into()
}

/// The icon that has the colour of a type, and the id that tests find it by.
fn named(kind: DriverKind) -> Icon {
    match kind {
        DriverKind::MySql => Icon::MySql,
        DriverKind::MariaDb => Icon::MariaDb,
        DriverKind::Postgres => Icon::Postgres,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::anim::mix;

    /// A row, also selected and with the mouse on it, the bar above a tab, and
    /// the tab in front or a lit menu entry.
    #[test]
    fn the_letters_are_readable_on_their_tile() {
        let over = |under, look: container::Style| match look.background {
            Some(iced::Background::Color(c)) => mix(under, Color { a: 1.0, ..c }, c.a),
            other => panic!("{other:?}"),
        };
        for theme in [Theme::Light, Theme::Dark] {
            let palette = theme.extended_palette();
            let row = theme.palette().background;
            let lit = over(row, style::lit_row(&theme));
            let mut places = vec![row, lit];
            places.extend([row, lit].map(|row| over(row, style::selected_row(1.0)(&theme))));
            places.extend([palette.background.weak.color, palette.primary.weak.color]);
            let mut pairs = Vec::new();
            for kind in DriverKind::ALL {
                pairs.extend(places.iter().map(|p| (*p, named(kind).color(&theme))));
            }
            pairs.push((palette.primary.base.color, palette.primary.base.text));
            for (behind, letters) in pairs {
                let tile = mix(behind, letters, BEHIND);
                let contrast = tile.relative_contrast(letters);
                assert!(
                    contrast >= 3.0,
                    "{theme}, {letters:?} on {behind:?}: {contrast}"
                );
            }
        }
    }
}
