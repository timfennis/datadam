//! A thin scrollbar over the right edge of what scrolls below it. It is there
//! while the mouse is over that or it scrolls, and takes no room.
//!
//! [`Bar`] and [`Scroll`] are for the scrollbar of the tabs too.

use std::time::{Duration, Instant};

use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, Scrollable};
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget};
use iced::advanced::{layout, mouse, overlay, renderer};
use iced::{Animation, Border, Element, Event, Fill, Length, Point, Rectangle, Size, Vector};
use iced::{touch, window};

use crate::ui::style;

const BAR: f32 = 5.0;
/// Where the scrollbar takes the mouse: this far from the edge to the left and
/// to the right. What is closer to the edge of a row can not be clicked.
const INSIDE: f32 = 6.0;
const OUTSIDE: f32 = 2.0;
const LEAST_THUMB: f32 = 24.0;
/// How long a scrollbar takes to come and go.
const COMES: Duration = Duration::from_millis(200);
/// How long it stays after something scrolled without the mouse over it.
const STAYS: Duration = Duration::from_millis(1000);

/// `content` is a scrollable that hides its own scrollbar, or has that inside.
/// Without `animate` the scrollbar comes and goes at once. `scrolled` tells where
/// the user scrolled to, and not what the app or a shorter content did.
pub fn thin_scroll<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    animate: bool,
    scrolled: fn(f32) -> Message,
) -> Element<'a, Message> {
    Element::new(ThinScroll {
        content: content.into(),
        animate,
        scrolled,
    })
}

#[derive(Clone, Copy)]
pub(super) enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    fn of(self, x: f32, y: f32) -> f32 {
        match self {
            Axis::Horizontal => x,
            Axis::Vertical => y,
        }
    }
}

/// How far something is scrolled, and how long the view and all of it are.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Scroll {
    pub offset: f32,
    pub view: f32,
    pub content: f32,
}

impl Scroll {
    /// How far it can scroll: 0 when all fits.
    pub fn most(self) -> f32 {
        (self.content - self.view).max(0.0)
    }

    /// Where the thumb starts and how long it is, when not all fits.
    pub fn thumb(self) -> Option<(f32, f32)> {
        (self.most() > 0.0).then(|| {
            let length = (self.view * self.view / self.content)
                .max(LEAST_THUMB)
                .min(self.view);
            (self.offset / self.most() * (self.view - length), length)
        })
    }

    /// The offset for which the thumb starts at `start`.
    fn with_thumb_at(self, start: f32) -> f32 {
        let room = self.thumb().map_or(0.0, |(_, length)| self.view - length);
        if room <= 0.0 {
            return 0.0;
        }
        (start / room).clamp(0.0, 1.0) * self.most()
    }
}

/// Reads how far the scrollable in `content` is scrolled, after scrolling it
/// when `to` is set.
pub(super) fn scroll<Message>(
    content: &mut Element<'_, Message>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &iced::Renderer,
    axis: Axis,
    to: Option<f32>,
) -> Scroll {
    struct Sync {
        axis: Axis,
        to: Option<f32>,
        scroll: Scroll,
    }

    impl Operation for Sync {
        // Not to what scrolls inside it.
        fn traverse(&mut self, _operate: &mut dyn FnMut(&mut dyn Operation)) {}

        fn scrollable(
            &mut self,
            _id: Option<&Id>,
            bounds: Rectangle,
            content_bounds: Rectangle,
            translation: Vector,
            state: &mut dyn Scrollable,
        ) {
            if let Some(to) = self.to {
                state.scroll_to(match self.axis {
                    Axis::Horizontal => AbsoluteOffset {
                        x: Some(to),
                        y: None,
                    },
                    Axis::Vertical => AbsoluteOffset {
                        x: None,
                        y: Some(to),
                    },
                });
            }
            self.scroll = Scroll {
                offset: self
                    .to
                    .unwrap_or(self.axis.of(translation.x, translation.y)),
                view: self.axis.of(bounds.width, bounds.height),
                content: self.axis.of(content_bounds.width, content_bounds.height),
            };
        }
    }

    let mut sync = Sync {
        axis,
        to,
        scroll: Scroll::default(),
    };
    content
        .as_widget_mut()
        .operate(tree, layout, renderer, &mut sync);
    sync.scroll
}

/// When a scrollbar is there, and what the mouse does with it.
pub(super) struct Bar {
    pub scroll: Scroll,
    /// Where on the thumb the mouse holds it.
    grabbed: Option<f32>,
    over: bool,
    over_bar: bool,
    /// It scrolled since the last frame.
    scrolled: bool,
    /// Until when the scrollbar stays because of that.
    stays: Option<Instant>,
    shown: Animation<bool>,
    /// The time of the last frame.
    now: Instant,
}

impl Bar {
    pub fn new() -> Self {
        Self {
            scroll: Scroll::default(),
            grabbed: None,
            over: false,
            over_bar: false,
            scrolled: false,
            stays: None,
            shown: Animation::new(false).duration(COMES),
            now: Instant::now(),
        }
    }

    pub fn scrolled_to(&mut self, scroll: Scroll) {
        self.scrolled |= self.scroll.offset != scroll.offset;
        self.scroll = scroll;
    }

    /// `over` is whether the mouse is over all of it, `over_bar` over the part
    /// that takes the mouse for the scrollbar.
    pub fn mouse<Message>(&mut self, over: bool, over_bar: bool, shell: &mut Shell<'_, Message>) {
        let scrolls = self.scroll.thumb().is_some();
        let (over, over_bar) = (scrolls && over, scrolls && over_bar);
        if (self.over, self.over_bar) != (over, over_bar) {
            (self.over, self.over_bar) = (over, over_bar);
            shell.request_redraw();
        }
        if !scrolls {
            self.grabbed = None;
        }
    }

    /// Where to scroll to, when the event is for the scrollbar. `along` is how
    /// far a point is from where the scrollbar starts.
    pub fn drag(
        &mut self,
        event: &Event,
        cursor: mouse::Cursor,
        along: impl Fn(Point) -> f32,
    ) -> Option<f32> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if self.over_bar => {
                let at = along(cursor.position()?);
                let (start, length) = self.scroll.thumb()?;
                let on_thumb = at - start;
                // Next to the thumb, its middle comes to the mouse.
                let held = if (0.0..=length).contains(&on_thumb) {
                    on_thumb
                } else {
                    length / 2.0
                };
                self.grabbed = Some(held);
                Some(self.scroll.with_thumb_at(at - held))
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => self
                .grabbed
                .map(|held| self.scroll.with_thumb_at(along(*position) - held)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                self.grabbed.take().map(|_| self.scroll.offset)
            }
            _ => None,
        }
    }

    pub fn is_grabbed(&self) -> bool {
        self.grabbed.is_some()
    }

    /// Whether the mouse is on it or holds it.
    pub fn has_mouse(&self) -> bool {
        self.over_bar || self.is_grabbed()
    }

    /// After every event: lets the scrollbar come or go at the start of a frame.
    pub fn after<Message>(&mut self, event: &Event, animate: bool, shell: &mut Shell<'_, Message>) {
        let Event::Window(window::Event::RedrawRequested(now)) = *event else {
            if self.scrolled {
                shell.request_redraw();
            }
            return;
        };
        self.now = now;
        if std::mem::take(&mut self.scrolled) {
            self.stays = Some(now + STAYS);
        }
        self.stays = self.stays.filter(|until| now < *until);
        let wanted = self.over || self.is_grabbed() || self.stays.is_some();
        if self.shown.value() != wanted {
            self.shown.go_mut(wanted, now);
        }
        if animate && self.shown.is_animating(now) {
            shell.request_redraw();
        } else if let Some(until) = self.stays {
            shell.request_redraw_at(until);
        }
    }

    /// Draws the thumb, if it is there, at `bounds`.
    pub fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        bounds: Rectangle,
        animate: bool,
    ) {
        let strength = if animate {
            self.shown.interpolate(0.0, 1.0, self.now)
        } else {
            f32::from(u8::from(self.shown.value()))
        };
        if strength == 0.0 {
            return;
        }
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: Border::default().rounded(bounds.width.min(bounds.height) / 2.0),
                ..renderer::Quad::default()
            },
            style::thin_scrollbar(theme, self.has_mouse()).scale_alpha(strength),
        );
    }
}

struct ThinScroll<'a, Message> {
    content: Element<'a, Message>,
    animate: bool,
    scrolled: fn(f32) -> Message,
}

impl<Message> ThinScroll<'_, Message> {
    /// `layout` is that of the content.
    fn sync(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        to: Option<f32>,
    ) {
        let content = &mut tree.children[0];
        let now = scroll(
            &mut self.content,
            content,
            layout,
            renderer,
            Axis::Vertical,
            to,
        );
        tree.state.downcast_mut::<Bar>().scrolled_to(now);
    }

    /// `before` is the offset before an event.
    fn tell(&self, tree: &Tree, before: f32, shell: &mut Shell<'_, Message>) {
        let now = tree.state.downcast_ref::<Bar>().scroll.offset;
        if now != before {
            shell.publish((self.scrolled)(now));
        }
    }
}

fn strip(bounds: Rectangle) -> Rectangle {
    Rectangle {
        x: bounds.x + bounds.width - INSIDE,
        width: INSIDE + OUTSIDE,
        ..bounds
    }
}

/// The mouse for what is below the scrollbar.
fn below(bar: &Bar, cursor: mouse::Cursor) -> mouse::Cursor {
    if bar.has_mouse() {
        mouse::Cursor::Unavailable
    } else {
        cursor
    }
}

/// Whether an event scrolls what is below the mouse, whatever is over that.
pub(super) fn scrolls(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(mouse::Event::WheelScrolled { .. })
            | Event::Touch(touch::Event::FingerMoved { .. })
    )
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for ThinScroll<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Bar>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Bar::new())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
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
        let content = self.content.as_widget_mut();
        let node = content.layout(&mut tree.children[0], renderer, limits);
        self.sync(tree, Layout::new(&node), renderer, None);
        layout::Node::with_children(node.size(), vec![node])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = layout.children().next().unwrap();
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], content, renderer, operation);
        self.sync(tree, content, renderer, None);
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
        let content = layout.children().next().unwrap();
        let bounds = layout.bounds();
        let bar = tree.state.downcast_mut::<Bar>();
        let before = bar.scroll.offset;
        let over_bar = cursor.is_over(strip(bounds));
        bar.mouse(over_bar || cursor.is_over(bounds), over_bar, shell);
        if let Some(to) = bar.drag(event, cursor, |at| at.y - bounds.y) {
            self.sync(tree, content, renderer, Some(to));
            // As iced rounds it.
            self.sync(tree, content, renderer, None);
            self.tell(tree, before, shell);
            shell.capture_event();
            shell.request_redraw();
            return;
        }
        let cursor = match scrolls(event) {
            true => cursor,
            false => below(bar, cursor),
        };
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            content,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        self.sync(tree, content, renderer, None);
        self.tell(tree, before, shell);
        let bar = tree.state.downcast_mut::<Bar>();
        bar.after(event, self.animate, shell);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let bar = tree.state.downcast_ref::<Bar>();
        if bar.is_grabbed() {
            return mouse::Interaction::Idle;
        }
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().unwrap(),
            below(bar, cursor),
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
        let bar = tree.state.downcast_ref::<Bar>();
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            defaults,
            layout.children().next().unwrap(),
            below(bar, cursor),
            viewport,
        );
        let Some((start, length)) = bar.scroll.thumb() else {
            return;
        };
        let bounds = layout.bounds();
        let thumb = Rectangle {
            x: bounds.x + bounds.width - BAR,
            y: bounds.y + start,
            width: BAR,
            height: length,
        };
        // Above the content, which is in layers of its own.
        renderer.with_layer(bounds, |renderer| {
            bar.draw(renderer, theme, thumb, self.animate);
        });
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
            layout.children().next().unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}
