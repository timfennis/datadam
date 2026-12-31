//! The icons, all in one line style and in the colours of the theme. Our own
//! drawings: the owners of the databases do not allow their logos in other apps
//! without permission.

use std::sync::LazyLock;

use iced::advanced::widget::Id;
use iced::widget::{container, svg};
use iced::{Color, Element, Theme};

use crate::ui::style;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    MySql,
    MariaDb,
    Postgres,
    Database,
    Table,
    View,
    Caution,
    Lock,
}

impl Icon {
    pub const ALL: [Self; 8] = [
        Self::MySql,
        Self::MariaDb,
        Self::Postgres,
        Self::Database,
        Self::Table,
        Self::View,
        Self::Caution,
        Self::Lock,
    ];

    pub fn color(self, theme: &Theme) -> Color {
        let (dark, light) = match self {
            Self::MySql => (iced::color!(0x74c7ec), iced::color!(0x096a8c)),
            Self::MariaDb => (iced::color!(0xeba0ac), iced::color!(0xa63a5c)),
            Self::Postgres => (iced::color!(0x8db8fb), iced::color!(0x3558b8)),
            Self::Database => (iced::color!(0xf9e2af), iced::color!(0x805608)),
            Self::View => (iced::color!(0x94e2d5), iced::color!(0x0d6d66)),
            Self::Table | Self::Lock => return style::weak_color(theme),
            // A brighter and a darker orange than in texts, for on a selected row.
            Self::Caution => (iced::color!(0xf09040), iced::color!(0xb85a0c)),
        };
        if theme.extended_palette().is_dark {
            dark
        } else {
            light
        }
    }

    /// With this the tests find an icon, which has no text.
    pub fn id(self) -> Id {
        Id::new(match self {
            Self::MySql => "icon-mysql",
            Self::MariaDb => "icon-mariadb",
            Self::Postgres => "icon-postgres",
            Self::Database => "icon-database",
            Self::Table => "icon-table",
            Self::View => "icon-view",
            Self::Caution => "icon-caution",
            Self::Lock => "icon-lock",
        })
    }

    /// One handle for each: a renderer keeps what it has drawn by its handle.
    fn handle(self) -> svg::Handle {
        static HANDLES: LazyLock<[svg::Handle; 8]> =
            LazyLock::new(|| Icon::ALL.map(|icon| svg::Handle::from_memory(icon.file())));
        HANDLES[self as usize].clone()
    }

    fn file(self) -> &'static [u8] {
        match self {
            Self::MySql => include_bytes!("../../../../assets/icons/mysql.svg"),
            Self::MariaDb => include_bytes!("../../../../assets/icons/mariadb.svg"),
            Self::Postgres => include_bytes!("../../../../assets/icons/postgres.svg"),
            Self::Database => include_bytes!("../../../../assets/icons/database.svg"),
            Self::Table => include_bytes!("../../../../assets/icons/table.svg"),
            Self::View => include_bytes!("../../../../assets/icons/view.svg"),
            Self::Caution => include_bytes!("../../../../assets/icons/caution.svg"),
            Self::Lock => include_bytes!("../../../../assets/icons/lock.svg"),
        }
    }
}

/// A square with sides of `size`. An `alpha` below 1 dims it.
pub fn icon<'a, M: 'a>(icon: Icon, size: f32, alpha: f32) -> Element<'a, M> {
    // The renderer ignores the alpha of the colour of an SVG, so that has to go
    // in the opacity. It is the same in every theme.
    let opacity = alpha * icon.color(&Theme::Dark).a;
    drawing(icon, size, opacity, move |theme| icon.color(theme))
}

/// The same in another colour, for on a background that hides its own. The
/// alpha of that colour does nothing: the renderer ignores it.
pub fn icon_in<'a, M: 'a>(
    icon: Icon,
    size: f32,
    color: impl Fn(&Theme) -> Color + 'a,
) -> Element<'a, M> {
    drawing(icon, size, 1.0, color)
}

fn drawing<'a, M: 'a>(
    icon: Icon,
    size: f32,
    opacity: f32,
    color: impl Fn(&Theme) -> Color + 'a,
) -> Element<'a, M> {
    let drawing = svg(icon.handle())
        .width(size)
        .height(size)
        .opacity(opacity)
        .style(move |theme, _| svg::Style {
            color: Some(color(theme)),
        });
    container(drawing).id(icon.id()).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::anim::mix;

    /// The strongest difference with the background, for each icon.
    fn drawn(theme: &Theme, alpha: f32) -> Vec<u8> {
        use iced::advanced::renderer::{Headless, Style};
        use iced::{Size, mouse, widget};
        use iced_test::futures::futures::executor::block_on;
        use iced_test::runtime::user_interface::{Cache, UserInterface};

        const SIDE: usize = 40;
        let font = style::SANS;
        let renderer = <iced::Renderer as Headless>::new(font, 14.0.into(), None);
        let mut renderer = block_on(renderer).expect("a headless renderer");
        let icons = Icon::ALL.map(|i| icon::<()>(i, SIDE as f32, alpha));
        let size = Size::new(SIDE as u32, (SIDE * Icon::ALL.len()) as u32);
        let bounds = Size::new(size.width as f32, size.height as f32);
        let view = widget::column(icons);
        let mut ui = UserInterface::build(view, bounds, Cache::default(), &mut renderer);
        let text_color = theme.palette().text;
        let style = Style { text_color };
        ui.draw(&mut renderer, theme, &style, mouse::Cursor::Unavailable);
        let behind = theme.palette().background;
        let pixels = renderer.screenshot(size, 1.0, behind);
        let behind = behind.into_rgba8();
        let far = |pixel: &[u8]| (0..3).map(|i| pixel[i].abs_diff(behind[i])).max();
        pixels
            .chunks(SIDE * SIDE * 4)
            .map(|icon| icon.chunks(4).filter_map(far).max().unwrap())
            .collect()
    }

    #[test]
    fn every_icon_is_drawn_in_its_colour_and_can_be_dimmed() {
        for theme in THEMES {
            let behind = theme.palette().background;
            let [full, half] = [1.0, 0.5].map(|alpha| drawn(&theme, alpha));
            for (i, icon) in Icon::ALL.into_iter().enumerate() {
                let color = icon.color(&theme);
                let wanted = [1.0, 0.5].map(|alpha| {
                    let seen = mix(behind, Color { a: 1.0, ..color }, color.a * alpha);
                    let (seen, behind) = (seen.into_rgba8(), behind.into_rgba8());
                    (0..3).map(|i| seen[i].abs_diff(behind[i])).max().unwrap()
                });
                for (seen, wanted) in [full[i], half[i]].into_iter().zip(wanted) {
                    let what = format!("{icon:?}, {theme}: {seen}, not {wanted}");
                    assert!(seen.abs_diff(wanted) < 8, "{what}");
                }
            }
        }
    }

    const THEMES: [Theme; 2] = [Theme::Light, Theme::Dark];

    #[test]
    fn every_icon_is_readable_in_both_themes() {
        for theme in THEMES {
            let behind = theme.palette().background;
            for icon in Icon::ALL {
                let color = icon.color(&theme);
                let seen = mix(behind, Color { a: 1.0, ..color }, color.a);
                let contrast = behind.relative_contrast(seen);
                assert!(contrast >= 3.0, "{icon:?}, {theme}: {contrast}");
            }
        }
    }

    /// The drawings are looked up by the number of the icon.
    #[test]
    fn the_list_of_icons_is_in_the_order_of_the_enum() {
        for (i, icon) in Icon::ALL.into_iter().enumerate() {
            assert_eq!(icon as usize, i, "{icon:?}");
        }
    }

    /// Every icon can be on the selected row, also with the mouse on it.
    #[test]
    fn every_icon_is_readable_on_the_selected_row() {
        let over = |under, look: container::Style| match look.background {
            Some(iced::Background::Color(c)) => mix(under, Color { a: 1.0, ..c }, c.a),
            other => panic!("{other:?}"),
        };
        for theme in THEMES {
            let row = theme.palette().background;
            let lit = over(row, style::lit_row(&theme));
            for row in [row, lit] {
                let row = over(row, style::selected_row(1.0)(&theme));
                for icon in Icon::ALL {
                    let color = icon.color(&theme);
                    let seen = mix(row, Color { a: 1.0, ..color }, color.a);
                    let contrast = row.relative_contrast(seen);
                    assert!(contrast >= 3.0, "{icon:?}, {theme}: {contrast}");
                }
            }
        }
    }

    /// The bar above a tab, and the tab in front or a lit menu entry.
    #[test]
    fn the_database_types_are_readable_on_what_is_behind_them() {
        for theme in THEMES {
            let palette = theme.extended_palette();
            for behind in [palette.background.weak.color, palette.primary.weak.color] {
                for icon in [Icon::MySql, Icon::MariaDb, Icon::Postgres] {
                    let contrast = behind.relative_contrast(icon.color(&theme));
                    assert!(contrast >= 3.0, "{icon:?}, {theme}: {contrast}");
                }
            }
        }
    }

    #[test]
    fn the_database_types_have_their_own_colour() {
        for theme in THEMES {
            let [a, b, c] = [Icon::MySql, Icon::MariaDb, Icon::Postgres].map(|i| i.color(&theme));
            assert!(a != b && b != c && a != c, "{theme}");
        }
    }
}
