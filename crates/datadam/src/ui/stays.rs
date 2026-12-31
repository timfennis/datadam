//! Rows that stay at the top while what they belong to scrolls below them.

use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget};
use iced::advanced::{layout, mouse, overlay, renderer};
use iced::{Element, Event, Fill, Length, Rectangle, Size, Vector};

use crate::app::NavView;
use crate::ui::thin_scroll::{Axis, scroll, scrolls};

/// What the app wants to hear. iced itself says nothing when everything fits.
pub struct Tell<Message> {
    pub known: NavView,
    /// Where the view is, when that is not `known`.
    pub view: fn(NavView) -> Message,
    /// Sent after that.
    pub settled: Option<Message>,
}

/// `content` is a scrollable. The rows have their top in the view, the one that
/// covers the others first. With `to` the view is there.
pub fn stays<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    rows: Vec<(f32, Element<'a, Message>)>,
    to: Option<f32>,
    tell: Tell<Message>,
) -> Element<'a, Message> {
    let (tops, rows): (_, Vec<_>) = rows.into_iter().unzip();
    let mut children = vec![content.into()];
    children.extend(rows);
    Element::new(Stays {
        children,
        tops,
        to,
        tell,
    })
}

struct Stays<'a, Message> {
    /// The content, and then the rows.
    children: Vec<Element<'a, Message>>,
    tops: Vec<f32>,
    to: Option<f32>,
    tell: Tell<Message>,
}

/// The mouse for each of the children: only one of them has it.
fn cursors(layout: Layout<'_>, cursor: mouse::Cursor) -> impl Fn(usize) -> mouse::Cursor {
    let mut rows = layout.children().enumerate().skip(1);
    let on = match cursor.is_over(layout.bounds()) {
        true => rows.find(|(_, row)| cursor.is_over(row.bounds())),
        false => None,
    };
    let on = on.map_or(0, |(i, _)| i);
    move |child| {
        if child == on {
            cursor
        } else {
            mouse::Cursor::Unavailable
        }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Stays<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let mut children = self.children.iter_mut().zip(&mut tree.children);
        let (content, state) = children.next().unwrap();
        let node = content.as_widget_mut().layout(state, renderer, limits);
        if let Some(to) = self.to {
            let layout = Layout::new(&node);
            scroll(content, state, layout, renderer, Axis::Vertical, Some(to));
        }
        let size = node.size();
        let limits = layout::Limits::new(Size::ZERO, size);
        let mut nodes = vec![node];
        for ((row, state), top) in children.zip(&self.tops) {
            let node = row.as_widget_mut().layout(state, renderer, &limits);
            nodes.push(node.translate(Vector::new(0.0, *top)));
        }
        layout::Node::with_children(size, nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let children = self.children.iter_mut().zip(&mut tree.children);
        for ((child, tree), layout) in children.zip(layout.children()) {
            child
                .as_widget_mut()
                .operate(tree, layout, renderer, operation);
        }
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
        let cursor_of = cursors(layout, cursor);
        let children = self.children.iter_mut().zip(&mut tree.children);
        // The rows first, as they are on top.
        for (i, ((child, tree), layout)) in children.zip(layout.children()).enumerate().rev() {
            let cursor = match i {
                0 if scrolls(event) => cursor,
                _ => cursor_of(i),
            };
            child.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        let content = layout.children().next().unwrap();
        let now = scroll(
            &mut self.children[0],
            &mut tree.children[0],
            content,
            renderer,
            Axis::Vertical,
            None,
        );
        let view = NavView {
            top: now.offset,
            size: content.bounds().size(),
        };
        if view != self.tell.known {
            shell.publish((self.tell.view)(view));
            self.tell.known = view;
        }
        if let Some(settled) = self.tell.settled.take() {
            shell.publish(settled);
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
        let cursor_of = cursors(layout, cursor);
        let children = self.children.iter().zip(&tree.children);
        let children = children.zip(layout.children()).enumerate();
        children
            .map(|(i, ((child, tree), layout))| {
                let child = child.as_widget();
                child.mouse_interaction(tree, layout, cursor_of(i), viewport, renderer)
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
        let cursor_of = cursors(layout, cursor);
        let view = layout.bounds().intersection(viewport);
        let children = self.children.iter().zip(&tree.children);
        let mut children = children.zip(layout.children()).enumerate();
        if let Some((i, ((content, tree), layout))) = children.next() {
            content.as_widget().draw(
                tree,
                renderer,
                theme,
                defaults,
                layout,
                cursor_of(i),
                viewport,
            );
        }
        for (i, ((row, tree), layout)) in children.rev() {
            let Some(seen) = view.and_then(|v| v.intersection(&layout.bounds())) else {
                continue;
            };
            // Each in a layer of its own: the texts and icons of a layer are
            // above all of its backgrounds.
            renderer.with_layer(seen, |renderer| {
                let quad = renderer::Quad {
                    bounds: seen,
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(quad, theme.extended_palette().background.base.color);
                let row = row.as_widget();
                row.draw(tree, renderer, theme, defaults, layout, cursor_of(i), &seen);
            });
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
        let children = &mut self.children;
        overlay::from_children(children, tree, layout, renderer, viewport, translation)
    }
}
