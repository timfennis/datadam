//! Shared styles, so the views stay readable.

use iced::widget::{button, container, progress_bar, text};
use iced::{Background, Border, Color, Font, Shadow, Theme, Vector, font};

use crate::app::ToastKind;

/// UI typeface (Inter), bundled so every platform renders the same.
pub const SANS: Font = Font::with_name("Inter");

pub const BOLD: Font = Font {
    weight: font::Weight::Bold,
    ..SANS
};

pub const ITALIC: Font = Font {
    style: font::Style::Italic,
    ..SANS
};

/// Code typeface (JetBrains Mono): SQL, DDL, types, log and error messages.
pub const MONO: Font = Font::with_name("JetBrains Mono");

pub const MONO_ITALIC: Font = Font {
    style: font::Style::Italic,
    ..MONO
};

/// The bundled font files, loaded at startup.
pub const FONTS: [&[u8]; 5] = [
    include_bytes!("../../../../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../../../../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../../../../assets/fonts/Inter-Italic.ttf"),
    include_bytes!("../../../../assets/fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../../../../assets/fonts/JetBrainsMono-Italic.ttf"),
];

/// The app icon as raw 128×128 RGBA pixels, rendered from
/// `assets/logo/datadam-icon.svg` (kept raw so no image decoder is needed).
pub const ICON_RGBA: &[u8] = include_bytes!("../../../../assets/logo/datadam-icon-128.rgba");

/// The type scale. Every text in the UI uses one of these sizes.
pub mod size {
    /// Secondary text: hints, badges, status lines, the log, toast bodies.
    pub const SMALL: f32 = 12.0;
    /// Default for everything else: labels, buttons, inputs, the editor, the grid.
    pub const BODY: f32 = 14.0;
    /// Pane and section headings.
    pub const HEADING: f32 = 16.0;
    /// Dialog titles and large figures.
    pub const TITLE: f32 = 20.0;
    /// The welcome screen.
    pub const DISPLAY: f32 = 28.0;
}

/// Application settings with the bundled fonts and the type scale's body size.
pub fn settings() -> iced::Settings {
    iced::Settings {
        fonts: FONTS.iter().map(|f| (*f).into()).collect(),
        default_font: SANS,
        default_text_size: iced::Pixels(size::BODY),
        ..iced::Settings::default()
    }
}

pub fn connected_color() -> Color {
    iced::color!(0x2ea043)
}

pub fn connecting_color() -> Color {
    iced::color!(0xd0a020)
}

pub fn weak_color(theme: &Theme) -> Color {
    theme.palette().text.scale_alpha(0.55)
}

pub fn weak_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(weak_color(theme)),
    }
}

pub fn accent_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().primary),
    }
}

pub fn error_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().danger),
    }
}

pub fn success_text(_theme: &Theme) -> text::Style {
    text::Style {
        color: Some(connected_color()),
    }
}

/// A button that looks pressed while `active` (tabs, toggles, view switches).
pub fn toggle(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        if active {
            button::primary(theme, status)
        } else {
            secondary(theme, status)
        }
    }
}

/// The ordinary button next to a primary one: a quiet background and a
/// border, with text as readable as the rest of the UI. (iced's own
/// secondary button is a dark grey that looks disabled.)
pub fn secondary(theme: &Theme, status: button::Status) -> button::Style {
    let palette = theme.extended_palette();
    let base = button::Style {
        background: Some(Background::Color(palette.background.weak.color)),
        text_color: palette.background.base.text,
        border: Border {
            color: palette.background.strong.color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..button::Style::default()
    };
    match status {
        button::Status::Active => base,
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(palette.background.strong.color)),
            ..base
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(palette.primary.weak.color)),
            text_color: palette.primary.weak.text,
            ..base
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(palette.background.base.color)),
            text_color: weak_color(theme),
            ..base
        },
    }
}

/// An editor tab: the active one in a soft accent, the others flat.
pub fn tab(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let palette = theme.extended_palette();
        let base = button::Style {
            background: None,
            text_color: palette.background.base.text,
            border: Border {
                color: Color::TRANSPARENT,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..button::Style::default()
        };
        if active {
            return button::Style {
                background: Some(Background::Color(palette.primary.weak.color)),
                text_color: palette.primary.weak.text,
                border: Border {
                    color: palette.primary.base.color,
                    ..base.border
                },
                ..base
            };
        }
        match status {
            button::Status::Hovered | button::Status::Pressed => button::Style {
                background: Some(Background::Color(palette.background.weak.color)),
                ..base
            },
            _ => base,
        }
    }
}

/// The button that closes a [`tab`], muted unless the tab is `lit`. Under the
/// mouse it is darker than the tab, whatever the colour of that is.
pub fn tab_close(active: bool, lit: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let shade = match status {
            button::Status::Hovered => Some(0.2),
            button::Status::Pressed => Some(0.3),
            _ => None,
        };
        button::Style {
            background: shade.map(|a| Background::Color(Color::BLACK.scale_alpha(a))),
            text_color: if lit || shade.is_some() {
                tab(active)(theme, status).text_color
            } else {
                weak_color(theme)
            },
            border: Border::default().rounded(4),
            ..button::Style::default()
        }
    }
}

/// A thin scrollbar, of the tabs or the navigator; `lit` while the mouse is on it.
pub fn thin_scrollbar(theme: &Theme, lit: bool) -> Color {
    let palette = theme.palette();
    super::anim::mix(
        palette.background,
        palette.text,
        if lit { 0.6 } else { 0.3 },
    )
}

/// The connection's name in a [`tab`], weaker than the title before it.
pub fn tab_name(active: bool) -> impl Fn(&Theme) -> text::Style {
    move |theme| {
        let palette = theme.extended_palette();
        let (behind, title) = if active {
            (palette.primary.weak.color, palette.primary.weak.text)
        } else {
            (palette.background.base.color, palette.background.base.text)
        };
        text::Style {
            color: Some(super::anim::mix(behind, title, 0.85)),
        }
    }
}

/// Flat button for menu entries and other list items: only a background on hover.
pub fn flat(theme: &Theme, status: button::Status) -> button::Style {
    let palette = theme.extended_palette();
    let base = button::Style {
        background: None,
        text_color: palette.background.base.text,
        border: Border::default().rounded(4),
        ..button::Style::default()
    };
    match status {
        button::Status::Hovered | button::Status::Pressed => button::Style {
            background: Some(Background::Color(palette.primary.weak.color)),
            text_color: palette.primary.weak.text,
            ..base
        },
        button::Status::Disabled => button::Style {
            text_color: weak_color(theme),
            ..base
        },
        button::Status::Active => base,
    }
}

/// A title in the menu bar, which is lit as a menu entry under the mouse.
pub fn menu_title(lit: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let status = if lit {
            button::Status::Hovered
        } else {
            button::Status::Active
        };
        let style = flat(theme, status);
        container::Style {
            text_color: Some(style.text_color),
            background: style.background,
            border: style.border,
            ..container::Style::default()
        }
    }
}

/// Floating panels: menus, dialogs, tooltips.
pub fn popup(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(Background::Color(palette.background.base.color)),
        text_color: Some(palette.background.base.text),
        border: Border {
            color: palette.background.strong.color,
            width: 1.0,
            radius: 6.0.into(),
        },
        shadow: Shadow {
            color: Color::BLACK.scale_alpha(0.3),
            offset: Vector::new(0.0, 3.0),
            blur_radius: 12.0,
        },
        ..container::Style::default()
    }
}

/// Dims everything behind a modal dialog; `alpha` fades it in.
pub fn backdrop(alpha: f32) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(Color::BLACK.scale_alpha(0.4 * alpha))),
        ..container::Style::default()
    }
}

/// How much of the primary colour is in the background of a selected row.
const SELECTED: f32 = 0.5;
/// And how much of the colour of the text in that of a row under the mouse.
const LIT: f32 = 0.06;

/// The selected node in the navigator tree; `alpha` fades the highlight in.
pub fn selected_row(alpha: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let palette = theme.extended_palette();
        container::Style {
            background: Some(Background::Color(
                palette.primary.weak.color.scale_alpha(SELECTED * alpha),
            )),
            border: Border::default().rounded(4),
            ..container::Style::default()
        }
    }
}

/// What is behind the things on a row of the navigator, with `alpha` as in
/// [`selected_row`]; 0 when it is not selected. `lit` as in [`lit_row`].
pub fn behind_row(alpha: f32) -> impl Fn(&Theme, bool) -> Color {
    move |theme, lit| {
        let palette = theme.extended_palette();
        let light = if lit { LIT } else { 0.0 };
        let row = super::anim::mix(palette.background.base.color, theme.palette().text, light);
        super::anim::mix(row, palette.primary.weak.color, SELECTED * alpha)
    }
}

/// A row of the navigator with the mouse on it.
pub fn lit_row(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(theme.palette().text.scale_alpha(LIT))),
        border: Border::default().rounded(4),
        ..container::Style::default()
    }
}

/// The line in the navigator from a node down to its last row; `lit` for the
/// level of the selected row.
pub fn level_line(theme: &Theme, lit: bool) -> Color {
    let strength = if lit { 0.5 } else { 0.18 };
    theme.palette().text.scale_alpha(strength)
}

/// Fades a text style in or out.
pub fn faded(style: text::Style, alpha: f32) -> text::Style {
    text::Style {
        color: style.color.map(|c| c.scale_alpha(alpha)),
    }
}

/// Sets the default text color of everything inside, faded by `alpha`:
/// used to fade freshly loaded content in.
pub fn fade_in(alpha: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        text_color: Some(theme.palette().text.scale_alpha(alpha)),
        ..container::Style::default()
    }
}

/// A highlight that fades out: `strength` goes from 1 to 0.
pub fn flash(strength: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let palette = theme.extended_palette();
        container::Style {
            background: (strength > 0.0).then(|| {
                Background::Color(palette.primary.weak.color.scale_alpha(0.45 * strength))
            }),
            border: Border::default().rounded(4),
            ..container::Style::default()
        }
    }
}

/// Accent color for a notification kind.
pub fn toast_color(theme: &Theme, kind: ToastKind) -> Color {
    match kind {
        ToastKind::Info => theme.palette().primary,
        ToastKind::Success => connected_color(),
        ToastKind::Error => theme.palette().danger,
    }
}

/// A notification card, faded by `alpha`.
pub fn toast(alpha: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let base = popup(theme);
        container::Style {
            background: base.background.map(|b| b.scale_alpha(alpha)),
            text_color: base.text_color.map(|c| c.scale_alpha(alpha)),
            border: Border {
                color: base.border.color.scale_alpha(alpha),
                ..base.border
            },
            shadow: Shadow {
                color: base.shadow.color.scale_alpha(alpha),
                ..base.shadow
            },
            ..base
        }
    }
}

/// A solid colored strip (toast edge, countdown bar).
pub fn strip(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(color)),
        border: Border::default().rounded(2),
        ..container::Style::default()
    }
}

/// Background of the panes in the main layout.
/// The pane the keyboard works in: [`pane`] with a primary-coloured border.
pub fn pane_active(theme: &Theme) -> container::Style {
    container::Style {
        border: Border {
            color: theme.palette().primary,
            width: 1.5,
            radius: 0.0.into(),
        },
        ..pane(theme)
    }
}

/// A primary-coloured border around a part of a pane (the SQL editor or a
/// result grid) while the keyboard works in it; nothing otherwise.
pub fn active_outline(active: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        border: Border {
            color: if active {
                theme.palette().primary
            } else {
                Color::TRANSPARENT
            },
            width: 1.5,
            radius: 3.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn pane(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(Background::Color(palette.background.base.color)),
        border: Border {
            color: palette.background.strong.color,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    }
}

/// The menu bar at the top.
pub fn bar(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(Background::Color(palette.background.weak.color)),
        ..container::Style::default()
    }
}

/// What makes the strip under the menu bar stand out: orange when something
/// failed, the primary color otherwise.
fn notice_accent(theme: &Theme, failed: bool) -> Color {
    if failed {
        caution_color()
    } else {
        theme.palette().primary
    }
}

/// The strip under the menu bar, in a light tint of its accent.
pub fn notice(failed: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let base = theme.extended_palette().background.base;
        container::Style {
            background: Some(Background::Color(super::anim::mix(
                base.color,
                notice_accent(theme, failed),
                0.15,
            ))),
            text_color: Some(base.text),
            ..container::Style::default()
        }
    }
}

/// The line between the menu bar and the strip.
pub fn notice_line(failed: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        background: Some(Background::Color(notice_accent(theme, failed))),
        ..container::Style::default()
    }
}

/// The outline of what is in the strip, clear enough on its tint.
fn notice_outline(theme: &Theme) -> Border {
    let base = theme.extended_palette().background.base;
    Border {
        color: super::anim::mix(base.color, base.text, 0.55),
        width: 1.0,
        radius: 4.0.into(),
    }
}

/// [`secondary`] in the strip.
pub fn notice_button(theme: &Theme, status: button::Status) -> button::Style {
    let base = secondary(theme, status);
    button::Style {
        background: match status {
            button::Status::Active => Some(Background::Color(
                theme.extended_palette().background.base.color,
            )),
            _ => base.background,
        },
        border: notice_outline(theme),
        ..base
    }
}

/// The progress of a download in the strip: the outline shows how far 100% is.
pub fn notice_progress(theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: Background::Color(theme.extended_palette().background.base.color),
        border: notice_outline(theme),
        ..progress_bar::primary(theme)
    }
}

/// Small print in the strip, where [`weak_text`] is too weak.
pub fn notice_small_print(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().text.scale_alpha(0.7)),
    }
}

/// Header row of a result grid.
pub fn grid_header(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(Background::Color(palette.background.weak.color)),
        ..container::Style::default()
    }
}

/// A button in that row, which lights up a little under the mouse.
pub fn header_button(theme: &Theme, status: button::Status) -> button::Style {
    let palette = theme.extended_palette();
    let lit = match status {
        button::Status::Active | button::Status::Disabled => None,
        button::Status::Hovered => Some(palette.background.strong.color),
        button::Status::Pressed => Some(palette.background.stronger.color),
    };
    button::Style {
        background: lit.map(Background::Color),
        text_color: palette.background.weak.text,
        ..button::Style::default()
    }
}

/// The row numbers of a result grid, which the other columns scroll behind.
pub fn grid_numbers(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(theme.palette().background)),
        ..container::Style::default()
    }
}

/// Every other row of a result grid.
pub fn stripe(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(Background::Color(palette.background.weakest.color)),
        ..container::Style::default()
    }
}

/// Box around an error message; `flash` (1 → 0) makes it glow at first.
pub fn error_box(flash: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let palette = theme.extended_palette();
        container::Style {
            background: Some(Background::Color(super::anim::mix(
                palette.background.base.color,
                palette.danger.base.color,
                0.07 + 0.25 * flash,
            ))),
            border: Border {
                color: palette.danger.base.color,
                width: 1.0 + 2.0 * flash,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        }
    }
}

/// SQL inside an error box.
pub fn code_box(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(Background::Color(palette.background.base.color)),
        border: Border::default().rounded(4),
        ..container::Style::default()
    }
}

/// Behind the part of the SQL that is wrong.
pub fn mistake(theme: &Theme) -> container::Style {
    let danger = theme.extended_palette().danger.base.color;
    container::Style {
        background: Some(Background::Color(danger.scale_alpha(0.22))),
        border: Border {
            color: danger,
            width: 1.0,
            radius: 3.0.into(),
        },
        ..container::Style::default()
    }
}

/// Orange for cautious connections and their confirmations.
pub fn caution_color() -> Color {
    iced::color!(0xd9731a)
}

pub fn caution_text(_theme: &Theme) -> text::Style {
    text::Style {
        color: Some(caution_color()),
    }
}

/// Box around a "you are about to change data" warning. Its text has the normal
/// colour: orange on orange is hard to read.
pub fn caution_box(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(Background::Color(super::anim::mix(
            palette.background.weak.color,
            caution_color(),
            0.15,
        ))),
        text_color: Some(palette.background.base.text),
        border: Border {
            color: caution_color(),
            width: 1.0,
            radius: 4.0.into(),
        },
        ..container::Style::default()
    }
}

/// Orange "do it anyway" button.
pub fn caution_button(theme: &Theme, status: button::Status) -> button::Style {
    let base = button::primary(theme, status);
    let color = match status {
        button::Status::Hovered | button::Status::Pressed => {
            super::anim::mix(caution_color(), Color::BLACK, 0.15)
        }
        button::Status::Disabled => caution_color().scale_alpha(0.5),
        button::Status::Active => caution_color(),
    };
    button::Style {
        background: Some(Background::Color(color)),
        text_color: Color::WHITE,
        ..base
    }
}

/// Background of a selected result cell.
pub fn selected_cell(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(theme.palette().primary.scale_alpha(0.22))),
        ..container::Style::default()
    }
}

/// Behind the blocks in a drawing of related rows.
pub fn drawing(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(Background::Color(palette.background.weakest.color)),
        ..container::Style::default()
    }
}

/// The lines between the blocks.
pub fn relation(theme: &Theme) -> Color {
    let weak = super::anim::mix(theme.palette().background, theme.palette().text, 0.5);
    super::anim::mix(theme.palette().primary, weak, 0.45)
}

/// A row, or a list of rows, in a drawing. The row it `starts` from has an
/// accent border.
pub fn block(starts: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let palette = theme.extended_palette();
        let (color, width) = if starts {
            (theme.palette().primary, 2.0)
        } else {
            (palette.background.strong.color, 1.0)
        };
        container::Style {
            background: Some(Background::Color(palette.background.base.color)),
            text_color: Some(palette.background.base.text),
            border: Border {
                color,
                width,
                radius: 6.0.into(),
            },
            shadow: Shadow {
                color: Color::BLACK.scale_alpha(0.13),
                offset: Vector::new(0.0, 1.0),
                blur_radius: 4.0,
            },
            ..container::Style::default()
        }
    }
}

pub fn block_header(starts: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let palette = theme.extended_palette();
        let color = if starts {
            super::anim::mix(palette.background.base.color, theme.palette().primary, 0.22)
        } else {
            palette.background.weak.color
        };
        container::Style {
            background: Some(Background::Color(color)),
            border: Border {
                radius: iced::border::top(if starts { 4.0 } else { 5.0 }),
                ..Border::default()
            },
            ..container::Style::default()
        }
    }
}

/// The accent color for a text in a block: closer to the color of ordinary text,
/// as the accent itself is hard to read there.
pub fn block_accent(theme: &Theme) -> Color {
    let palette = theme.palette();
    let much = if theme.extended_palette().is_dark {
        0.6
    } else {
        0.2
    };
    super::anim::mix(palette.primary, palette.text, much)
}

pub fn block_accent_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(block_accent(theme)),
    }
}

/// Secondary text in a block; [`weak_text`] is too weak on its header.
pub fn block_weak_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().text.scale_alpha(0.7)),
    }
}

pub fn block_error_text(theme: &Theme) -> text::Style {
    let palette = theme.palette();
    let much = if theme.extended_palette().is_dark {
        0.4
    } else {
        0.0
    };
    text::Style {
        color: Some(super::anim::mix(palette.danger, palette.text, much)),
    }
}

/// A button in a block that is only a text in the accent color.
pub fn link(theme: &Theme, status: button::Status) -> button::Style {
    let base = flat(theme, status);
    button::Style {
        text_color: match status {
            button::Status::Active => block_accent(theme),
            _ => base.text_color,
        },
        ..base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(background: Option<Background>) -> Color {
        match background {
            Some(Background::Color(color)) => color,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn texts_in_a_block_are_readable_in_both_themes() {
        for theme in [Theme::Light, Theme::Dark] {
            let base = color(block(false)(&theme).background);
            let over = |c: Color| super::super::anim::mix(base, Color { a: 1.0, ..c }, c.a);
            let lit = over(color(selected_cell(&theme).background));
            let headers = [true, false].map(|s| color(block_header(s)(&theme).background));
            let check = |text: Color, on: Color, what: &str| {
                let solid = super::super::anim::mix(on, Color { a: 1.0, ..text }, text.a);
                let contrast = on.relative_contrast(solid);
                assert!(contrast >= 4.5, "{theme}, {what}: {contrast}");
            };
            for on in [base, lit, headers[0], headers[1]] {
                check(
                    link(&theme, button::Status::Active).text_color,
                    on,
                    "accent",
                );
                check(block_accent_text(&theme).color.unwrap(), on, "mark");
                check(block_weak_text(&theme).color.unwrap(), on, "weak");
            }
            check(block_error_text(&theme).color.unwrap(), base, "error");
            let hovered = link(&theme, button::Status::Hovered);
            check(hovered.text_color, color(hovered.background), "hovered");
        }
    }

    /// The usual minimums: 4.5 for text, 3 for the outline of a control.
    #[test]
    fn the_strip_is_readable_in_both_themes() {
        for theme in [Theme::Light, Theme::Dark] {
            for failed in [false, true] {
                let strip = notice(failed)(&theme);
                let tint = color(strip.background);
                let contrast = |c: Color| {
                    let solid = super::super::anim::mix(tint, Color { a: 1.0, ..c }, c.a);
                    tint.relative_contrast(solid)
                };
                let what = format!("{theme}, failed: {failed}");
                assert!(contrast(strip.text_color.unwrap()) >= 4.5, "{what}");
                let small = notice_small_print(&theme).color.unwrap();
                assert!(contrast(small) >= 4.5, "{what}: {}", contrast(small));
                let outline = notice_button(&theme, button::Status::Active).border.color;
                assert!(contrast(outline) >= 3.0, "{what}: {}", contrast(outline));
                assert_eq!(notice_progress(&theme).border.color, outline);
                assert_ne!(tint, color(bar(&theme).background), "{what}");
            }
        }
    }
}
