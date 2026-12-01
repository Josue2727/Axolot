//! Axolot: touch gesture recognition.
//!
//! A reduced backport of `crates/gpui/src/gestures.rs` from upstream gpui (zed-industries/zed,
//! Apache-2.0; PRs #63373 "Touch events", #63505 "Platform-specific scroll physics", #63553 "Lock
//! touch scrolling to the dominant axis", #63561 "Add long-press gesture recognition" and #64239
//! "Let a touch that catches a fling pick its own axis"). From there come the tap/pan competition,
//! the dominant-axis lock, the exponential (`UIScrollView`-like) fling and the least-squares
//! release-velocity estimate.
//!
//! Differences in this backport (gpui 0.2.2 has no `LongPressEvent`, `TouchDragEvent`,
//! `ScrollSource` or predicted touch positions):
//! - press and hold, then release = right click (like Windows' press-and-hold);
//! - press and hold, then move = a left-button mouse drag (sliders, drag and drop);
//! - pans become `ScrollWheelEvent`s with `ScrollDelta::Pixels`, as upstream.
//!
//! The recognizer follows one touch at a time; other touches are ignored while one is being
//! recognized (as upstream). Elements that need every finger (a game pad on the screen, pinch to
//! zoom) claim the raw [`TouchEvent`]s instead (see `Window::dispatch_event`).

use std::collections::VecDeque;
use std::mem;
use std::time::{Duration, Instant};

use smallvec::SmallVec;

use crate::{
    Axis, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollDelta, ScrollWheelEvent, TouchEvent, TouchId, TouchPhase, point, px,
};

/// Feel constants of the recognizer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GestureTuning {
    /// Distance a touch may travel before it stops being a potential tap and becomes a pan.
    pub touch_slop: Pixels,
    /// Maximum interval between taps for them to accumulate a tap count.
    pub multi_tap_interval: Duration,
    /// Maximum distance between taps for them to accumulate a tap count.
    pub multi_tap_slop: Pixels,
    /// How long a touch must stay within `touch_slop` to become a long press.
    pub long_press_duration: Duration,
    /// Per-millisecond velocity decay of a fling (`UIScrollView`'s normal rate is `0.998`).
    pub decay_per_ms: f32,
    /// Minimum release velocity, in pixels per second, that starts a fling.
    pub min_fling_velocity: f32,
}

impl Default for GestureTuning {
    fn default() -> Self {
        Self {
            // Axolot: a little more than upstream's 8 px: fingers on laptop and tablet screens
            // jitter more than on phones, and a jittery tap must stay a tap.
            touch_slop: px(10.),
            // Windows' default double-click time.
            multi_tap_interval: Duration::from_millis(500),
            // Upstream's Windows PR (#64205) found that promoted double taps need ~16 px.
            multi_tap_slop: px(24.),
            // Between upstream (500 ms) and Moonlight's long press (650 ms).
            long_press_duration: Duration::from_millis(600),
            decay_per_ms: 0.998,
            min_fling_velocity: 50.,
        }
    }
}

/// Ceiling on recognized fling velocity, in pixels per second (Flutter's `kMaxFlingVelocity`).
const MAX_FLING_VELOCITY: f32 = 8000.;
/// Below this speed, in pixels per second, a fling is over.
const MOMENTUM_STOP_VELOCITY: f32 = 10.;
/// How far back the release-velocity estimate looks.
const VELOCITY_WINDOW: Duration = Duration::from_millis(100);
/// A pause between samples longer than this means the finger stopped (Flutter's
/// `kAssumePointerMoveStoppedMilliseconds`).
const VELOCITY_ASSUME_STOPPED_GAP: Duration = Duration::from_millis(40);
const VELOCITY_MAX_SAMPLES: usize = 20;

/// What the recognizer turns touches into, ready to dispatch through the window's mouse path.
#[derive(Debug)]
pub(crate) enum RecognizedTouchGesture {
    /// One step of a pan or of its fling, for the scroll listeners at the pan's start.
    Scroll(ScrollWheelEvent),
    /// A synthesized mouse press (taps, the right click of a long press, a drag after a hold).
    MouseDown(MouseDownEvent),
    /// A synthesized mouse move with the left button held (a drag after a hold).
    MouseMove(MouseMoveEvent),
    /// A synthesized mouse release.
    MouseUp(MouseUpEvent),
}

enum TouchGestureState {
    Idle,
    /// Still within `touch_slop` of where it started: a tap, a pan or a long press.
    Pending {
        touch: ActiveTouch,
        long_pressed: bool,
    },
    /// Past `touch_slop`: a pan until it ends.
    Panning { touch: ActiveTouch, axis: Axis },
    /// The touch caught a fling: a pan from its first pixel, never a tap.
    Caught(ActiveTouch),
    /// Held, then moved: a left-button drag until it ends.
    Dragging(ActiveTouch),
}

struct ActiveTouch {
    id: TouchId,
    start_position: Point<Pixels>,
    last_position: Point<Pixels>,
    velocity_tracker: VelocityTracker,
}

struct CompletedTap {
    position: Point<Pixels>,
    time: Instant,
    count: usize,
}

/// A fling in progress: a closed-form curve of elapsed time, so it is frame-rate independent.
struct Momentum {
    /// Where the pan started; the fling keeps scrolling the container it began on.
    position: Point<Pixels>,
    /// Unit vector of the release velocity.
    direction: Point<f32>,
    /// Release speed in pixels per second.
    speed: f32,
    started_at: Instant,
    duration: Duration,
    /// Distance already emitted along `direction`.
    emitted_distance: f32,
}

/// The recognizer behind raw touch input (see the module docs).
pub(crate) struct TouchGestureRecognizer {
    tuning: GestureTuning,
    state: TouchGestureState,
    momentum: Option<Momentum>,
    last_tap: Option<CompletedTap>,
}

impl TouchGestureRecognizer {
    pub(crate) fn new(tuning: GestureTuning) -> Self {
        Self {
            tuning,
            state: TouchGestureState::Idle,
            momentum: None,
            last_tap: None,
        }
    }

    pub(crate) fn handle_event(
        &mut self,
        event: &TouchEvent,
    ) -> SmallVec<[RecognizedTouchGesture; 2]> {
        self.handle_event_at(event, event.time.unwrap_or_else(Instant::now))
    }

    pub(crate) fn handle_event_at(
        &mut self,
        event: &TouchEvent,
        now: Instant,
    ) -> SmallVec<[RecognizedTouchGesture; 2]> {
        let mut recognized = SmallVec::new();
        match event.phase {
            TouchPhase::Started => {
                if !matches!(self.state, TouchGestureState::Idle) {
                    // Another finger is already being recognized.
                    return recognized;
                }
                let caught_fling = if let Some(momentum) = self.momentum.take() {
                    recognized.push(RecognizedTouchGesture::Scroll(scroll_event(
                        momentum.position,
                        Point::default(),
                        TouchPhase::Ended,
                    )));
                    true
                } else {
                    false
                };
                let mut velocity_tracker = VelocityTracker::default();
                velocity_tracker.push(now, event.position);
                let touch = ActiveTouch {
                    id: event.id,
                    start_position: event.position,
                    last_position: event.position,
                    velocity_tracker,
                };
                if caught_fling {
                    // Waiting out the slop would freeze the content mid-scroll and then jump.
                    recognized.push(RecognizedTouchGesture::Scroll(scroll_event(
                        touch.start_position,
                        Point::default(),
                        TouchPhase::Started,
                    )));
                    self.state = TouchGestureState::Caught(touch);
                } else {
                    self.state = TouchGestureState::Pending {
                        touch,
                        long_pressed: false,
                    };
                }
            }
            TouchPhase::Moved => match mem::replace(&mut self.state, TouchGestureState::Idle) {
                TouchGestureState::Pending {
                    mut touch,
                    long_pressed,
                } if touch.id == event.id => {
                    touch.velocity_tracker.push(now, event.position);
                    touch.last_position = event.position;
                    let accumulated = event.position - touch.start_position;
                    if accumulated.magnitude() <= f64::from(self.tuning.touch_slop) {
                        self.state = TouchGestureState::Pending {
                            touch,
                            long_pressed,
                        };
                    } else if long_pressed {
                        recognized.push(RecognizedTouchGesture::MouseDown(MouseDownEvent {
                            button: MouseButton::Left,
                            position: touch.start_position,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                            first_mouse: false,
                        }));
                        recognized.push(RecognizedTouchGesture::MouseMove(drag_move(
                            event.position,
                        )));
                        self.state = TouchGestureState::Dragging(touch);
                    } else {
                        // Carry the full movement so far into the first step: the content
                        // catches up with the finger instead of losing the slop distance.
                        let axis = dominant_axis(accumulated);
                        let mut delta = accumulated;
                        lock_delta_to_axis(&mut delta, axis);
                        recognized.push(RecognizedTouchGesture::Scroll(scroll_event(
                            touch.start_position,
                            delta,
                            TouchPhase::Started,
                        )));
                        self.state = TouchGestureState::Panning { touch, axis };
                    }
                }
                TouchGestureState::Caught(touch) if touch.id == event.id => {
                    let accumulated = event.position - touch.start_position;
                    if accumulated == Point::default() {
                        self.state = TouchGestureState::Caught(touch);
                    } else {
                        // The first movement picks the axis; from here on it is a pan.
                        let axis = dominant_axis(accumulated);
                        self.state = TouchGestureState::Panning { touch, axis };
                        return self.handle_event_at(event, now);
                    }
                }
                TouchGestureState::Panning { mut touch, axis } if touch.id == event.id => {
                    let mut delta = event.position - touch.last_position;
                    lock_delta_to_axis(&mut delta, axis);
                    touch.velocity_tracker.push(now, event.position);
                    touch.last_position = event.position;
                    recognized.push(RecognizedTouchGesture::Scroll(scroll_event(
                        touch.start_position,
                        delta,
                        TouchPhase::Moved,
                    )));
                    self.state = TouchGestureState::Panning { touch, axis };
                }
                TouchGestureState::Dragging(mut touch) if touch.id == event.id => {
                    touch.last_position = event.position;
                    recognized.push(RecognizedTouchGesture::MouseMove(drag_move(event.position)));
                    self.state = TouchGestureState::Dragging(touch);
                }
                other => self.state = other,
            },
            TouchPhase::Ended => match mem::replace(&mut self.state, TouchGestureState::Idle) {
                TouchGestureState::Pending {
                    touch,
                    long_pressed: true,
                } if touch.id == event.id => {
                    // Press and hold: a right click where the finger went down (as Windows).
                    self.last_tap = None;
                    recognized.extend(click(MouseButton::Right, touch.start_position, 1));
                }
                TouchGestureState::Pending { touch, .. } if touch.id == event.id => {
                    let tap_count = match &self.last_tap {
                        Some(tap)
                            if now.saturating_duration_since(tap.time)
                                <= self.tuning.multi_tap_interval
                                && (event.position - tap.position).magnitude()
                                    <= f64::from(self.tuning.multi_tap_slop) =>
                        {
                            tap.count + 1
                        }
                        _ => 1,
                    };
                    self.last_tap = Some(CompletedTap {
                        position: event.position,
                        time: now,
                        count: tap_count,
                    });
                    recognized.extend(click(MouseButton::Left, event.position, tap_count));
                }
                TouchGestureState::Caught(touch) if touch.id == event.id => {
                    // Never moved: the content it stopped stays where it is.
                    recognized.push(RecognizedTouchGesture::Scroll(scroll_event(
                        touch.start_position,
                        Point::default(),
                        TouchPhase::Ended,
                    )));
                }
                TouchGestureState::Panning { touch, axis } if touch.id == event.id => {
                    // The release adds no velocity sample (it usually repeats the last position
                    // later, which would dilute the estimate). A release long after the last
                    // movement means the finger had stopped: nothing flings.
                    let finger_stopped =
                        touch
                            .velocity_tracker
                            .latest_sample_time()
                            .is_none_or(|latest| {
                                now.saturating_duration_since(latest) > VELOCITY_ASSUME_STOPPED_GAP
                            });
                    let mut velocity = if finger_stopped {
                        Point::default()
                    } else {
                        touch.velocity_tracker.velocity()
                    };
                    match axis {
                        Axis::Vertical => velocity.x = 0.,
                        Axis::Horizontal => velocity.y = 0.,
                    }
                    let speed = (velocity.x.powi(2) + velocity.y.powi(2)).sqrt();
                    let mut release_delta = event.position - touch.last_position;
                    lock_delta_to_axis(&mut release_delta, axis);
                    if speed >= self.tuning.min_fling_velocity {
                        let direction = point(velocity.x / speed, velocity.y / speed);
                        let speed = speed.min(MAX_FLING_VELOCITY);
                        let duration = fling_duration(self.tuning.decay_per_ms, speed);
                        if !duration.is_zero() {
                            self.momentum = Some(Momentum {
                                position: touch.start_position,
                                direction,
                                speed,
                                started_at: now,
                                duration,
                                emitted_distance: 0.,
                            });
                        }
                    }
                    recognized.push(RecognizedTouchGesture::Scroll(scroll_event(
                        touch.start_position,
                        release_delta,
                        TouchPhase::Ended,
                    )));
                }
                TouchGestureState::Dragging(touch) if touch.id == event.id => {
                    recognized.push(RecognizedTouchGesture::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position: event.position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }));
                }
                other => self.state = other,
            },
            TouchPhase::Cancelled => match mem::replace(&mut self.state, TouchGestureState::Idle) {
                TouchGestureState::Pending { touch, .. } if touch.id == event.id => {}
                TouchGestureState::Panning { touch, .. } | TouchGestureState::Caught(touch)
                    if touch.id == event.id =>
                {
                    recognized.push(RecognizedTouchGesture::Scroll(scroll_event(
                        touch.start_position,
                        Point::default(),
                        TouchPhase::Ended,
                    )));
                }
                TouchGestureState::Dragging(touch) if touch.id == event.id => {
                    // Let the drag's owner leave its pressed state.
                    recognized.push(RecognizedTouchGesture::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position: touch.last_position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }));
                }
                other => self.state = other,
            },
        }
        recognized
    }

    /// The touch waiting to become a long press, and how long to wait from its start.
    pub(crate) fn pending_long_press(&self) -> Option<(TouchId, Duration)> {
        match &self.state {
            TouchGestureState::Pending {
                touch,
                long_pressed: false,
            } => Some((touch.id, self.tuning.long_press_duration)),
            _ => None,
        }
    }

    /// The long-press timer of `id` fired. Returns whether the touch is now a long press (it can
    /// have moved, ended or been replaced meanwhile).
    pub(crate) fn long_press_elapsed(&mut self, id: TouchId) -> bool {
        match &mut self.state {
            TouchGestureState::Pending {
                touch,
                long_pressed,
            } if touch.id == id && !*long_pressed => {
                *long_pressed = true;
                true
            }
            _ => false,
        }
    }

    /// Whether `id` is the touch being recognized.
    pub(crate) fn is_tracking(&self, id: TouchId) -> bool {
        match &self.state {
            TouchGestureState::Idle => false,
            TouchGestureState::Pending { touch, .. }
            | TouchGestureState::Panning { touch, .. }
            | TouchGestureState::Caught(touch)
            | TouchGestureState::Dragging(touch) => touch.id == id,
        }
    }

    pub(crate) fn has_momentum(&self) -> bool {
        self.momentum.is_some()
    }

    /// Advances a fling by one frame: the scroll step to dispatch, `None` without a fling. The
    /// last step carries [`TouchPhase::Ended`].
    pub(crate) fn tick_momentum(&mut self) -> Option<RecognizedTouchGesture> {
        self.tick_momentum_at(Instant::now())
    }

    pub(crate) fn tick_momentum_at(&mut self, now: Instant) -> Option<RecognizedTouchGesture> {
        let momentum = self.momentum.as_mut()?;
        let elapsed = now.saturating_duration_since(momentum.started_at);
        let distance = fling_distance(self.tuning.decay_per_ms, momentum.speed, elapsed);
        let step = (distance - momentum.emitted_distance).max(0.);
        momentum.emitted_distance = momentum.emitted_distance.max(distance);
        let delta = point(
            px(momentum.direction.x * step),
            px(momentum.direction.y * step),
        );
        let position = momentum.position;
        let phase = if elapsed >= momentum.duration {
            self.momentum = None;
            TouchPhase::Ended
        } else {
            TouchPhase::Moved
        };
        Some(RecognizedTouchGesture::Scroll(scroll_event(
            position, delta, phase,
        )))
    }

    /// Stops a fling (a mouse button or another input took over).
    pub(crate) fn stop_momentum(&mut self) -> Option<RecognizedTouchGesture> {
        let momentum = self.momentum.take()?;
        Some(RecognizedTouchGesture::Scroll(scroll_event(
            momentum.position,
            Point::default(),
            TouchPhase::Ended,
        )))
    }
}

fn click(
    button: MouseButton,
    position: Point<Pixels>,
    click_count: usize,
) -> [RecognizedTouchGesture; 2] {
    [
        RecognizedTouchGesture::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        }),
        RecognizedTouchGesture::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers: Modifiers::default(),
            click_count,
        }),
    ]
}

fn drag_move(position: Point<Pixels>) -> MouseMoveEvent {
    MouseMoveEvent {
        position,
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    }
}

fn scroll_event(
    position: Point<Pixels>,
    delta: Point<Pixels>,
    touch_phase: TouchPhase,
) -> ScrollWheelEvent {
    ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(delta),
        modifiers: Modifiers::default(),
        touch_phase,
    }
}

fn dominant_axis(delta: Point<Pixels>) -> Axis {
    if delta.x.abs() <= delta.y.abs() {
        Axis::Vertical
    } else {
        Axis::Horizontal
    }
}

fn lock_delta_to_axis(delta: &mut Point<Pixels>, axis: Axis) {
    match axis {
        Axis::Vertical => delta.x = px(0.),
        Axis::Horizontal => delta.y = px(0.),
    }
}

/// How long a fling released at `speed` pixels per second coasts:
/// `velocity(t) = v₀ · decay_per_msᵐˢ` until it drops under [`MOMENTUM_STOP_VELOCITY`].
fn fling_duration(decay_per_ms: f32, speed: f32) -> Duration {
    if speed <= MOMENTUM_STOP_VELOCITY {
        return Duration::ZERO;
    }
    let milliseconds = (MOMENTUM_STOP_VELOCITY / speed).ln() / decay_per_ms.ln();
    Duration::from_secs_f32(milliseconds / 1000.)
}

/// Distance travelled `elapsed` into a fling released at `speed` pixels per second, in closed
/// form (∫₀ᵗ v₀·kᵐˢ dms) so the trajectory does not depend on frame timing.
fn fling_distance(decay_per_ms: f32, speed: f32, elapsed: Duration) -> f32 {
    let duration = fling_duration(decay_per_ms, speed);
    if duration.is_zero() {
        return 0.;
    }
    let milliseconds = elapsed.min(duration).as_secs_f32() * 1000.;
    (speed / 1000.) * (decay_per_ms.powf(milliseconds) - 1.) / decay_per_ms.ln()
}

/// Estimates the velocity a touch had at its newest sample.
#[derive(Default)]
struct VelocityTracker {
    samples: VecDeque<(Instant, Point<Pixels>)>,
}

impl VelocityTracker {
    fn push(&mut self, time: Instant, position: Point<Pixels>) {
        // Repeated positions (from coalesced or duplicate reports) would dilute the fit.
        if self.samples.back().is_some_and(|(_, last)| *last == position) {
            return;
        }
        self.samples.push_back((time, position));
        while self.samples.len() > VELOCITY_MAX_SAMPLES {
            self.samples.pop_front();
        }
    }

    fn latest_sample_time(&self) -> Option<Instant> {
        self.samples.back().map(|(time, _)| *time)
    }

    /// The velocity at the newest sample, in pixels per second: a least-squares quadratic fit
    /// over the trailing [`VELOCITY_WINDOW`], derived at the newest sample (Flutter's
    /// `VelocityTracker`, Android's `lsq2`).
    fn velocity(&self) -> Point<f32> {
        let Some((newest_time, _)) = self.samples.back() else {
            return Point::default();
        };
        let mut times_seconds: SmallVec<[f64; VELOCITY_MAX_SAMPLES]> = SmallVec::new();
        let mut horizontal: SmallVec<[f64; VELOCITY_MAX_SAMPLES]> = SmallVec::new();
        let mut vertical: SmallVec<[f64; VELOCITY_MAX_SAMPLES]> = SmallVec::new();
        let mut previous_time = *newest_time;
        for (time, position) in self.samples.iter().rev() {
            let age = newest_time.saturating_duration_since(*time);
            if age > VELOCITY_WINDOW
                || previous_time.saturating_duration_since(*time) > VELOCITY_ASSUME_STOPPED_GAP
            {
                break;
            }
            previous_time = *time;
            times_seconds.push(-age.as_secs_f64());
            horizontal.push(f64::from(f32::from(position.x)));
            vertical.push(f64::from(f32::from(position.y)));
        }

        let endpoint_estimate = |values: &[f64]| -> f32 {
            let elapsed = -times_seconds.last().copied().unwrap_or(0.);
            if elapsed <= f64::EPSILON {
                return 0.;
            }
            ((values.first().copied().unwrap_or(0.) - values.last().copied().unwrap_or(0.))
                / elapsed) as f32
        };
        if times_seconds.len() < 3 {
            return point(endpoint_estimate(&horizontal), endpoint_estimate(&vertical));
        }
        point(
            quadratic_velocity_at_newest(&times_seconds, &horizontal)
                .map_or_else(|| endpoint_estimate(&horizontal), |velocity| velocity as f32),
            quadratic_velocity_at_newest(&times_seconds, &vertical)
                .map_or_else(|| endpoint_estimate(&vertical), |velocity| velocity as f32),
        )
    }
}

/// Least-squares fit of `value = a0 + a1·t + a2·t²` returning `a1`, the fitted velocity at
/// `t = 0` (the newest sample). `None` when the samples are too degenerate to fit.
fn quadratic_velocity_at_newest(times: &[f64], values: &[f64]) -> Option<f64> {
    let count = times.len() as f64;
    let (mut sum_t1, mut sum_t2, mut sum_t3, mut sum_t4) = (0., 0., 0., 0.);
    let (mut sum_v, mut sum_vt, mut sum_vt2) = (0., 0., 0.);
    for (&time, &value) in times.iter().zip(values) {
        let time_squared = time * time;
        sum_t1 += time;
        sum_t2 += time_squared;
        sum_t3 += time_squared * time;
        sum_t4 += time_squared * time_squared;
        sum_v += value;
        sum_vt += value * time;
        sum_vt2 += value * time_squared;
    }
    // Cramer's rule on the 3×3 normal equations, solved for the linear coefficient only.
    let determinant = count * (sum_t2 * sum_t4 - sum_t3 * sum_t3)
        - sum_t1 * (sum_t1 * sum_t4 - sum_t3 * sum_t2)
        + sum_t2 * (sum_t1 * sum_t3 - sum_t2 * sum_t2);
    if determinant.abs() < 1e-12 {
        return None;
    }
    let linear_determinant = count * (sum_vt * sum_t4 - sum_t3 * sum_vt2)
        - sum_v * (sum_t1 * sum_t4 - sum_t3 * sum_t2)
        + sum_t2 * (sum_t1 * sum_vt2 - sum_vt * sum_t2);
    Some(linear_determinant / determinant)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: TouchId = TouchId(1);

    fn touch(id: TouchId, phase: TouchPhase, x: f32, y: f32) -> TouchEvent {
        TouchEvent {
            id,
            phase,
            position: point(px(x), px(y)),
            time: None,
        }
    }

    fn ms(base: Instant, milliseconds: u64) -> Instant {
        base + Duration::from_millis(milliseconds)
    }

    fn recognizer() -> TouchGestureRecognizer {
        TouchGestureRecognizer::new(GestureTuning::default())
    }

    fn scroll(gesture: &RecognizedTouchGesture) -> (Point<Pixels>, TouchPhase, Point<Pixels>) {
        match gesture {
            RecognizedTouchGesture::Scroll(event) => match event.delta {
                ScrollDelta::Pixels(delta) => (delta, event.touch_phase, event.position),
                ScrollDelta::Lines(_) => panic!("touch scrolls are in pixels"),
            },
            other => panic!("expected a scroll, got {other:?}"),
        }
    }

    fn down(gesture: &RecognizedTouchGesture) -> &MouseDownEvent {
        match gesture {
            RecognizedTouchGesture::MouseDown(event) => event,
            other => panic!("expected a mouse down, got {other:?}"),
        }
    }

    #[test]
    fn a_tap_is_a_left_click_and_a_quick_second_tap_a_double_click() {
        let base = Instant::now();
        let mut r = recognizer();
        assert!(r.handle_event_at(&touch(ID, TouchPhase::Started, 100., 100.), base).is_empty());
        // Jitter inside the slop is still a tap.
        assert!(r.handle_event_at(&touch(ID, TouchPhase::Moved, 104., 103.), ms(base, 20)).is_empty());
        let out = r.handle_event_at(&touch(ID, TouchPhase::Ended, 104., 103.), ms(base, 60));
        assert_eq!(out.len(), 2);
        let d = down(&out[0]);
        assert_eq!((d.button, d.click_count), (MouseButton::Left, 1));
        assert!(matches!(&out[1], RecognizedTouchGesture::MouseUp(u) if u.button == MouseButton::Left));

        let second = TouchId(2);
        r.handle_event_at(&touch(second, TouchPhase::Started, 110., 105.), ms(base, 200));
        let out = r.handle_event_at(&touch(second, TouchPhase::Ended, 110., 105.), ms(base, 240));
        assert_eq!(down(&out[0]).click_count, 2);

        // Far away or late: a new single tap.
        let third = TouchId(3);
        r.handle_event_at(&touch(third, TouchPhase::Started, 400., 105.), ms(base, 300));
        let out = r.handle_event_at(&touch(third, TouchPhase::Ended, 400., 105.), ms(base, 320));
        assert_eq!(down(&out[0]).click_count, 1);
    }

    #[test]
    fn a_pan_scrolls_with_the_finger_locked_to_its_axis() {
        let base = Instant::now();
        let mut r = recognizer();
        r.handle_event_at(&touch(ID, TouchPhase::Started, 100., 300.), base);
        // Past the slop, mostly upwards: the first step carries all the movement so far.
        let out = r.handle_event_at(&touch(ID, TouchPhase::Moved, 103., 280.), ms(base, 16));
        let (delta, phase, position) = scroll(&out[0]);
        assert_eq!(phase, TouchPhase::Started);
        assert_eq!(delta, point(px(0.), px(-20.)));
        assert_eq!(position, point(px(100.), px(300.)));
        let out = r.handle_event_at(&touch(ID, TouchPhase::Moved, 110., 250.), ms(base, 32));
        let (delta, phase, position) = scroll(&out[0]);
        assert_eq!((delta, phase), (point(px(0.), px(-30.)), TouchPhase::Moved));
        // Scroll events stay where the pan began (the container under the finger at the start).
        assert_eq!(position, point(px(100.), px(300.)));
        // Stopped before lifting: no fling.
        let out = r.handle_event_at(&touch(ID, TouchPhase::Ended, 110., 250.), ms(base, 300));
        assert_eq!(scroll(&out[0]).1, TouchPhase::Ended);
        assert!(!r.has_momentum());
    }

    #[test]
    fn a_flick_keeps_scrolling_and_slows_down() {
        let base = Instant::now();
        let mut r = recognizer();
        r.handle_event_at(&touch(ID, TouchPhase::Started, 200., 600.), base);
        for i in 1..=8u64 {
            r.handle_event_at(
                &touch(ID, TouchPhase::Moved, 200., 600. - 24. * i as f32),
                ms(base, 8 * i),
            );
        }
        r.handle_event_at(&touch(ID, TouchPhase::Ended, 200., 408.), ms(base, 70));
        assert!(r.has_momentum());
        let release = ms(base, 70);
        let mut steps = Vec::new();
        let mut t = 16;
        while r.has_momentum() && t < 20_000 {
            let gesture = r.tick_momentum_at(ms(release, t)).unwrap();
            steps.push(scroll(&gesture));
            t += 16;
        }
        assert!(!r.has_momentum(), "the fling never stopped");
        assert_eq!(steps.last().unwrap().1, TouchPhase::Ended);
        // Upwards like the finger, never sideways, and slowing down.
        assert!(steps.iter().all(|(d, _, _)| d.x == px(0.) && d.y <= px(0.)));
        assert!(steps[0].0.y < steps[steps.len() / 2].0.y);
        assert!(steps.iter().all(|(_, _, p)| *p == point(px(200.), px(600.))));
    }

    #[test]
    fn a_touch_that_catches_a_fling_stops_it_and_is_not_a_tap() {
        let base = Instant::now();
        let mut r = recognizer();
        r.handle_event_at(&touch(ID, TouchPhase::Started, 200., 600.), base);
        for i in 1..=8u64 {
            r.handle_event_at(
                &touch(ID, TouchPhase::Moved, 200., 600. - 24. * i as f32),
                ms(base, 8 * i),
            );
        }
        r.handle_event_at(&touch(ID, TouchPhase::Ended, 200., 408.), ms(base, 70));
        assert!(r.has_momentum());
        let second = TouchId(2);
        let out = r.handle_event_at(&touch(second, TouchPhase::Started, 300., 300.), ms(base, 120));
        assert!(!r.has_momentum());
        assert_eq!(scroll(&out[0]).1, TouchPhase::Ended);
        assert_eq!(scroll(&out[1]).1, TouchPhase::Started);
        let out = r.handle_event_at(&touch(second, TouchPhase::Ended, 300., 300.), ms(base, 200));
        assert_eq!(out.len(), 1);
        assert_eq!(scroll(&out[0]).1, TouchPhase::Ended);
    }

    #[test]
    fn press_and_hold_then_release_is_a_right_click() {
        let base = Instant::now();
        let mut r = recognizer();
        r.handle_event_at(&touch(ID, TouchPhase::Started, 50., 60.), base);
        assert_eq!(r.pending_long_press(), Some((ID, GestureTuning::default().long_press_duration)));
        assert!(r.long_press_elapsed(ID));
        assert!(!r.long_press_elapsed(ID), "only once");
        assert_eq!(r.pending_long_press(), None);
        let out = r.handle_event_at(&touch(ID, TouchPhase::Ended, 52., 61.), ms(base, 900));
        assert_eq!(out.len(), 2);
        let d = down(&out[0]);
        assert_eq!((d.button, d.position), (MouseButton::Right, point(px(50.), px(60.))));
        assert!(matches!(&out[1], RecognizedTouchGesture::MouseUp(u) if u.button == MouseButton::Right));
    }

    #[test]
    fn press_and_hold_then_move_is_a_left_drag() {
        let base = Instant::now();
        let mut r = recognizer();
        r.handle_event_at(&touch(ID, TouchPhase::Started, 50., 60.), base);
        assert!(r.long_press_elapsed(ID));
        let out = r.handle_event_at(&touch(ID, TouchPhase::Moved, 90., 62.), ms(base, 700));
        let d = down(&out[0]);
        assert_eq!((d.button, d.position), (MouseButton::Left, point(px(50.), px(60.))));
        assert!(matches!(&out[1], RecognizedTouchGesture::MouseMove(m)
            if m.pressed_button == Some(MouseButton::Left) && m.position == point(px(90.), px(62.))));
        let out = r.handle_event_at(&touch(ID, TouchPhase::Moved, 120., 62.), ms(base, 716));
        assert!(matches!(&out[0], RecognizedTouchGesture::MouseMove(_)));
        let out = r.handle_event_at(&touch(ID, TouchPhase::Ended, 120., 62.), ms(base, 730));
        assert!(matches!(&out[0], RecognizedTouchGesture::MouseUp(u) if u.button == MouseButton::Left));
    }

    #[test]
    fn a_moved_touch_is_never_a_long_press() {
        let base = Instant::now();
        let mut r = recognizer();
        r.handle_event_at(&touch(ID, TouchPhase::Started, 50., 60.), base);
        r.handle_event_at(&touch(ID, TouchPhase::Moved, 50., 120.), ms(base, 50));
        assert!(!r.long_press_elapsed(ID));
        assert_eq!(r.pending_long_press(), None);
    }

    #[test]
    fn other_fingers_are_ignored_while_one_is_recognized() {
        let base = Instant::now();
        let mut r = recognizer();
        r.handle_event_at(&touch(ID, TouchPhase::Started, 50., 60.), base);
        let other = TouchId(7);
        assert!(r.handle_event_at(&touch(other, TouchPhase::Started, 300., 60.), base).is_empty());
        assert!(r.handle_event_at(&touch(other, TouchPhase::Moved, 300., 160.), base).is_empty());
        assert!(r.handle_event_at(&touch(other, TouchPhase::Ended, 300., 160.), base).is_empty());
        assert!(r.is_tracking(ID) && !r.is_tracking(other));
        let out = r.handle_event_at(&touch(ID, TouchPhase::Ended, 50., 60.), ms(base, 40));
        assert_eq!(down(&out[0]).button, MouseButton::Left);
    }

    #[test]
    fn a_cancelled_touch_does_not_click_and_closes_its_pan() {
        let base = Instant::now();
        let mut r = recognizer();
        r.handle_event_at(&touch(ID, TouchPhase::Started, 50., 60.), base);
        assert!(r.handle_event_at(&touch(ID, TouchPhase::Cancelled, 50., 60.), base).is_empty());
        assert!(!r.is_tracking(ID));

        let second = TouchId(2);
        r.handle_event_at(&touch(second, TouchPhase::Started, 50., 60.), base);
        r.handle_event_at(&touch(second, TouchPhase::Moved, 50., 160.), ms(base, 10));
        let out = r.handle_event_at(&touch(second, TouchPhase::Cancelled, 50., 160.), ms(base, 20));
        let (delta, phase, _) = scroll(&out[0]);
        assert_eq!((delta, phase), (Point::default(), TouchPhase::Ended));
        assert!(!r.has_momentum());
    }

    #[test]
    fn fling_distance_is_monotonic_and_bounded() {
        let decay = GestureTuning::default().decay_per_ms;
        let speed = 3000.;
        let duration = fling_duration(decay, speed);
        assert!(duration > Duration::from_millis(500) && duration < Duration::from_secs(5));
        let mut previous = 0.;
        for step in 0..=100u32 {
            let d = fling_distance(decay, speed, duration * step / 100);
            assert!(d >= previous);
            previous = d;
        }
        assert_eq!(fling_distance(decay, speed, duration * 2), previous);
        assert_eq!(fling_duration(decay, 5.), Duration::ZERO);
    }
}
