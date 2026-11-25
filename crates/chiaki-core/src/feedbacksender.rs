// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only-OpenSSL
// Port von lib/src/feedbacksender.c + lib/include/chiaki/feedbacksender.h (chiaki-ng).
//
// Eigener Thread, der bei Controller-State-Änderungen (spätestens alle
// FEEDBACK_STATE_TIMEOUT_MAX_MS) das Feedback-State-Packet und History-Events
// (Touch-/Button-Kanten) an die Konsole sendet.
//
// Stand: chiaki-ng bc397a728 (2026-10-31) mit 4382c1c71, bfbb2968a, c938844a2.
// Fix chiaki-plus: der Port stammte von einer älteren Fassung, die alle Events
// einer State-Änderung in EIN Paket legte (Byte 3 = 0, eine Nummer pro Paket).
// Die Konsole übernimmt pro Paket aber nur so viele Events, wie die Nummer
// weiterrückt: gleichzeitiges L2+R2 kam als nur R2 an, ein Knopf neben einem
// bewegten Trigger ging verloren, und ein verlorenes Loslassen ließ Knöpfe
// hängen. Jetzt wie im C: jedes Event bekommt die nächste Nummer und ein eigenes
// Paket, Byte 3 = Anzahl − 1, die letzten 8 Events werden wiederholt und das
// letzte Paket wird nachgesendet.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use super::controller::{
    ANALOG_BUTTON_L2, ANALOG_BUTTON_R2, BUTTONS_COUNT, ControllerState, TOUCHES_MAX,
};
use super::error::{ChiakiError, ChiakiResult};
use super::feedback::{FeedbackHistoryBuffer, FeedbackHistoryEvent, FeedbackState};
use super::takion::Takion;
use super::time::now_ms;

/// Minimum time to wait between sending 2 packets
/// (im C derzeit ungenutzt — "TODO: FEEDBACK_STATE_TIMEOUT_MIN_MS")
#[allow(dead_code)]
const FEEDBACK_STATE_TIMEOUT_MIN_MS: u64 = 8;
/// Maximum time to wait between sending 2 packets
const FEEDBACK_STATE_TIMEOUT_MAX_MS: u64 = 200;

/// `FEEDBACK_HISTORY_BUFFER_SIZE`
const FEEDBACK_HISTORY_BUFFER_SIZE: usize = 0x10;
/// `FEEDBACK_HISTORY_RESEND_EVENT_COUNT` — so viele der neuesten Events
/// wiederholt jedes History-Paket. Analoges L2/R2 erzeugt ein Event pro
/// Wertänderung; mit nur 4 fiel ein Loslassen (L1/R1) nach ein, zwei Paketen
/// aus dem Fenster.
const FEEDBACK_HISTORY_RESEND_EVENT_COUNT: usize = 0x8;
/// `feedback_history_tail_ms` — History-Pakete gehen einmal und ohne
/// Bestätigung über UDP. Geht das mit der letzten Änderung (meist ein
/// Loslassen) verloren und ändert sich danach nichts, bleibt der Knopf auf der
/// Konsole gedrückt. Darum wird das neueste Paket, wenn nichts Neues ansteht,
/// zu diesen Zeitpunkten (ms nach dem Senden) mit derselben Nummer wiederholt.
const FEEDBACK_HISTORY_TAIL_MS: [u64; 4] = [20, 50, 100, 200];

/// `CHIAKI_FEEDBACK_HISTORY_PACKET_BUF_SIZE`
pub const FEEDBACK_HISTORY_PACKET_BUF_SIZE: usize = 0x300;
/// `CHIAKI_FEEDBACK_HISTORY_PACKET_QUEUE_SIZE`
pub const FEEDBACK_HISTORY_PACKET_QUEUE_SIZE: usize = 0x40;

/// Ein History-Paket für `Takion::send_feedback_history` (C: die
/// `history_packets`/`_sizes`/`_event_counts`/`_seq_nums`-Arrays).
#[derive(Clone, Debug, PartialEq, Eq)]
struct HistoryPacket {
    /// Nummer des neuesten Events im Paket.
    seq_num: u16,
    event_count: u8,
    buf: Vec<u8>,
}

/// Was der Sender-Thread nach dem Warten verschickt.
struct Versand {
    state: Option<ControllerState>,
    history: Option<HistoryPacket>,
}

/// Mutex-geschützter Zustand, die entsprechenden `ChiakiFeedbackSender`-
/// Felder aus feedbacksender.h.
struct FeedbackSenderInner {
    /// Nummer, die das nächste History-Event bekommt; ein Paket trägt die
    /// Nummer seines neuesten Events.
    history_seq_num: u16,
    history_buf: FeedbackHistoryBuffer,
    /// C: Ringpuffer der Größe `FEEDBACK_HISTORY_PACKET_QUEUE_SIZE`.
    history_packets: VecDeque<HistoryPacket>,
    /// Zuletzt gesendetes History-Paket (für die Nachsendungen).
    history_last: Option<HistoryPacket>,
    history_last_sent_ms: u64,
    history_tail_resends: usize,

    should_stop: bool,
    controller_state_prev: ControllerState,
    controller_state_history_prev: ControllerState,
    controller_state: ControllerState,
    controller_state_changed: bool,
    history_dirty: bool,
}

/// Zwischen Threads geteilter Teil des Senders (C: struct-Felder + Pointer).
struct Shared {
    takion: Arc<Takion>,
    state_mutex: Mutex<FeedbackSenderInner>,
    state_cond: Condvar,
    /// Wird beim Senden außerhalb der Sperre gelesen/inkrementiert (im C
    /// gehört sie dem Sender-Thread) — daher Atomic.
    state_seq_num: AtomicU16,
}

/// Port von `ChiakiFeedbackSender`.
pub struct FeedbackSender {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// Port von `controller_state_equals_for_feedback_state()` (feedbacksender.c):
/// vergleicht nur die Felder, die ins FeedbackState-Paket eingehen.
fn controller_state_equals_for_feedback_state(a: &ControllerState, b: &ControllerState) -> bool {
    let eps = 0.0000001f32;
    macro_rules! checkf {
        ($n:ident) => {
            if a.$n < b.$n - eps || a.$n > b.$n + eps {
                return false;
            }
        };
    }
    a.left_x == b.left_x
        && a.left_y == b.left_y
        && a.right_x == b.right_x
        && a.right_y == b.right_y
        && {
            checkf!(gyro_x);
            checkf!(gyro_y);
            checkf!(gyro_z);
            checkf!(accel_x);
            checkf!(accel_y);
            checkf!(accel_z);
            checkf!(orient_x);
            checkf!(orient_y);
            checkf!(orient_z);
            checkf!(orient_w);
            true
        }
}

/// Port von `history_recorder_buttons()` (feedback.c): Kanten der Knöpfe, nur
/// die Drücke (`pressed`) oder nur die Loslassen.
fn button_events(events: &mut Vec<FeedbackHistoryEvent>, buttons_prev: u32, buttons_now: u32, pressed: bool) {
    for i in 0..BUTTONS_COUNT {
        let button_id = 1u64 << i;
        let prev = u64::from(buttons_prev) & button_id != 0;
        let now = u64::from(buttons_now) & button_id != 0;
        if prev == now || now != pressed {
            continue;
        }
        let mut event = FeedbackHistoryEvent::default();
        match event.set_button(button_id, if now { 0xff } else { 0 }) {
            Ok(()) => events.push(event),
            Err(_) => tracing::error!(
                "Feedback Sender failed to format button history event for button id {}",
                button_id
            ),
        }
    }
}

/// Port von `history_recorder_analog()` (feedback.c).
fn analog_event(events: &mut Vec<FeedbackHistoryEvent>, button: u32, state_prev: u8, state_now: u8) {
    if state_prev == state_now {
        return;
    }
    let mut event = FeedbackHistoryEvent::default();
    match event.set_button(u64::from(button), state_now) {
        Ok(()) => events.push(event),
        Err(_) => tracing::error!(
            "Feedback Sender failed to format button history event for {}",
            if button == ANALOG_BUTTON_L2 { "L2" } else { "R2" }
        ),
    }
}

/// Port von `chiaki_feedback_history_buffer_record_state()` (feedback.c): die
/// Events einer State-Änderung in der Reihenfolge, in der das C sie pusht.
fn history_events(state_prev: &ControllerState, state_now: &ControllerState) -> Vec<FeedbackHistoryEvent> {
    let mut events = Vec::new();

    // Releases go before touch changes: when a touchpad click and its finger are released
    // in one state change, the finger must not lift while the click is still held.
    button_events(&mut events, state_prev.buttons, state_now.buttons, false);

    for i in 0..TOUCHES_MAX {
        if state_prev.touches[i].id != state_now.touches[i].id && state_prev.touches[i].id >= 0 {
            let mut event = FeedbackHistoryEvent::default();
            event.set_touchpad(
                false,
                state_prev.touches[i].id as u8,
                state_prev.touches[i].x,
                state_prev.touches[i].y,
            );
            events.push(event);
        } else if state_now.touches[i].id >= 0
            && (state_prev.touches[i].id != state_now.touches[i].id
                || state_prev.touches[i].x != state_now.touches[i].x
                || state_prev.touches[i].y != state_now.touches[i].y)
        {
            let mut event = FeedbackHistoryEvent::default();
            event.set_touchpad(
                true,
                state_now.touches[i].id as u8,
                state_now.touches[i].x,
                state_now.touches[i].y,
            );
            events.push(event);
        }
    }

    button_events(&mut events, state_prev.buttons, state_now.buttons, true);
    analog_event(&mut events, ANALOG_BUTTON_L2, state_prev.l2_state, state_now.l2_state);
    analog_event(&mut events, ANALOG_BUTTON_R2, state_prev.r2_state, state_now.r2_state);
    events
}

impl FeedbackSenderInner {
    /// Startzustand wie in `chiaki_feedback_sender_init()`.
    fn new() -> Self {
        FeedbackSenderInner {
            history_seq_num: 0,
            history_buf: FeedbackHistoryBuffer::new(FEEDBACK_HISTORY_BUFFER_SIZE),
            history_packets: VecDeque::with_capacity(FEEDBACK_HISTORY_PACKET_QUEUE_SIZE),
            history_last: None,
            history_last_sent_ms: 0,
            history_tail_resends: FEEDBACK_HISTORY_TAIL_MS.len(),
            should_stop: false,
            controller_state_prev: ControllerState::default(),
            controller_state_history_prev: ControllerState::default(),
            controller_state: ControllerState::default(),
            controller_state_changed: false,
            history_dirty: false,
        }
    }

    /// Port von `chiaki_feedback_sender_set_controller_state()` ohne Sperre
    /// und Wecken. `true` = geändert (Thread wecken).
    fn set_controller_state(&mut self, state: &ControllerState) -> bool {
        if self.controller_state.equals(state) {
            return false;
        }
        self.controller_state = *state;
        for event in history_events(&self.controller_state_history_prev, state) {
            self.history_event_pushed(event);
        }
        self.controller_state_history_prev = self.controller_state;
        self.controller_state_changed = true;
        true
    }

    /// `history_recorder_push()` + `feedback_sender_history_event_pushed()`:
    /// jedes Event bekommt die nächste Nummer und ein eigenes Paket.
    fn history_event_pushed(&mut self, event: FeedbackHistoryEvent) {
        self.history_buf.push(event);
        self.history_seq_num = self.history_seq_num.wrapping_add(1);
        self.history_dirty = true;
        self.flush_history_locked();
    }

    /// Port von `feedback_sender_flush_history_locked()`.
    fn flush_history_locked(&mut self) {
        if !self.history_dirty {
            return;
        }

        let mut buf = vec![0u8; FEEDBACK_HISTORY_PACKET_BUF_SIZE];
        let packet_size = match self.history_buf.format(&mut buf) {
            Ok(size) => size,
            Err(_) => {
                tracing::error!("Feedback Sender failed to format history buffer");
                return;
            }
        };
        buf.truncate(packet_size);
        let packet = HistoryPacket {
            // the newest event in the packet took the number before the next one
            seq_num: self.history_seq_num.wrapping_sub(1),
            event_count: self.history_buf.len() as u8,
            buf,
        };

        if self.history_packets.len() >= FEEDBACK_HISTORY_PACKET_QUEUE_SIZE {
            // dropping the oldest queued packet keeps the numbering: the next packet's number still
            // moves by every event since the last packet sent
            self.history_packets.pop_front();
            tracing::warn!("Feedback Sender history packet queue overflow");
        }
        self.history_packets.push_back(packet);

        self.history_buf.truncate_len(FEEDBACK_HISTORY_RESEND_EVENT_COUNT);
        self.history_dirty = false;
    }

    /// Wartezeit des Threads am Schleifenanfang (C: `next_timeout`);
    /// `None` = nicht warten, es liegen Pakete in der Schlange.
    fn wait_timeout_ms(&self, now: u64, last_feedback_state_ms: u64) -> Option<u64> {
        if !self.history_packets.is_empty() {
            return None;
        }
        let since = now.saturating_sub(last_feedback_state_ms);
        let mut next_timeout = FEEDBACK_STATE_TIMEOUT_MAX_MS;
        if since < FEEDBACK_STATE_TIMEOUT_MAX_MS {
            next_timeout = FEEDBACK_STATE_TIMEOUT_MAX_MS - since;
        }
        // wake up in time for the next tail resend of the last history packet
        if let Some(&tail) = FEEDBACK_HISTORY_TAIL_MS.get(self.history_tail_resends) {
            let until_due = (self.history_last_sent_ms + tail).saturating_sub(now);
            next_timeout = next_timeout.min(until_due);
        }
        Some(next_timeout)
    }

    /// Rumpf der Schleife von `feedback_sender_thread_func()` unter der Sperre:
    /// was jetzt rausgeht.
    fn take_send(&mut self, now: u64, last_feedback_state_ms: u64) -> Versand {
        let mut send_feedback_state = now.saturating_sub(last_feedback_state_ms) >= FEEDBACK_STATE_TIMEOUT_MAX_MS;
        let state_now = self.controller_state;

        if self.controller_state_changed {
            // TODO: FEEDBACK_STATE_TIMEOUT_MIN_MS (so auch im C)
            self.controller_state_changed = false;
            send_feedback_state = true;

            // don't need to send feedback state if nothing relevant changed
            if controller_state_equals_for_feedback_state(&state_now, &self.controller_state_prev) {
                send_feedback_state = false;
            }
        } // else: timeout

        let history = if let Some(packet) = self.history_packets.pop_front() {
            // remember it for tail resends; a new packet restarts the schedule
            self.history_last = Some(packet.clone());
            self.history_last_sent_ms = now;
            self.history_tail_resends = 0;
            Some(packet)
        } else {
            match (&self.history_last, FEEDBACK_HISTORY_TAIL_MS.get(self.history_tail_resends)) {
                // nothing new since the last history packet: send it again with the same sequence number
                (Some(last), Some(&tail)) if now >= self.history_last_sent_ms + tail => {
                    self.history_tail_resends += 1;
                    Some(last.clone())
                }
                _ => None,
            }
        };

        Versand {
            state: send_feedback_state.then_some(state_now),
            history,
        }
    }
}

/// Port von `feedback_sender_thread_func()`.
fn feedback_sender_thread_func(shared: &Shared) {
    let mut inner = lock(&shared.state_mutex);

    let mut last_feedback_state_ms = now_ms();
    loop {
        if let Some(next_timeout) = inner.wait_timeout_ms(now_ms(), last_feedback_state_ms) {
            // chiaki_cond_timedwait_pred(pred: should_stop || controller_state_changed):
            // kehrt bei erfüllter Prädikatsbedingung ("SUCCESS") oder Timeout zurück.
            let deadline = Instant::now() + Duration::from_millis(next_timeout);
            loop {
                if inner.should_stop || inner.controller_state_changed {
                    break; // "SUCCESS"
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break; // "TIMEOUT" — wird wie im C toleriert
                }
                let (guard, _wait_result) = shared
                    .state_cond
                    .wait_timeout(inner, remaining)
                    .unwrap_or_else(|e| e.into_inner());
                inner = guard;
            }
        }

        if inner.should_stop {
            break;
        }

        let versand = inner.take_send(now_ms(), last_feedback_state_ms);
        drop(inner);

        if let Some(state) = &versand.state {
            feedback_sender_send_state(shared, state);
        }

        if let Some(packet) = &versand.history {
            feedback_sender_send_history_packet(shared, packet);
        }

        inner = lock(&shared.state_mutex);
        if let Some(state) = versand.state {
            inner.controller_state_prev = state;
            last_feedback_state_ms = now_ms();
        }
    }

    drop(inner);
}

/// Port von `feedback_sender_send_state()`.
fn feedback_sender_send_state(shared: &Shared, state: &ControllerState) {
    let feedback_state = FeedbackState {
        left_x: state.left_x,
        left_y: state.left_y,
        right_x: state.right_x,
        right_y: state.right_y,
        gyro_x: state.gyro_x,
        gyro_y: state.gyro_y,
        gyro_z: state.gyro_z,
        accel_x: state.accel_x,
        accel_y: state.accel_y,
        accel_z: state.accel_z,
        orient_x: state.orient_x,
        orient_y: state.orient_y,
        orient_z: state.orient_z,
        orient_w: state.orient_w,
    };

    let seq_num = shared.state_seq_num.fetch_add(1, Ordering::Relaxed);
    if shared.takion.send_feedback_state(seq_num, &feedback_state).is_err() {
        tracing::error!("FeedbackSender failed to send Feedback State");
    }
}

/// Port von `feedback_sender_send_history_packet()`.
fn feedback_sender_send_history_packet(shared: &Shared, packet: &HistoryPacket) {
    if let Err(e) = shared
        .takion
        .send_feedback_history(packet.seq_num, packet.event_count, &packet.buf)
    {
        tracing::warn!("FeedbackSender failed to send Feedback History: {e}");
    }
}

fn lock(mutex: &Mutex<FeedbackSenderInner>) -> std::sync::MutexGuard<'_, FeedbackSenderInner> {
    // Poisoned Mutex: Zustand bleibt strukturell konsistent.
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl FeedbackSender {
    /// Port von `chiaki_feedback_sender_init()`.
    ///
    /// `takion` als `Arc<Takion>` (C: zeigergeteilter `ChiakiTakion*`).
    pub fn new(takion: Arc<Takion>) -> ChiakiResult<FeedbackSender> {
        let shared = Arc::new(Shared {
            takion,
            state_mutex: Mutex::new(FeedbackSenderInner::new()),
            state_cond: Condvar::new(),
            state_seq_num: AtomicU16::new(0),
        });

        let thread_shared = Arc::clone(&shared);
        let thread = Builder::new()
            .name("Chiaki Feedback Sender".to_string())
            .spawn(move || feedback_sender_thread_func(&thread_shared))
            .map_err(|e| {
                tracing::error!("FeedbackSender: thread create failed: {e}");
                ChiakiError::Thread
            })?;

        Ok(FeedbackSender {
            shared,
            thread: Some(thread),
        })
    }

    /// Port von `chiaki_feedback_sender_set_controller_state()`.
    ///
    /// Gleicher State -> No-op (kein History-Record, kein Wecken).
    pub fn set_controller_state(&self, state: &ControllerState) -> ChiakiResult<()> {
        let changed = lock(&self.shared.state_mutex).set_controller_state(state);
        if changed {
            self.shared.state_cond.notify_all();
        }
        Ok(())
    }

    /// Fortlaufende Feedback-State-Sequenznummer (Statistik/Test).
    pub fn state_seq_num(&self) -> u16 {
        self.shared.state_seq_num.load(Ordering::Relaxed)
    }
}

impl Drop for FeedbackSender {
    /// Port von `chiaki_feedback_sender_fini()`: stoppen und Thread joinen.
    fn drop(&mut self) {
        {
            let mut inner = lock(&self.shared.state_mutex);
            inner.should_stop = true;
        }
        self.shared.state_cond.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{
        BUTTON_BOX, BUTTON_CROSS, BUTTON_DPAD_UP, BUTTON_L1, BUTTON_L3, BUTTON_MOON,
        BUTTON_OPTIONS, BUTTON_PS, BUTTON_PYRAMID, BUTTON_R1, BUTTON_R3, BUTTON_TOUCHPAD,
    };
    use crate::takion::TakionPacketType;

    fn idle() -> ControllerState {
        ControllerState::default()
    }

    /// Alle Events einer Änderung in einen frischen Puffer (neuestes zuerst).
    fn event_bytes(prev: &ControllerState, now: &ControllerState) -> Vec<u8> {
        let mut history = FeedbackHistoryBuffer::new(0x10);
        for event in history_events(prev, now) {
            history.push(event);
        }
        let mut buf = [0u8; FEEDBACK_HISTORY_PACKET_BUF_SIZE];
        let n = history.format(&mut buf).unwrap();
        buf[..n].to_vec()
    }

    /// Die Pakete, die eine Änderung in die Schlange legt.
    fn packets(prev: &ControllerState, now: &ControllerState) -> Vec<HistoryPacket> {
        let mut inner = FeedbackSenderInner::new();
        inner.set_controller_state(prev);
        // wie im C-Test: frischer Puffer, nur die Events von prev -> now
        inner.history_packets.clear();
        inner.history_buf = FeedbackHistoryBuffer::new(FEEDBACK_HISTORY_BUFFER_SIZE);
        inner.history_seq_num = 0;
        inner.set_controller_state(now);
        inner.history_packets.into_iter().collect()
    }

    #[test]
    fn record_history_touch_down_up_and_move() {
        let prev = idle();
        let mut now = idle();

        // Touch starten (id 0, Position 100/200)
        now.start_touch(100, 200);
        assert_eq!(event_bytes(&prev, &now), vec![0xd0, 0x00, 0x06, 0x40, 0xc8]);

        // Bewegung auf (110, 220)
        let down = now;
        now.set_touch_pos(0, 110, 220);
        assert_eq!(event_bytes(&down, &now), vec![0xd0, 0x00, 0x06, 0xe0, 0xdc]);

        // Touch lösen -> touch up mit alten Koordinaten
        assert_eq!(event_bytes(&now, &idle()), vec![0xc0, 0x00, 0x06, 0xe0, 0xdc]);
    }

    #[test]
    fn record_history_button_edges() {
        let prev = idle();
        let mut now = idle();
        now.buttons = BUTTON_CROSS | BUTTON_PS;
        // newest first: PS-down (2 Byte), cross-down (3 Byte)
        assert_eq!(event_bytes(&prev, &now), vec![0x80, 0xae, 0x80, 0x88, 0xff]);

        // Keine Änderung -> kein Event
        assert!(history_events(&now, &now).is_empty());

        // Cross wieder loslassen
        let prev_state = now;
        now.buttons = BUTTON_PS;
        assert_eq!(event_bytes(&prev_state, &now), vec![0x80, 0x88, 0x00]);
    }

    #[test]
    fn record_history_dpad_3byte_touchpad_2byte() {
        let mut now = idle();
        now.buttons = BUTTON_DPAD_UP | BUTTON_TOUCHPAD;
        // newest first: touchpad-down (State im 2. Byte), dpad_up-down (State im 3. Byte)
        assert_eq!(event_bytes(&idle(), &now), vec![0x80, 0xb1, 0x80, 0x80, 0xff]);
    }

    #[test]
    fn record_history_analog_triggers() {
        let mut now = idle();
        now.l2_state = 0x42;
        now.r2_state = 0xff;
        // newest first: R2, L2 (jeweils 3 Byte mit analogem Wert)
        assert_eq!(event_bytes(&idle(), &now), vec![0x80, 0x87, 0xff, 0x80, 0x86, 0x42]);

        // L2-Wertänderung allein
        let mut now2 = now;
        now2.l2_state = 0x7f;
        assert_eq!(event_bytes(&now, &now2), vec![0x80, 0x86, 0x7f]);
    }

    // ---- Port von chiaki-ng test/feedback.c ----

    #[test]
    fn touchpad_click_release_before_touch_up() {
        let mut prev = idle();
        prev.start_touch(100, 200);
        prev.buttons = BUTTON_TOUCHPAD;
        let p = packets(&prev, &idle());
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].buf, vec![0x80, 0x91]); // click up
        assert_eq!(p[1].buf.len(), 5 + 2);
        assert_eq!(p[1].buf[0], 0xc0); // then touch up
    }

    #[test]
    fn touchpad_touch_down_before_click_press() {
        let mut now = idle();
        now.start_touch(100, 200);
        now.buttons = BUTTON_TOUCHPAD;
        let p = packets(&idle(), &now);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].buf.len(), 5);
        assert_eq!(p[0].buf[0], 0xd0); // touch down
        assert_eq!(p[1].buf.len(), 2 + 5);
        assert_eq!(p[1].buf[..2], [0x80, 0xb1]); // then click press
    }

    #[test]
    fn simultaneous_l2_r2_one_packet_each() {
        let mut now = idle();
        now.l2_state = 0x80;
        now.r2_state = 0xff;
        let p = packets(&idle(), &now);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].buf, vec![0x80, 0x86, 0x80]); // L2
        assert_eq!(p[1].buf, vec![0x80, 0x87, 0xff, 0x80, 0x86, 0x80]); // then R2
        // Nummer des neuesten Events, Anzahl der Events im Paket
        assert_eq!((p[0].seq_num, p[0].event_count), (0, 1));
        assert_eq!((p[1].seq_num, p[1].event_count), (1, 2));
    }

    #[test]
    fn no_change_no_packet() {
        assert!(packets(&idle(), &idle()).is_empty());
        let mut sticks = idle();
        sticks.right_x = 20_000; // Sticks gehen nur ins Feedback-State-Paket
        assert!(packets(&idle(), &sticks).is_empty());
    }

    #[test]
    fn history_window_keeps_last_8_events() {
        let mut inner = FeedbackSenderInner::new();
        let mut s = idle();
        for v in 1..=12u8 {
            s.l2_state = v;
            inner.set_controller_state(&s);
        }
        let last = inner.history_packets.back().unwrap();
        // 8 wiederholte + das neue Event
        assert_eq!(last.event_count, 9);
        assert_eq!(last.seq_num, 11);
        assert_eq!(last.buf.len(), 9 * 3);
        assert_eq!(inner.history_buf.len(), FEEDBACK_HISTORY_RESEND_EVENT_COUNT);
    }

    #[test]
    fn state_equals_for_feedback_ignores_buttons() {
        // Buttons sind irrelevant fürs Feedback-State-Paket
        let mut b = idle();
        b.buttons = 0xffffffff;
        assert!(controller_state_equals_for_feedback_state(&idle(), &b));

        // Sticks zählen
        let mut c = idle();
        c.left_x = 5;
        assert!(!controller_state_equals_for_feedback_state(&idle(), &c));

        // Float-Epsilon wie im C
        let mut d = idle();
        d.gyro_z = idle().gyro_z + 0.0000001 * 2.0;
        assert!(!controller_state_equals_for_feedback_state(&idle(), &d));
        let mut e = idle();
        e.orient_w = idle().orient_w + 0.0000001 / 2.0;
        assert!(controller_state_equals_for_feedback_state(&idle(), &e));
    }

    #[test]
    fn constants_match_c_header() {
        assert_eq!(FEEDBACK_STATE_TIMEOUT_MIN_MS, 8);
        assert_eq!(FEEDBACK_STATE_TIMEOUT_MAX_MS, 200);
        assert_eq!(FEEDBACK_HISTORY_BUFFER_SIZE, 0x10);
        assert_eq!(FEEDBACK_HISTORY_RESEND_EVENT_COUNT, 0x8);
        assert_eq!(FEEDBACK_HISTORY_TAIL_MS, [20, 50, 100, 200]);
        assert_eq!(FEEDBACK_HISTORY_PACKET_BUF_SIZE, 0x300);
        assert_eq!(FEEDBACK_HISTORY_PACKET_QUEUE_SIZE, 0x40);
    }

    // ---- Simulierte Konsole ----
    //
    // Modell nach chiaki-ng (4382c1c71, bc397a728): die Konsole merkt sich die
    // zuletzt angewandte Nummer, liest Byte 3 + 1 Events (mehr als im Paket =
    // Paket verworfen) und übernimmt davon nur so viele der neuesten, wie die
    // Nummer weitergerückt ist. Eine Wiederholung ändert also nichts.

    /// Knopfcode im History-Event → Knopf (3-Byte-Events: Zustand im 3. Byte).
    fn knopf_3byte(code: u8) -> Option<u32> {
        use crate::controller::{BUTTON_DPAD_DOWN, BUTTON_DPAD_LEFT, BUTTON_DPAD_RIGHT};
        Some(match code {
            0x80 => BUTTON_DPAD_UP,
            0x81 => BUTTON_DPAD_DOWN,
            0x82 => BUTTON_DPAD_LEFT,
            0x83 => BUTTON_DPAD_RIGHT,
            0x84 => BUTTON_L1,
            0x85 => BUTTON_R1,
            0x88 => BUTTON_CROSS,
            0x89 => BUTTON_MOON,
            0x8a => BUTTON_BOX,
            0x8b => BUTTON_PYRAMID,
            _ => return None,
        })
    }

    /// 2-Byte-Events: (Knopf, gedrückt).
    fn knopf_2byte(code: u8) -> Option<(u32, bool)> {
        use crate::controller::BUTTON_SHARE;
        let knopf = match code & !0x20 {
            0x8c => BUTTON_OPTIONS,
            0x8d => BUTTON_SHARE,
            0x8e => BUTTON_PS,
            0x8f => BUTTON_L3,
            0x90 => BUTTON_R3,
            0x91 => BUTTON_TOUCHPAD,
            _ => return None,
        };
        Some((knopf, code & 0x20 != 0))
    }

    struct Konsole {
        letzte: u16,
        buttons: u32,
        l2: u8,
        r2: u8,
        finger: u128,
        verworfen: usize,
    }

    impl Konsole {
        fn new() -> Self {
            Konsole { letzte: u16::MAX, buttons: 0, l2: 0, r2: 0, finger: 0, verworfen: 0 }
        }

        fn zerlegen(payload: &[u8]) -> Option<Vec<&[u8]>> {
            let mut events = Vec::new();
            let mut i = 0;
            while i < payload.len() {
                let len = match payload[i] {
                    0xd0 | 0xc0 => 5,
                    0x80 if (0x80..=0x8b).contains(payload.get(i + 1)?) => 3,
                    0x80 => 2,
                    _ => return None,
                };
                events.push(payload.get(i..i + len)?);
                i += len;
            }
            Some(events)
        }

        fn anwenden(&mut self, ev: &[u8]) {
            match ev[0] {
                0xd0 => self.finger |= 1 << (ev[1] & 0x7f),
                0xc0 => self.finger &= !(1 << (ev[1] & 0x7f)),
                _ if ev.len() == 3 => match ev[1] {
                    0x86 => self.l2 = ev[2],
                    0x87 => self.r2 = ev[2],
                    code => {
                        let knopf = knopf_3byte(code).expect("unbekannter Knopf");
                        if ev[2] != 0 { self.buttons |= knopf } else { self.buttons &= !knopf }
                    }
                },
                _ => {
                    let (knopf, an) = knopf_2byte(ev[1]).expect("unbekannter Knopf");
                    if an { self.buttons |= knopf } else { self.buttons &= !knopf }
                }
            }
        }

        /// Ein Paket so, wie es auf dem Draht liegt (Header + Payload).
        fn empfangen(&mut self, paket: &[u8]) {
            assert_eq!(paket[0], TakionPacketType::FeedbackHistory as u8);
            let seq = u16::from_be_bytes([paket[1], paket[2]]);
            let anzahl = usize::from(paket[3]) + 1;
            let Some(events) = Self::zerlegen(&paket[0xc..]) else {
                self.verworfen += 1;
                return;
            };
            if anzahl > events.len() {
                self.verworfen += 1;
                return;
            }
            let neu = usize::from(seq.wrapping_sub(self.letzte));
            if neu == 0 || neu >= 0x8000 {
                return; // schon angewandt
            }
            for ev in events[..neu.min(anzahl)].iter().rev() {
                self.anwenden(ev);
            }
            self.letzte = seq;
        }

        fn stimmt(&self, s: &ControllerState) -> bool {
            let finger = s
                .touches
                .iter()
                .filter(|t| t.id >= 0)
                .fold(0u128, |f, t| f | 1 << t.id);
            (self.buttons, self.l2, self.r2, self.finger) == (s.buttons, s.l2_state, s.r2_state, finger)
        }
    }

    /// Der Sender mit simulierter Uhr: Hauptthread (`setzen`) und Sender-Thread
    /// (`thread`) wie im echten Ablauf, das Netz verliert Pakete nach Wunsch.
    struct Sim {
        inner: FeedbackSenderInner,
        jetzt: u64,
        letzter_state: u64,
        wecken: u64,
        konsole: Konsole,
        /// Die nächsten so vielen History-Pakete gehen verloren.
        verlieren: usize,
        verlust_prozent: u64,
        zufall: u64,
        gesendet: usize,
        verloren: usize,
        states: usize,
    }

    impl Sim {
        fn new(verlust_prozent: u64) -> Self {
            let inner = FeedbackSenderInner::new();
            let wecken = inner.wait_timeout_ms(0, 0).unwrap();
            Sim {
                inner,
                jetzt: 0,
                letzter_state: 0,
                wecken,
                konsole: Konsole::new(),
                verlieren: 0,
                verlust_prozent,
                zufall: 0x2545_f491_4f6c_dd1d,
                gesendet: 0,
                verloren: 0,
                states: 0,
            }
        }

        fn zufall(&mut self) -> u64 {
            self.zufall ^= self.zufall << 13;
            self.zufall ^= self.zufall >> 7;
            self.zufall ^= self.zufall << 17;
            self.zufall
        }

        fn setzen(&mut self, s: &ControllerState) {
            self.inner.set_controller_state(s);
            self.thread();
        }

        fn warten(&mut self, ms: u64) {
            for _ in 0..ms {
                self.jetzt += 1;
                self.thread();
            }
        }

        /// Der Sender-Thread läuft, bis er wieder schlafen würde.
        fn thread(&mut self) {
            for _ in 0..10_000 {
                let wach = self.inner.controller_state_changed || self.jetzt >= self.wecken;
                if !wach {
                    return;
                }
                let v = self.inner.take_send(self.jetzt, self.letzter_state);
                if let Some(s) = v.state {
                    self.inner.controller_state_prev = s;
                    self.letzter_state = self.jetzt;
                    self.states += 1;
                }
                if let Some(p) = v.history {
                    self.draht(&p);
                }
                self.wecken = self.jetzt + self.inner.wait_timeout_ms(self.jetzt, self.letzter_state).unwrap_or(0);
            }
            panic!("der Sender-Thread kommt nicht zur Ruhe");
        }

        /// Header wie `Takion::send_feedback_history` (ohne Verschlüsselung).
        fn draht(&mut self, p: &HistoryPacket) {
            self.gesendet += 1;
            let zufaellig = self.verlust_prozent > 0 && self.zufall() % 100 < self.verlust_prozent;
            if self.verlieren > 0 || zufaellig {
                self.verlieren = self.verlieren.saturating_sub(1);
                self.verloren += 1;
                return;
            }
            let mut paket = vec![0u8; 0xc];
            paket[0] = TakionPacketType::FeedbackHistory as u8;
            paket[1..3].copy_from_slice(&p.seq_num.to_be_bytes());
            paket[3] = p.event_count.saturating_sub(1);
            paket.extend_from_slice(&p.buf);
            self.konsole.empfangen(&paket);
        }
    }

    /// Zielen (L2) und gleichzeitig schießen (R2): vorher kam nur R2 an.
    #[test]
    fn konsole_l2_und_r2_gleichzeitig() {
        let mut sim = Sim::new(0);
        let mut s = idle();
        for (l2, r2) in [(60, 40), (140, 120), (255, 255), (255, 200), (0, 0)] {
            s.l2_state = l2;
            s.r2_state = r2;
            sim.setzen(&s);
            assert!(sim.konsole.stimmt(&s), "L2 {l2} R2 {r2}: Konsole L2 {} R2 {}", sim.konsole.l2, sim.konsole.r2);
        }
    }

    /// Knopf drücken, während ein Trigger sich bewegt (z. B. X beim Zielen).
    #[test]
    fn konsole_knopf_neben_trigger() {
        let mut sim = Sim::new(0);
        let mut s = idle();
        s.l2_state = 90;
        s.buttons = BUTTON_CROSS | BUTTON_L1;
        sim.setzen(&s);
        assert!(sim.konsole.stimmt(&s));
        s.l2_state = 200;
        s.buttons = BUTTON_L1;
        sim.setzen(&s);
        assert!(sim.konsole.stimmt(&s));
        assert_eq!(sim.konsole.verworfen, 0);
    }

    /// Ein verlorenes Paket wird mit dem nächsten nachgeholt.
    #[test]
    fn konsole_holt_verlorenes_paket_nach() {
        let mut sim = Sim::new(0);
        let mut s = idle();
        s.buttons = BUTTON_CROSS;
        sim.verlieren = 1;
        sim.setzen(&s);
        assert!(!sim.konsole.stimmt(&s), "verloren");
        s.l2_state = 255;
        sim.setzen(&s);
        assert!(sim.konsole.stimmt(&s), "X kam mit dem L2-Paket nach");
    }

    /// Das Loslassen geht verloren und danach passiert nichts: das Nachsenden
    /// (20 ms später) lässt den Knopf trotzdem los, und Wiederholungen ändern nichts.
    #[test]
    fn konsole_nachsenden_nach_verlorenem_loslassen() {
        let mut sim = Sim::new(0);
        let mut s = idle();
        s.buttons = BUTTON_R1;
        sim.setzen(&s);
        assert!(sim.konsole.stimmt(&s));
        s.buttons = 0;
        sim.verlieren = 1;
        sim.setzen(&s);
        assert_eq!(sim.konsole.buttons, BUTTON_R1, "R1 hängt noch");
        sim.warten(19);
        assert_eq!(sim.konsole.buttons, BUTTON_R1);
        sim.warten(1);
        assert!(sim.konsole.stimmt(&s), "nach 20 ms losgelassen");
        let vorher = sim.gesendet;
        sim.warten(400);
        assert_eq!(sim.gesendet - vorher, 3, "noch 50/100/200 ms, dann Ruhe");
        assert!(sim.konsole.stimmt(&s));
    }

    /// Eine Partie im Takt des Mandos (4 ms): Knöpfe, L2/R2 und Sticks
    /// durcheinander. Ohne Verluste stimmt die Konsole nach jedem Schritt sofort
    /// (keine Verzögerung); mit 13 % Verlust (wie im chiaki-ng-Bericht) spätestens
    /// nach den Nachsendungen.
    #[test]
    fn konsole_partie_im_mando_takt() {
        let knoepfe = [
            BUTTON_CROSS, BUTTON_MOON, BUTTON_BOX, BUTTON_PYRAMID, BUTTON_L1, BUTTON_R1,
            BUTTON_L3, BUTTON_R3, BUTTON_DPAD_UP, BUTTON_OPTIONS,
        ];
        for verlust in [0, 5, 13] {
            let mut sim = Sim::new(verlust);
            let mut s = idle();
            let (mut ziel_l2, mut ziel_r2) = (0u8, 0u8);
            for schritt in 0..5_000 {
                let r = sim.zufall();
                if r.is_multiple_of(7) {
                    s.buttons ^= knoepfe[(r >> 8) as usize % knoepfe.len()];
                }
                if r % 50 == 1 {
                    ziel_l2 = if ziel_l2 == 0 { 255 } else { 0 };
                }
                if r % 40 == 2 {
                    ziel_r2 = if ziel_r2 == 0 { 255 } else { 0 };
                }
                // Trigger brauchen ~40 ms für den Weg
                let annaehern = |v: u8, ziel: u8| -> u8 {
                    if v < ziel { v.saturating_add(30).min(ziel) } else { v.saturating_sub(30).max(ziel) }
                };
                s.l2_state = annaehern(s.l2_state, ziel_l2);
                s.r2_state = annaehern(s.r2_state, ziel_r2);
                s.right_x = (r >> 16) as i16;
                s.left_y = (r >> 32) as i16;
                sim.setzen(&s);
                if verlust == 0 {
                    assert!(
                        sim.konsole.stimmt(&s),
                        "Schritt {schritt}: Konsole {:#x} L2 {} R2 {}, Mando {:#x} L2 {} R2 {}",
                        sim.konsole.buttons, sim.konsole.l2, sim.konsole.r2,
                        s.buttons, s.l2_state, s.r2_state
                    );
                }
                sim.warten(4);
            }
            sim.warten(300);
            assert!(
                sim.konsole.stimmt(&s),
                "{verlust} % Verlust ({} von {} Paketen): Konsole {:#x} L2 {} R2 {}, Mando {:#x} L2 {} R2 {}",
                sim.verloren, sim.gesendet, sim.konsole.buttons, sim.konsole.l2, sim.konsole.r2,
                s.buttons, s.l2_state, s.r2_state
            );
            assert_eq!(sim.konsole.verworfen, 0, "kein Paket darf abgelehnt werden");
            assert!(sim.states > 4_000, "Sticks: ein Feedback-State pro Änderung");
        }
    }

    /// Das alte Format (alle Events in einem Paket, Byte 3 = 0, Nummer pro
    /// Paket) verliert bei der simulierten Konsole L2 — der Fehler von vorher.
    #[test]
    fn konsole_altes_format_verlor_l2() {
        let mut k = Konsole::new();
        let mut paket = vec![0u8; 0xc];
        paket[0] = TakionPacketType::FeedbackHistory as u8;
        paket.extend_from_slice(&[0x80, 0x87, 0xff, 0x80, 0x86, 0xff]); // R2, L2
        k.empfangen(&paket);
        assert_eq!((k.l2, k.r2), (0, 255));
    }
}
