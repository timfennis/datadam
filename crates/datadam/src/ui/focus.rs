//! Keyboard control for dialogs and menus. In iced only text fields can have
//! the focus; [`button`], [`toggle`] and [`choice`] give it to other widgets,
//! and a [`scope`] or [`menu`] moves it with Tab and the arrow keys. A scope
//! also keeps it in view when it is in a scrollable.

use iced::advanced::widget::operation::scrollable::AbsoluteOffset;
use iced::advanced::widget::operation::{Focusable, Outcome, Scrollable, TextInput};
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget};
use iced::advanced::{layout, mouse, overlay, renderer};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::{Border, Color, Element, Event, Length, Rectangle, Size, Vector, touch};

/// What a focused widget does with a key.
enum Reaction<Message> {
    Send(Message),
    /// The key is for this widget, but there is nothing to do now.
    Nothing,
    /// Not for this widget: the [`scope`] may use it.
    Pass,
}

enum Role<'a, Message> {
    /// Can have the focus.
    Stop {
        enabled: bool,
        on_key: Box<dyn Fn(Named) -> Reaction<Message> + 'a>,
    },
    /// Moves the focus between the stops and text fields inside it.
    Scope { on_enter: Option<Message> },
    /// Moves the focus up and down between the entries inside it. Left sends
    /// `back`, which only a submenu has.
    Menu {
        back: Option<Message>,
        beside: Option<Beside<Message>>,
    },
    /// Keeps key presses from what is below it.
    Trap,
}

/// What Left and Right send in a menu of the menu bar: they go to the menu
/// next to it.
#[derive(Clone)]
pub struct Beside<Message> {
    pub left: Message,
    pub right: Message,
}

struct Keys<'a, Message> {
    content: Element<'a, Message>,
    role: Role<'a, Message>,
    /// Has the focus as soon as it is there.
    starts_focused: bool,
    /// The focus went on somewhere else and comes back here: no ring now.
    ring_hidden: bool,
    /// A menu entry: what a release of the mouse on it sends, wherever the
    /// press was. The content sees neither: a pressed button would keep the
    /// release from the entry the mouse was dragged to.
    on_release: Option<Message>,
    /// Which question this is; for another one the focus starts again.
    question: u64,
}

/// A button: Space or Enter sends `message`. With `None` it keeps the focus
/// but does nothing (e.g. while it is busy).
pub fn button<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    message: Option<Message>,
) -> Element<'a, Message> {
    stop(content, true, move |key| match key {
        Named::Space | Named::Enter => match &message {
            Some(m) => Reaction::Send(m.clone()),
            None => Reaction::Nothing,
        },
        _ => Reaction::Pass,
    })
}

/// A [`button`] that has the focus from the start.
pub fn default_button<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    message: Message,
) -> Element<'a, Message> {
    Element::new(Keys {
        starts_focused: true,
        ..keys(content, button_role(message))
    })
}

/// A menu entry: a [`button`] that can have the focus from the start, and that
/// is chosen by releasing the mouse on it. While a submenu is open
/// (`in_submenu`) that one shows where the focus is.
pub fn entry<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    message: Message,
    starts_focused: bool,
    in_submenu: bool,
) -> Element<'a, Message> {
    Element::new(Keys {
        starts_focused,
        ring_hidden: in_submenu,
        on_release: Some(message.clone()),
        ..keys(content, button_role(message))
    })
}

/// Space or Enter sends `message`.
fn button_role<'a, Message: Clone + 'a>(message: Message) -> Role<'a, Message> {
    stop_role(true, move |key| match key {
        Named::Space | Named::Enter => Reaction::Send(message.clone()),
        _ => Reaction::Pass,
    })
}

/// A menu entry that opens a submenu: Right, Space or Enter sends `message`.
pub fn submenu_entry<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    message: Message,
    starts_focused: bool,
    in_submenu: bool,
) -> Element<'a, Message> {
    let on_key = move |key| match key {
        Named::ArrowRight | Named::Space | Named::Enter => Reaction::Send(message.clone()),
        _ => Reaction::Pass,
    };
    Element::new(Keys {
        starts_focused,
        ring_hidden: in_submenu,
        ..keys(content, stop_role(true, on_key))
    })
}

/// A checkbox: Space sends `message`. With `None` it is disabled and skipped.
pub fn toggle<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    message: Option<Message>,
) -> Element<'a, Message> {
    stop(content, message.is_some(), move |key| {
        match (key, &message) {
            (Named::Space, Some(m)) => Reaction::Send(m.clone()),
            _ => Reaction::Pass,
        }
    })
}

/// A row of options of which one is chosen. It is a single stop: Left and
/// Right choose the option next to `selected`, wrapping around, and Space
/// chooses `selected` itself, as a click on it does.
pub fn choice<'a, T: Copy + PartialEq + 'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    options: &'a [T],
    selected: T,
    on_choose: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message> {
    stop(content, true, move |key| {
        let step = match key {
            Named::ArrowRight => 1,
            Named::ArrowLeft => options.len() - 1,
            Named::Space => 0,
            _ => return Reaction::Pass,
        };
        match options.iter().position(|o| *o == selected) {
            Some(i) => Reaction::Send(on_choose(options[(i + step) % options.len()])),
            None => Reaction::Nothing,
        }
    })
}

fn stop<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    enabled: bool,
    on_key: impl Fn(Named) -> Reaction<Message> + 'a,
) -> Element<'a, Message> {
    Element::new(keys(content, stop_role(enabled, on_key)))
}

fn stop_role<'a, Message>(
    enabled: bool,
    on_key: impl Fn(Named) -> Reaction<Message> + 'a,
) -> Role<'a, Message> {
    Role::Stop {
        enabled,
        on_key: Box::new(on_key),
    }
}

fn keys<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    role: Role<'a, Message>,
) -> Keys<'a, Message> {
    Keys {
        content: content.into(),
        role,
        starts_focused: false,
        ring_hidden: false,
        on_release: None,
        question: 0,
    }
}

/// Tab, Shift+Tab and the arrow keys move the focus within `content`, never
/// out of it. Enter sends `on_enter`, unless the focused widget uses it.
pub fn scope<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    on_enter: Option<Message>,
) -> Element<'a, Message> {
    Element::new(keys(content, Role::Scope { on_enter }))
}

/// A [`scope`] for a question, in which the focus starts at its
/// [`default_button`]. Another question can take its place; it has another
/// `number`, so that it does not get the focus of the one before it.
pub fn question<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    number: u64,
) -> Element<'a, Message> {
    Element::new(Keys {
        question: number,
        ..keys(content, Role::Scope { on_enter: None })
    })
}

/// The entries of a popup menu: Tab, Shift+Tab, Up and Down move the focus.
/// With `back` it is a submenu, which Left closes. One that the mouse opened
/// has no focus yet: Right, Space or Enter gives it to the first entry.
/// Another menu can take its place; it has another `number`, so that it does
/// not get the focus of the one before it.
pub fn menu<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    back: Option<Message>,
    beside: Option<Beside<Message>>,
    number: u64,
) -> Element<'a, Message> {
    Element::new(Keys {
        question: number,
        ..keys(content, Role::Menu { back, beside })
    })
}

/// Captures the key presses `content` does not use, so they never reach the
/// layers below a dialog or menu. The app's own shortcuts still see them, but
/// as captured.
pub fn trap<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(keys(content, Role::Trap))
}

#[derive(Default)]
struct State {
    focused: bool,
    /// Draw the ring: only when focused with the keyboard, not by a click.
    ring: bool,
    question: u64,
    /// Of a [`scope`]: where the focus was when it was last brought in view.
    shown: Option<Place>,
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }

    fn focus(&mut self) {
        self.focused = true;
        self.ring = true;
    }

    fn unfocus(&mut self) {
        self.focused = false;
    }
}

/// Counts the stops and finds the focused one.
#[derive(Default)]
struct Find {
    focused: Option<usize>,
    total: usize,
}

impl Operation for Find {
    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            self.focused = Some(self.total);
        }
        self.total += 1;
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Finds which of the widgets with these ids has the focus.
pub fn which_focused(ids: Vec<Id>) -> impl Operation<Option<usize>> {
    WhichFocused { ids, found: None }
}

struct WhichFocused {
    ids: Vec<Id>,
    found: Option<usize>,
}

impl Operation<Option<usize>> for WhichFocused {
    fn focusable(&mut self, id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            self.found = self.ids.iter().position(|i| Some(i) == id);
        }
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<usize>>)) {
        operate(self);
    }

    fn finish(&self) -> Outcome<Option<usize>> {
        Outcome::Some(self.found)
    }
}

/// Focuses the stop at `target` and unfocuses all others.
struct Focus {
    target: usize,
    current: usize,
}

impl Operation for Focus {
    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if self.current == self.target {
            state.focus();
        } else {
            state.unfocus();
        }
        self.current += 1;
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Selects the text of the stop at `target`, so typing replaces it. Runs after
/// [`Focus`], because focusing a text field moves its cursor to the end.
struct SelectText {
    target: usize,
    current: usize,
}

impl Operation for SelectText {
    // A text field reports itself here just before it does as a focusable.
    fn text_input(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn TextInput) {
        if self.current == self.target {
            state.select_all();
        }
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, _state: &mut dyn Focusable) {
        self.current += 1;
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Moves the focus one stop, wrapping around at the ends.
fn move_focus(back: bool, mut operate: impl FnMut(&mut dyn Operation)) {
    let mut find = Find::default();
    operate(&mut find);
    if find.total == 0 {
        return;
    }
    let last = find.total - 1;
    let target = match (find.focused, back) {
        (None | Some(0), true) => last,
        (Some(i), true) => i - 1,
        (Some(i), false) if i < last => i + 1,
        (_, false) => 0,
    };
    operate(&mut Focus { target, current: 0 });
    operate(&mut SelectText { target, current: 0 });
}

/// Where a view (from `view_top`, `view_height` high) must start to show a
/// row from `top` to `bottom`; `None` when it shows the row already.
pub(crate) fn scroll_to_show(
    top: f32,
    bottom: f32,
    view_top: f32,
    view_height: f32,
) -> Option<f32> {
    if top < view_top {
        Some(top)
    } else if bottom > view_top + view_height {
        Some(bottom - view_height)
    } else {
        None
    }
}

/// Where the focused stop is in the scrollable around it.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    /// Which stop it is, and in which scrollable, both counted from the start.
    stop: usize,
    scrollable: usize,
    /// What has to be in view, from the top of the content.
    top: f32,
    bottom: f32,
    view_height: f32,
}

/// Finds the [`Place`] of the focused stop.
#[derive(Default)]
struct Locate {
    /// The height of each view, the top and height of its content, and how far
    /// it is scrolled.
    scrollables: Vec<(f32, f32, f32, f32)>,
    /// The scrollable whose content comes next, and the one we are in.
    entering: Option<usize>,
    inside: Option<usize>,
    /// The stops, each with the scrollable it is in.
    stops: Vec<(Option<usize>, Rectangle)>,
    focused: Option<usize>,
}

impl Operation for Locate {
    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.entering = Some(self.scrollables.len());
        self.scrollables
            .push((bounds.height, content.y, content.height, translation.y));
    }

    fn focusable(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            self.focused = Some(self.stops.len());
        }
        self.stops.push((self.inside, bounds));
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let outer = self.inside;
        self.inside = self.entering.take().or(outer);
        operate(self);
        self.inside = outer;
    }
}

impl Locate {
    /// The place, and how far its scrollable is scrolled.
    fn place(&self) -> Option<(Place, f32)> {
        let stop = self.focused?;
        let (inside, bounds) = self.stops[stop];
        let scrollable = inside?;
        let (view_height, content_y, content_height, offset) = self.scrollables[scrollable];
        let neighbour = |i: usize| self.stops.get(i).filter(|(s, _)| *s == inside);
        let (mut top, mut bottom) = (bounds.y - content_y, bounds.y + bounds.height - content_y);
        // A hint below a stop belongs to it, and so does the edge of the form.
        let with_hint = match neighbour(stop + 1) {
            Some((_, next)) => bottom.max(next.y - content_y),
            None => content_height,
        };
        if with_hint - top <= view_height {
            bottom = with_hint;
        }
        if stop.checked_sub(1).and_then(neighbour).is_none() && bottom <= view_height {
            top = 0.0;
        }
        let place = Place {
            stop,
            scrollable,
            top,
            bottom,
            view_height,
        };
        Some((place, offset))
    }
}

/// Scrolls the scrollable at `target`.
struct ScrollTo {
    target: usize,
    current: usize,
    y: f32,
}

impl Operation for ScrollTo {
    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        _bounds: Rectangle,
        _content: Rectangle,
        _translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if self.current == self.target {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(self.y),
            });
        }
        self.current += 1;
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Scrolls the focused stop into view when it moved, or when it is another one,
/// since it was last `shown`. So the user can still scroll away from it, until
/// a key is used there.
fn show_focus(shown: &mut Option<Place>, mut operate: impl FnMut(&mut dyn Operation)) {
    let mut locate = Locate::default();
    operate(&mut locate);
    let found = locate.place();
    let place = found.map(|(place, _)| place);
    if *shown == place {
        return;
    }
    *shown = place;
    if let Some((place, offset)) = found
        && let Some(y) = scroll_to_show(place.top, place.bottom, offset, place.view_height)
    {
        operate(&mut ScrollTo {
            target: place.scrollable,
            current: 0,
            y,
        });
    }
}

impl<Message: Clone> Widget<Message, iced::Theme, iced::Renderer> for Keys<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            focused: self.starts_focused,
            ring: self.starts_focused,
            question: self.question,
            shown: None,
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        if let Role::Stop { enabled: false, .. } = self.role {
            tree.state.downcast_mut::<State>().unfocus();
        }
        let state = tree.state.downcast_mut::<State>();
        if state.question != self.question {
            state.question = self.question;
            tree.children = self.children();
        }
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
        let content = self.content.as_widget_mut();
        let child = &mut tree.children[0];
        let node = content.layout(child, renderer, limits);
        if let Role::Scope { .. } = self.role {
            let shown = &mut tree.state.downcast_mut::<State>().shown;
            show_focus(shown, |operation| {
                content.operate(child, Layout::new(&node), renderer, operation);
            });
        }
        node
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Role::Stop { enabled: true, .. } = self.role {
            let state = tree.state.downcast_mut::<State>();
            operation.focusable(None, layout.bounds(), state);
        }
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
        // It can have moved the focus. After that nothing has to be laid out
        // again, so this can't wait for `layout`.
        if let Role::Scope { .. } = self.role {
            let shown = &mut tree.state.downcast_mut::<State>().shown;
            show_focus(shown, |operation| {
                self.content.as_widget_mut().operate(
                    &mut tree.children[0],
                    layout,
                    renderer,
                    operation,
                );
            });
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
        if let Some(message) = &self.on_release
            && cursor.is_over(layout.bounds())
        {
            match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerPressed { .. }) => {
                    let state = tree.state.downcast_mut::<State>();
                    state.focused = true;
                    state.ring = false;
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerLifted { .. }) => {
                    shell.publish(message.clone());
                    shell.capture_event();
                    return;
                }
                _ => {}
            }
        }
        let was_captured = shell.is_event_captured();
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

        // Exactly the presses that move the focus of iced's text fields: with
        // any other, two widgets could have the focus.
        if let (
            Role::Stop { enabled, .. },
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }),
        ) = (&self.role, event)
        {
            let state = tree.state.downcast_mut::<State>();
            state.focused = *enabled && cursor.is_over(layout.bounds());
            state.ring = false;
            shell.request_redraw();
            return;
        }

        // What the user clicks on stays where it is, else the release of the
        // button would be somewhere else.
        if let (
            Role::Scope { .. },
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }),
        ) = (&self.role, event)
        {
            let mut locate = Locate::default();
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut locate,
            );
            tree.state.downcast_mut::<State>().shown = locate.place().map(|(place, _)| place);
        }

        // A key that the focused stop uses can change it, so the user has to
        // see it, also after scrolling away from it.
        if let (
            Role::Scope { .. },
            Event::Keyboard(keyboard::Event::KeyPressed { .. }) | Event::InputMethod(_),
        ) = (&self.role, event)
            && shell.is_event_captured()
            && !was_captured
        {
            let shown = &mut tree.state.downcast_mut::<State>().shown;
            *shown = None;
            show_focus(shown, |operation| {
                self.content.as_widget_mut().operate(
                    &mut tree.children[0],
                    layout,
                    renderer,
                    operation,
                );
            });
        }

        if shell.is_event_captured() {
            return;
        }
        if let (Role::Trap, Event::Keyboard(keyboard::Event::KeyPressed { .. })) =
            (&self.role, event)
        {
            shell.capture_event();
            return;
        }
        let Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(key),
            modifiers,
            repeat,
            ..
        }) = event
        else {
            return;
        };
        let back = *key == Named::Tab && *modifiers == Modifiers::SHIFT;
        if !modifiers.is_empty() && !back {
            return;
        }
        // Holding a key down may move around, but not press things repeatedly.
        let held = *repeat && matches!(key, Named::Enter | Named::Space);

        match &self.role {
            Role::Trap => return,
            Role::Stop { on_key, .. } => {
                let state = tree.state.downcast_mut::<State>();
                if !state.focused {
                    return;
                }
                match on_key(*key) {
                    Reaction::Pass => return,
                    Reaction::Send(message) if !held => shell.publish(message),
                    Reaction::Send(_) | Reaction::Nothing => {}
                }
                state.ring = true;
            }
            Role::Scope { on_enter } => match key {
                Named::Tab
                | Named::ArrowDown
                | Named::ArrowRight
                | Named::ArrowUp
                | Named::ArrowLeft => {
                    let back = back || matches!(key, Named::ArrowUp | Named::ArrowLeft);
                    let mut operate = |operation: &mut dyn Operation| {
                        self.content.as_widget_mut().operate(
                            &mut tree.children[0],
                            layout,
                            renderer,
                            operation,
                        );
                    };
                    move_focus(back, &mut operate);
                    let shown = &mut tree.state.downcast_mut::<State>().shown;
                    show_focus(shown, operate);
                }
                Named::Enter => match on_enter {
                    Some(message) if !held => shell.publish(message.clone()),
                    Some(_) => {}
                    None => return,
                },
                _ => return,
            },
            Role::Menu {
                back: close,
                beside,
            } => {
                let mut operate = |operation: &mut dyn Operation| {
                    self.content.as_widget_mut().operate(
                        &mut tree.children[0],
                        layout,
                        renderer,
                        operation,
                    );
                };
                match (key, close, beside) {
                    (Named::Tab | Named::ArrowDown | Named::ArrowUp, _, _) => {
                        move_focus(back || *key == Named::ArrowUp, operate);
                    }
                    (Named::ArrowLeft, Some(close), _) => shell.publish(close.clone()),
                    (Named::ArrowRight | Named::Space | Named::Enter, Some(_), _) => {
                        let mut find = Find::default();
                        operate(&mut find);
                        if find.focused.is_none() {
                            move_focus(false, operate);
                        } else if let (Named::ArrowRight, Some(beside)) = (key, beside) {
                            shell.publish(beside.right.clone());
                        }
                    }
                    (Named::ArrowLeft, None, Some(beside)) => shell.publish(beside.left.clone()),
                    (Named::ArrowRight, None, Some(beside)) => {
                        shell.publish(beside.right.clone());
                    }
                    _ => return,
                }
            }
        }
        shell.capture_event();
        shell.request_redraw();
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
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        let state = tree.state.downcast_ref::<State>();
        if state.focused && state.ring && !self.ring_hidden {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds().expand(3),
                    border: Border {
                        color: theme.palette().primary,
                        width: 1.5,
                        radius: 5.0.into(),
                    },
                    ..renderer::Quad::default()
                },
                Color::TRANSPARENT,
            );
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
mod scroll_tests {
    use super::scroll_to_show;

    // A 100 px high view of the content from y = 50.
    #[test]
    fn a_row_in_view_needs_no_scroll() {
        assert_eq!(scroll_to_show(60.0, 84.0, 50.0, 100.0), None);
    }

    #[test]
    fn a_row_above_scrolls_up_to_it() {
        assert_eq!(scroll_to_show(20.0, 44.0, 50.0, 100.0), Some(20.0));
    }

    #[test]
    fn a_row_below_scrolls_down_until_it_fits() {
        assert_eq!(scroll_to_show(160.0, 184.0, 50.0, 100.0), Some(84.0));
    }
}
