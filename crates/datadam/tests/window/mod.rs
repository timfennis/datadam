//! A window without a screen, for tests of the mouse, the keyboard and the look.

// Each test file uses its own part of this.
#![allow(dead_code)]

use std::cell::RefCell;
use std::time::Instant;

use datadam::app::{App, Message};
use datadam::ui::icon::Icon;
use iced::advanced::renderer::Headless;
use iced::advanced::widget::operation::{Outcome, black_box};
use iced::advanced::widget::{Id, Operation};
use iced::keyboard::key::Named;
use iced::{Event, Point, Rectangle, Size, Task, mouse, window};
use iced_test::core::clipboard;
use iced_test::futures::futures::StreamExt;
use iced_test::futures::futures::executor::block_on;
use iced_test::runtime::user_interface::{Cache, State, UserInterface};
use iced_test::runtime::{Action, task};
use iced_test::selector::{Candidate, Selector};

/// A window that keeps the widget state (hover, focus) between events, as the
/// real one does, and handles every message.
pub struct Window {
    pub app: App,
    pub size: Size,
    cache: Cache,
    renderer: iced::Renderer,
    pub cursor: mouse::Cursor,
    /// Every message so far.
    pub sent: Vec<Message>,
    /// What the app wants to have done, for a test to run or drop.
    pub tasks: Vec<Task<Message>>,
    /// How much of the height of the widget with the focus was in view after
    /// the last operation, such as moving the focus. Everything else here lays
    /// out the window again; the real one waits with that for the next message.
    pub focus_in_view: Option<f32>,
    /// The time of the last frame.
    pub now: Instant,
    /// When the widgets want the next frame, after the last event.
    pub next_frame: window::RedrawRequest,
    /// Messages, such as an answer of the worker, that the app hears just before
    /// those of the next event. That event still sees the window without them.
    pub queued: Vec<Message>,
}

impl Window {
    pub fn new(app: App, size: (f32, f32)) -> Self {
        let mut window = Self {
            app,
            size: size.into(),
            cache: Cache::default(),
            renderer: headless(),
            cursor: mouse::Cursor::Unavailable,
            sent: Vec::new(),
            tasks: Vec::new(),
            focus_in_view: None,
            now: Instant::now(),
            next_frame: window::RedrawRequest::Wait,
            queued: Vec::new(),
        };
        // The app knows the size of its window from the first frame on.
        window.move_to(Point::ORIGIN);
        window
    }

    pub fn send(&mut self, events: Vec<Event>) {
        for event in events {
            let mut ui = UserInterface::build(
                self.app.view(),
                self.size,
                std::mem::take(&mut self.cache),
                &mut self.renderer,
            );
            let mut messages = std::mem::take(&mut self.queued);
            let (state, _) = ui.update(
                &[event],
                self.cursor,
                &mut self.renderer,
                &mut clipboard::Null,
                &mut messages,
            );
            self.next_frame = match state {
                State::Updated { redraw_request, .. } => redraw_request,
                State::Outdated => window::RedrawRequest::NextFrame,
            };
            self.cache = ui.into_cache();
            for message in messages {
                self.sent.push(message.clone());
                self.tasks.push(self.app.update(message));
            }
        }
    }

    /// Handles a message, and does everything the app wants to have done after
    /// it, such as moving the focus.
    pub async fn update(&mut self, message: Message) {
        self.tasks.clear();
        let task = self.app.update(message);
        self.finish(task).await;
    }

    /// Does what the app wants to have done after an earlier message.
    pub async fn finish(&mut self, task: Task<Message>) {
        let mut tasks = vec![task];
        while let Some(task) = tasks.pop() {
            let Some(mut actions) = task::into_stream(task) else {
                continue;
            };
            while let Some(action) = actions.next().await {
                match action {
                    Action::Output(message) => tasks.push(self.app.update(message)),
                    Action::Widget(operation) => self.operate(operation),
                    _ => {}
                }
            }
        }
    }

    pub fn operate(&mut self, operation: Box<dyn Operation>) {
        let mut ui = UserInterface::build(
            self.app.view(),
            self.size,
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        );
        let mut next = Some(operation);
        while let Some(mut operation) = next.take() {
            ui.operate(&self.renderer, operation.as_mut());
            if let Outcome::Chain(chained) = operation.finish() {
                next = Some(chained);
            }
        }
        let window = Rectangle::with_size(self.size);
        let mut find = move |c: Candidate<'_>| match c {
            Candidate::Focusable { bounds, state, .. } if state.is_focused() => {
                let seen = c.visible_bounds().and_then(|v| v.intersection(&window));
                Some(seen.map_or(0.0, |v| v.height) / bounds.height)
            }
            _ => None,
        };
        let mut find = Selector::find(&mut find);
        ui.operate(&self.renderer, &mut black_box(&mut find));
        self.focus_in_view = match find.finish() {
            Outcome::Some(found) => found,
            _ => None,
        };
        self.cache = ui.into_cache();
    }

    pub fn bounds(&self, label: &str) -> Option<Rectangle> {
        let mut find = Selector::find(label);
        self.look(&mut black_box(&mut find));
        match find.finish() {
            Outcome::Some(found) => found.map(|found| found.bounds()),
            _ => None,
        }
    }

    pub fn shows(&self, label: &str) -> bool {
        self.bounds(label).is_some()
    }

    pub fn move_to(&mut self, position: Point) {
        self.cursor = mouse::Cursor::Available(position);
        self.send(vec![Event::Mouse(mouse::Event::CursorMoved { position })]);
    }

    pub fn hover(&mut self, label: &str) {
        let bounds = self.bounds(label).unwrap_or_else(|| panic!("no {label}"));
        self.move_to(bounds.center());
    }

    /// Every place in view that shows this text, scrolled as it is now, from
    /// the top down.
    pub fn visible_all(&mut self, label: &str) -> Vec<Rectangle> {
        let label = label.to_string();
        let mut found = self.select(move |candidate: Candidate<'_>| match candidate {
            Candidate::Text {
                content,
                visible_bounds,
                ..
            } if content == label => visible_bounds,
            _ => None,
        });
        found.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
        found
    }

    pub fn visible(&mut self, label: &str) -> Option<Rectangle> {
        self.visible_all(label).into_iter().next()
    }

    /// Where the widget with this id is, before scrolling.
    pub fn with_id(&mut self, wanted: Id) -> Option<Rectangle> {
        let found = self.select(move |candidate: Candidate<'_>| match candidate {
            Candidate::Container { id, bounds, .. } if id == Some(&wanted) => Some(bounds),
            _ => None,
        });
        found.first().copied()
    }

    /// The texts that start in a part of the window, before scrolling.
    pub fn texts_in(&mut self, part: Rectangle) -> Vec<Rectangle> {
        self.select(move |candidate: Candidate<'_>| match candidate {
            Candidate::Text { bounds, .. } if part.contains(bounds.position()) => Some(bounds),
            _ => None,
        })
    }

    /// Unlike a [`iced_test::Simulator`], this keeps what was scrolled.
    pub fn select(
        &mut self,
        pick: impl FnMut(Candidate<'_>) -> Option<Rectangle> + Send,
    ) -> Vec<Rectangle> {
        let mut ui = UserInterface::build(
            self.app.view(),
            self.size,
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        );
        let mut find = pick.find_all();
        ui.operate(&self.renderer, &mut black_box(&mut find));
        self.cache = ui.into_cache();
        match find.finish() {
            Outcome::Some(found) => found,
            _ => Vec::new(),
        }
    }

    /// All texts on the screen, with an icon as its name: `[Postgres]`. The
    /// letters on that icon are not one of them.
    pub fn texts(&self) -> Vec<String> {
        #[derive(Default)]
        struct Texts(Vec<String>);
        impl Operation for Texts {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }

            fn container(&mut self, id: Option<&Id>, _bounds: Rectangle) {
                let icon = Icon::ALL.into_iter().find(|i| id == Some(&i.id()));
                self.0.extend(icon.map(|i| format!("[{i:?}]")));
            }

            fn text(&mut self, _id: Option<&Id>, _bounds: Rectangle, text: &str) {
                let letters = match self.0.last().map(String::as_str) {
                    Some("[MySql]") => "My",
                    Some("[MariaDb]") => "Ma",
                    Some("[Postgres]") => "Pg",
                    _ => "",
                };
                if letters.is_empty() || text != letters {
                    self.0.push(text.into());
                }
            }
        }
        let mut texts = Texts::default();
        self.look(&mut texts);
        texts.0
    }

    /// Runs an operation that only reads, on the window as if it just opened.
    fn look(&self, operation: &mut dyn Operation) {
        // One for each test: the first icon in a renderer makes it read all
        // fonts of the computer, which is slow.
        thread_local!(static RENDERER: RefCell<iced::Renderer> = RefCell::new(headless()));
        RENDERER.with_borrow_mut(|renderer| {
            let view = self.app.view();
            let mut ui = UserInterface::build(view, self.size, Cache::default(), renderer);
            ui.operate(renderer, operation);
        });
    }

    pub fn click_at(&mut self, position: Point) {
        self.move_to(position);
        self.send(iced_test::simulator::click().collect());
    }

    pub fn click(&mut self, label: &str) {
        self.hover(label);
        self.send(iced_test::simulator::click().collect());
    }

    pub fn key(&mut self, key: Named) {
        self.send(iced_test::simulator::tap_key(key, None).collect());
    }

    /// The next frame. Widgets also see the mouse then, without it moving.
    pub fn redraw(&mut self) {
        self.redraw_at(Instant::now());
    }

    /// The frame at `now`.
    pub fn redraw_at(&mut self, now: Instant) {
        self.now = now;
        self.send(vec![Event::Window(window::Event::RedrawRequested(now))]);
    }

    /// The window as it looks now, with `scale` pixels to a point. What only
    /// looks at the mouse while it is drawn does not see it.
    pub fn pixels(&mut self, theme: &iced::Theme, scale: f32) -> Pixels {
        self.pixels_at(theme, scale, Instant::now())
    }

    /// The window as it looks in the frame at `now`.
    pub fn pixels_at(&mut self, theme: &iced::Theme, scale: f32, now: Instant) -> Pixels {
        self.draw(theme, scale, now, mouse::Cursor::Unavailable)
    }

    /// The same as `pixels`, with the mouse where it is.
    pub fn pixels_with_mouse(&mut self, theme: &iced::Theme) -> Pixels {
        self.draw(theme, 1.0, Instant::now(), self.cursor)
    }

    fn draw(
        &mut self,
        theme: &iced::Theme,
        scale: f32,
        now: Instant,
        cursor: mouse::Cursor,
    ) -> Pixels {
        self.now = now;
        let mut ui = UserInterface::build(
            self.app.view(),
            self.size,
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        );
        // Lays out what floats on top, such as a tooltip.
        let redraw = window::Event::RedrawRequested(now);
        let _ = ui.update(
            &[Event::Window(redraw)],
            self.cursor,
            &mut self.renderer,
            &mut clipboard::Null,
            &mut Vec::new(),
        );
        let text_color = theme.palette().text;
        let style = iced::advanced::renderer::Style { text_color };
        ui.draw(&mut self.renderer, theme, &style, cursor);
        self.cache = ui.into_cache();
        let size = self.size * scale;
        let size = Size::new(size.width as u32, size.height as u32);
        let background = theme.palette().background;
        Pixels {
            rgba: self.renderer.screenshot(size, scale, background),
            width: size.width as usize,
            scale,
        }
    }
}

pub struct Pixels {
    rgba: Vec<u8>,
    width: usize,
    scale: f32,
}

impl Pixels {
    /// Four bytes for each, row by row.
    pub fn raw(&self) -> &[u8] {
        &self.rgba
    }

    pub fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let at = (y * self.width + x) * 4;
        [self.rgba[at], self.rgba[at + 1], self.rgba[at + 2]]
    }

    /// The pixels of a part of the window, row by row.
    pub fn part(&self, bounds: Rectangle) -> Vec<[u8; 3]> {
        let scaled = |v: f32| (v * self.scale) as usize;
        (scaled(bounds.y)..scaled(bounds.y + bounds.height))
            .flat_map(|y| {
                let row = scaled(bounds.x)..scaled(bounds.x + bounds.width);
                row.map(move |x| self.at(x, y))
            })
            .collect()
    }
}

fn headless() -> iced::Renderer {
    // Loads the fonts of the app.
    let settings = datadam::ui::style::settings();
    let (font, size) = (settings.default_font, settings.default_text_size);
    drop(iced_test::Simulator::<()>::with_size(
        settings,
        Size::new(1.0, 1.0),
        "",
    ));
    block_on(<iced::Renderer as Headless>::new(font, size, None)).expect("a headless renderer")
}
