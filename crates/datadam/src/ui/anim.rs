//! Animation helpers and small animated widgets.
//!
//! Every animation is a pure function of "when did it start" and "what time
//! is it now", so the view stays a plain function of the state. While anything
//! moves, the app subscribes to window frames and updates [`Motion::now`].

use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, path::Arc};
use iced::widget::canvas::{LineCap, Program};
use iced::widget::{container, stack};
use iced::{Color, Element, Fill, Length, Point, Radians, Rectangle, Renderer, Theme, Vector};

use crate::ui::driver_icon;
use crate::ui::icon::{Icon, icon};

/// Reference point for looping animations (spinners), so they never jump.
static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

/// The current time, and whether animations are switched on.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub now: Instant,
    pub enabled: bool,
}

impl Motion {
    pub fn new(enabled: bool) -> Self {
        LazyLock::force(&EPOCH);
        Self {
            now: Instant::now(),
            enabled,
        }
    }

    /// Linear progress `0.0..=1.0` of an animation that started at `since`.
    /// Finished (1.0) when there is no start, or animations are off.
    pub fn linear(self, since: Option<Instant>, duration_ms: u64) -> f32 {
        match since {
            Some(start) if self.enabled => {
                let elapsed = self.now.saturating_duration_since(start).as_secs_f32();
                (elapsed / (duration_ms as f32 / 1000.0)).clamp(0.0, 1.0)
            }
            _ => 1.0,
        }
    }

    /// Like [`Motion::linear`], with an ease-out curve: fast start, soft landing.
    pub fn progress(self, since: Option<Instant>, duration_ms: u64) -> f32 {
        ease_out(self.linear(since, duration_ms))
    }

    /// Like [`Motion::progress`] with a delay, for staggered lists.
    pub fn staggered(self, since: Option<Instant>, delay_ms: u64, duration_ms: u64) -> f32 {
        self.progress(
            since.map(|s| s + Duration::from_millis(delay_ms)),
            duration_ms,
        )
    }

    /// `true` while an animation that started at `since` is still running.
    pub fn running(self, since: Option<Instant>, duration_ms: u64) -> bool {
        self.enabled && self.linear(since, duration_ms) < 1.0
    }

    /// Looping phase `0.0..1.0` with the given period; frozen when disabled.
    pub fn phase(self, period_ms: u64) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        let ms = self.now.saturating_duration_since(*EPOCH).as_millis() as u64;
        (ms % period_ms) as f32 / period_ms as f32
    }

    /// Soft pulse `0.0..=1.0` (sine), for "something is in progress".
    pub fn pulse(self, period_ms: u64) -> f32 {
        if !self.enabled {
            return 1.0;
        }
        0.5 - 0.5 * (self.phase(period_ms) * TAU).cos()
    }

    /// Horizontal offset of a decaying shake, to draw attention to an error.
    pub fn shake(self, since: Option<Instant>, duration_ms: u64) -> f32 {
        let t = self.linear(since, duration_ms);
        if t >= 1.0 {
            return 0.0;
        }
        (t * PI * 6.0).sin() * 8.0 * (1.0 - t)
    }
}

pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

// ---------------------------------------------------------------------------
// Spinner
// ---------------------------------------------------------------------------

/// A rotating arc: "busy". When animations are off it is a still arc.
pub fn spinner<'a, Message: 'a>(size: f32, motion: Motion) -> Element<'a, Message> {
    canvas::Canvas::new(Spinner {
        rotation: motion.phase(900),
        // The arc grows and shrinks a little, like native spinners.
        sweep: 0.55 + 0.25 * motion.pulse(1400),
    })
    .width(size)
    .height(size)
    .into()
}

struct Spinner {
    rotation: f32,
    sweep: f32,
}

impl<Message> Program<Message> for Spinner {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let width = (bounds.width / 7.0).max(1.5);
        let radius = bounds.width.min(bounds.height) / 2.0 - width;
        let center = frame.center();
        let color = theme.palette().primary;

        let track = Path::circle(center, radius);
        frame.stroke(
            &track,
            Stroke::default()
                .with_color(color.scale_alpha(0.18))
                .with_width(width),
        );

        let start = self.rotation * TAU;
        let arc = Path::new(|b| {
            b.arc(Arc {
                center,
                radius,
                start_angle: Radians(start),
                end_angle: Radians(start + self.sweep * TAU),
            })
        });
        frame.stroke(
            &arc,
            Stroke::default()
                .with_color(color)
                .with_width(width)
                .with_line_cap(LineCap::Round),
        );
        vec![frame.into_geometry()]
    }
}

// ---------------------------------------------------------------------------
// Indeterminate progress line
// ---------------------------------------------------------------------------

/// A thin bar with a segment sliding across it: "working on it".
/// `active == false` draws nothing but keeps the space, so the layout
/// does not jump when work starts or stops.
pub fn progress_line<'a, Message: 'a>(active: bool, motion: Motion) -> Element<'a, Message> {
    canvas::Canvas::new(ProgressLine {
        active,
        phase: motion.phase(1300),
        animated: motion.enabled,
    })
    .width(Fill)
    .height(3)
    .into()
}

struct ProgressLine {
    active: bool,
    phase: f32,
    animated: bool,
}

impl<Message> Program<Message> for ProgressLine {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        if self.active {
            let color = theme.palette().primary;
            let (w, h) = (bounds.width, bounds.height);
            frame.fill_rectangle(Point::ORIGIN, bounds.size(), color.scale_alpha(0.15));
            if self.animated {
                // The segment enters on the left and leaves on the right.
                let segment = w * 0.3;
                let x = lerp(-segment, w, ease_in_out(self.phase));
                let start = x.max(0.0);
                let end = (x + segment).min(w);
                if end > start {
                    frame.fill_rectangle(
                        Point::new(start, 0.0),
                        iced::Size::new(end - start, h),
                        color,
                    );
                }
            } else {
                frame.fill_rectangle(Point::ORIGIN, bounds.size(), color.scale_alpha(0.6));
            }
        }
        vec![frame.into_geometry()]
    }
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

// ---------------------------------------------------------------------------
// Connection status dot
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dot {
    Disconnected,
    Connecting,
    Connected,
    Failed,
}

/// The room of a [`status_badge`]: the icon at the left, and the dot with its
/// ring over its bottom right corner.
const BADGE: f32 = 24.0;
const DOT: f32 = 8.0;
const RING: f32 = 2.0;
/// The middle of the dot. The ring may stick out below: there is only the row.
const DOT_AT: Point = Point::new(18.5, 19.0);

/// An icon with the status of its connection as a dot: pulsing amber while
/// connecting, and with a "ping" right after it connects or fails. Without a
/// connection there is no dot, and the icon is dimmed.
///
/// `behind` is the colour of the row, for a ring around the dot. It takes the
/// theme, which the app does not know when it follows the system, and whether
/// the mouse is on the row. The badge can tell: it is as high as the row.
pub fn status_badge<'a, Message: 'a>(
    kind: Icon,
    dot: Dot,
    since: Option<Instant>,
    motion: Motion,
    behind: impl Fn(&Theme, bool) -> Color + 'a,
) -> Element<'a, Message> {
    let alpha = if dot == Dot::Disconnected { 0.5 } else { 1.0 };
    let icon = container(icon(kind, driver_icon::WIDTH, alpha))
        .width(BADGE)
        .center_y(BADGE);
    if dot == Dot::Disconnected {
        return icon.into();
    }
    let dot = canvas::Canvas::new(StatusDot {
        dot,
        pulse: motion.pulse(900),
        ping: motion.linear(since, 900),
        behind,
    })
    .width(BADGE)
    .height(BADGE);
    // In a layer of its own: an image is above all drawings of its layer.
    stack![icon, dot].into()
}

struct StatusDot<F> {
    dot: Dot,
    pulse: f32,
    ping: f32,
    behind: F,
}

impl<Message, F: Fn(&Theme, bool) -> Color> Program<Message> for StatusDot<F> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let radius = DOT / 2.0;
        let most = radius + RING;
        let center = DOT_AT;
        let rows = bounds.y..bounds.y + bounds.height;
        let lit = cursor.position().is_some_and(|at| rows.contains(&at.y));
        frame.fill(&Path::circle(center, most), (self.behind)(theme, lit));
        match self.dot {
            Dot::Disconnected => {}
            Dot::Connecting => {
                let color = super::style::connecting_color();
                frame.fill(
                    &Path::circle(center, lerp(radius * 0.6, radius, self.pulse)),
                    color.scale_alpha(lerp(0.5, 1.0, self.pulse)),
                );
            }
            Dot::Connected | Dot::Failed => {
                let color = if self.dot == Dot::Connected {
                    super::style::connected_color()
                } else {
                    theme.palette().danger
                };
                if self.ping < 1.0 {
                    let ring = lerp(radius, most - 0.75, ease_out(self.ping));
                    frame.stroke(
                        &Path::circle(center, ring),
                        Stroke::default()
                            .with_color(color.scale_alpha(1.0 - self.ping))
                            .with_width(1.5),
                    );
                }
                frame.fill(&Path::circle(center, radius), color);
            }
        }
        vec![frame.into_geometry()]
    }
}

// ---------------------------------------------------------------------------
// Expand arrow
// ---------------------------------------------------------------------------

/// A disclosure triangle that turns when a tree node opens or closes.
pub fn arrow<'a, Message: 'a>(
    open: bool,
    since: Option<Instant>,
    motion: Motion,
) -> Element<'a, Message> {
    let t = motion.progress(since, 160);
    let angle = if open {
        lerp(0.0, 90.0, t)
    } else {
        lerp(90.0, 0.0, t)
    };
    canvas::Canvas::new(ArrowShape { degrees: angle })
        .width(12)
        .height(Length::Fixed(12.0))
        .into()
}

struct ArrowShape {
    degrees: f32,
}

impl<Message> Program<Message> for ArrowShape {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let center = frame.center();
        frame.translate(Vector::new(center.x, center.y));
        frame.rotate(Radians(self.degrees.to_radians()));
        let s = bounds.width.min(bounds.height) * 0.28;
        let triangle = Path::new(|b| {
            b.move_to(Point::new(-s * 0.7, -s));
            b.line_to(Point::new(s, 0.0));
            b.line_to(Point::new(-s * 0.7, s));
            b.close();
        });
        frame.fill(&triangle, theme.palette().text.scale_alpha(0.7));
        vec![frame.into_geometry()]
    }
}

/// Mixes two colors: `t == 0` gives `a`, `t == 1` gives `b`.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: lerp(a.r, b.r, t),
        g: lerp(a.g, b.g, t),
        b: lerp(a.b, b.b, t),
        a: lerp(a.a, b.a, t),
    }
}
