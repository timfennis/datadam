//! A soft background behind a row while the mouse is on it.
//!
//! A container does not know about the mouse, and a `mouse_area` only notices
//! when the mouse moves, not when the rows scroll under it.

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget};
use iced::advanced::{layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector};

use crate::ui::style;

pub fn row_light<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(RowLight {
        content: content.into(),
    })
}

struct RowLight<'a, Message> {
    content: Element<'a, Message>,
}

/// Whether the mouse was on the row, to draw again only when that changes.
#[derive(Default)]
struct State {
    lit: bool,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for RowLight<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        let lit = cursor.is_over(layout.bounds());
        let state = tree.state.downcast_mut::<State>();
        if state.lit != lit {
            state.lit = lit;
            shell.request_redraw();
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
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
        // The mouse of this frame, so it is right after scrolling too.
        if cursor.is_over(layout.bounds()) {
            let look = style::lit_row(theme);
            if let Some(background) = look.background {
                let quad = renderer::Quad {
                    bounds: layout.bounds(),
                    border: look.border,
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(quad, background);
            }
        }
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            defaults,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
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
    use iced::advanced::renderer::Headless;
    use iced::widget::space;
    use iced::{Point, window};
    use iced_test::core::clipboard;
    use iced_test::futures::futures::executor::block_on;
    use iced_test::runtime::user_interface::{Cache, State, UserInterface};

    /// The window only draws again when a widget asks for it.
    #[test]
    fn it_asks_to_be_drawn_when_the_mouse_comes_or_goes() {
        let renderer = <iced::Renderer as Headless>::new(style::SANS, 14.0.into(), None);
        let mut renderer = block_on(renderer).expect("a headless renderer");
        let row = row_light::<()>(space().width(50).height(24));
        let size = Size::new(100.0, 100.0);
        let mut ui = UserInterface::build(row, size, Cache::default(), &mut renderer);
        for (y, asks) in [(50.0, false), (10.0, true), (12.0, false), (50.0, true)] {
            let position = Point::new(20.0, y);
            let event = Event::Mouse(mouse::Event::CursorMoved { position });
            let (state, _) = ui.update(
                &[event],
                mouse::Cursor::Available(position),
                &mut renderer,
                &mut clipboard::Null,
                &mut Vec::new(),
            );
            let State::Updated { redraw_request, .. } = state else {
                panic!("outdated");
            };
            let asked = redraw_request == window::RedrawRequest::NextFrame;
            assert_eq!(asked, asks, "{y}");
        }
    }
}
