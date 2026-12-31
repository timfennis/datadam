//! The icon of a database type.

use iced::Element;

use crate::ui::icon::{Icon, icon, icon_in};
use datadam_core::domain::DriverKind;

pub const WIDTH: f32 = 20.0;

pub fn driver_icon<'a, M: 'a>(kind: DriverKind) -> Element<'a, M> {
    icon(animal(kind), WIDTH, 1.0)
}

/// For on a primary button, in the colour of its text.
pub fn driver_icon_on_primary<'a, M: 'a>(kind: DriverKind) -> Element<'a, M> {
    icon_in(animal(kind), WIDTH, |theme| {
        theme.extended_palette().primary.base.text
    })
}

pub(super) fn animal(kind: DriverKind) -> Icon {
    match kind {
        DriverKind::MySql => Icon::MySql,
        DriverKind::MariaDb => Icon::MariaDb,
        DriverKind::Postgres => Icon::Postgres,
    }
}
