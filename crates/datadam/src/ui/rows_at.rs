//! The rows of the navigator, each at its own place. A row can be cut off at
//! the bottom, while the list around it folds: a container would press what is
//! in it together instead. Behind the rows are the lines between the levels.

use std::collections::HashMap;

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget};
use iced::advanced::{layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

use crate::ui::style;

pub struct RowAt<'a, Message> {
    /// Which row it is: with it, it keeps its state (a tooltip, the first click
    /// of two) when other rows come or go before it.
    pub key: u64,
    pub top: f32,
    pub height: f32,
    /// How much of the height is not cut off.
    pub shown: f32,
    pub content: Element<'a, Message>,
}

/// A line of 1 px wide.
#[derive(Clone, Copy, Debug)]
pub struct LineAt {
    pub x: f32,
    pub top: f32,
    pub height: f32,
    pub lit: bool,
}

/// As wide as there is room, and `height` high.
pub fn rows_at<'a, Message: 'a>(
    rows: Vec<RowAt<'a, Message>>,
    lines: Vec<LineAt>,
    height: f32,
) -> Element<'a, Message> {
    let keys = rows.iter().map(|r| r.key).collect();
    let (places, rows) = rows
        .into_iter()
        .map(|r| (Place(r.top, r.height, r.shown), r.content))
        .unzip();
    Element::new(RowsAt {
        keys,
        rows,
        places,
        lines,
        height,
    })
}

/// The top of a row, its height, and how much of that is shown.
struct Place(f32, f32, f32);

struct RowsAt<'a, Message> {
    keys: Vec<u64>,
    rows: Vec<Element<'a, Message>>,
    places: Vec<Place>,
    lines: Vec<LineAt>,
    height: f32,
}

/// Which rows the state in the tree is of.
struct Keys(Vec<u64>);

impl Place {
    fn is_cut(&self) -> bool {
        self.2 < self.1
    }

    /// The part of a row that can be seen.
    fn seen(&self, row: Layout<'_>) -> Rectangle {
        Rectangle {
            height: self.2,
            ..row.bounds()
        }
    }

    /// The mouse, unless it is on the part that is cut off: another row is there.
    fn cursor(&self, cursor: mouse::Cursor, row: Layout<'_>) -> mouse::Cursor {
        if self.is_cut() && !cursor.is_over(self.seen(row)) {
            mouse::Cursor::Unavailable
        } else {
            cursor
        }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for RowsAt<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Keys>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Keys(self.keys.clone()))
    }

    fn children(&self) -> Vec<Tree> {
        self.rows.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let keys = tree.state.downcast_mut::<Keys>();
        if keys.0 != self.keys {
            let old = std::mem::replace(&mut keys.0, self.keys.clone());
            let mut old: HashMap<_, _> = old.into_iter().zip(tree.children.drain(..)).collect();
            let rows = self.keys.iter().zip(&self.rows);
            let kept = rows.map(|(key, row)| old.remove(key).unwrap_or_else(|| Tree::new(row)));
            tree.children = kept.collect();
        }
        tree.diff_children(&self.rows);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        let rows = self.rows.iter_mut().zip(&mut tree.children);
        let nodes = rows.zip(&self.places).map(|((row, tree), place)| {
            let limits = layout::Limits::new(Size::ZERO, Size::new(width, place.1));
            let node = row.as_widget_mut().layout(tree, renderer, &limits);
            node.move_to(Point::new(0.0, place.0))
        });
        layout::Node::with_children(Size::new(width, self.height), nodes.collect())
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            let rows = self.rows.iter_mut().zip(&mut tree.children);
            for ((row, tree), layout) in rows.zip(layout.children()) {
                row.as_widget_mut()
                    .operate(tree, layout, renderer, operation);
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let rows = self.rows.iter_mut().zip(&mut tree.children);
        for (((row, tree), layout), place) in rows.zip(layout.children()).zip(&self.places) {
            row.as_widget_mut().update(
                tree,
                event,
                layout,
                place.cursor(cursor, layout),
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let rows = self.rows.iter().zip(&tree.children);
        rows.zip(layout.children())
            .zip(&self.places)
            .map(|(((row, tree), layout), place)| {
                let cursor = place.cursor(cursor, layout);
                row.as_widget()
                    .mouse_interaction(tree, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        defaults: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let origin = layout.position();
        for line in &self.lines {
            let bounds = Rectangle {
                x: origin.x + line.x,
                y: origin.y + line.top,
                width: 1.0,
                height: line.height,
            };
            if let Some(bounds) = bounds.intersection(viewport) {
                let quad = renderer::Quad {
                    bounds,
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(quad, style::level_line(theme, line.lit));
            }
        }
        let rows = self.rows.iter().zip(&tree.children);
        for (((row, tree), layout), place) in rows.zip(layout.children()).zip(&self.places) {
            let Some(seen) = place.seen(layout).intersection(viewport) else {
                continue;
            };
            let cursor = place.cursor(cursor, layout);
            let draw = |renderer: &mut iced::Renderer, viewport: &Rectangle| {
                row.as_widget()
                    .draw(tree, renderer, theme, defaults, layout, cursor, viewport);
            };
            if place.is_cut() {
                renderer.with_layer(seen, |renderer| draw(renderer, &seen));
            } else {
                draw(renderer, viewport);
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        overlay::from_children(
            &mut self.rows,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::{mouse_area, space};

    /// The part that is cut off is still there, behind the next row.
    #[test]
    fn a_click_goes_to_the_row_that_shows_there() {
        let row = |name, top, shown| RowAt {
            key: top as u64,
            top,
            height: 24.0,
            shown,
            content: mouse_area(space().width(100).height(24))
                .on_press(name)
                .into(),
        };
        for (y, name) in [(5.0, "cut off"), (15.0, "next"), (33.0, "next")] {
            let rows = vec![row("cut off", 0.0, 10.0), row("next", 10.0, 24.0)];
            let rows = rows_at(rows, Vec::new(), 34.0);
            let mut ui = iced_test::Simulator::with_size(style::settings(), (100.0, 100.0), rows);
            ui.point_at(Point::new(20.0, y));
            let _ = ui.simulate(iced_test::simulator::click());
            let sent: Vec<_> = ui.into_messages().collect();
            assert_eq!(sent, [name], "{y}");
        }
    }
}
