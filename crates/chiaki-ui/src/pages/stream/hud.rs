//! HUD + Einblend-Panel (ui-v2-spec §2.4 „Stream (HUD)"): ausblendbare
//! Stats-Badges (Bitrate, RTT, Loss, Frame-Time, FPS, Audio-Puffer,
//! Decoder-Backend, Haptics), der NVIDIA-VSR-Badge oben rechts, die
//! optionale Debug-Zeile (`settings/overlay_debug`) und der Options-Knopf.
//! Extra: das Einblend-Panel (Taste H bzw. Options-Klick) ist jetzt das
//! Schnellmenü in `menu.rs`.
//!
//! Badge-Filterung (modular konfigurierbar): der Master
//! `settings/show_stream_stats` blendet die komplette Badge-Reihe aus, je
//! Badge gibt es einen Einzel-Toggle (`settings/overlay_*`, Default an =
//! heutiges Verhalten). Die reine Filterlogik liegt in [`badge_visible`]
//! (getestet); die Flags werden 1×/Frame als [`OverlayConfig`] in den
//! Snapshot übernommen (state::snapshot), damit der Render-Pfad kein
//! Settings-Lock sieht. Die Badge-Reihe bricht bei schmalen Fenstern um
//! (`flex_wrap`), statt zu clippen; sind alle Badges aus, entfällt sie ganz
//! (kein leerer Streifen).
//!
//! Extra (extensiones, fase 3): los widgets de las extensiones van en su propia fila, debajo de
//! las estadísticas y con el borde del color de acento, para no confundirlos con los de la app
//! ([`widgets_ext`]).

use gpui::{
    div, px, App, ClickEvent, InteractiveElement as _, IntoElement, ParentElement as _, Styled,
    Window,
};

use chiaki_settings::settings::Settings;

use crate::components::{IconButton, StatusBadge, StatusKind};
use crate::theme;
use chiaki_i18n::t;

use super::extensiones::WidgetExt;
use super::state::{HudStats, StreamSnapshot};

// ---------------------------------------------------------------------------
// Badge-Filterung (reine Logik, settings-getrieben)
// ---------------------------------------------------------------------------

/// Die 8 Stats-Badges der Badge-Reihe (VSR-Badge zählt NICHT dazu — er
/// hängt an `settings/show_vsr_badge`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeKind {
    Bitrate,
    Rtt,
    Loss,
    FrameTime,
    Fps,
    Audio,
    Decoder,
    Haptics,
}

/// Alle Badge-Arten in der Anzeigereihenfolge.
pub const BADGE_KINDS: [BadgeKind; 8] = [
    BadgeKind::Bitrate,
    BadgeKind::Rtt,
    BadgeKind::Loss,
    BadgeKind::FrameTime,
    BadgeKind::Fps,
    BadgeKind::Audio,
    BadgeKind::Decoder,
    BadgeKind::Haptics,
];

/// Reine Filterlogik: Ist diese Badge sichtbar?
///
/// Master `settings/show_stream_stats` (aus = gar keine Badges) UND der
/// Einzel-Toggle `settings/overlay_<badge>` (Default an = heutiges
/// Verhalten). Der VSR-Badge läuft separat über `show_vsr_badge`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn badge_visible(kind: BadgeKind, settings: &Settings) -> bool {
    if !settings.show_stream_stats() {
        return false;
    }
    match kind {
        BadgeKind::Bitrate => settings.overlay_bitrate(),
        BadgeKind::Rtt => settings.overlay_rtt(),
        BadgeKind::Loss => settings.overlay_loss(),
        BadgeKind::FrameTime => settings.overlay_frametime(),
        BadgeKind::Fps => settings.overlay_fps(),
        BadgeKind::Audio => settings.overlay_audio(),
        BadgeKind::Decoder => settings.overlay_decoder(),
        BadgeKind::Haptics => settings.overlay_haptics(),
    }
}

/// Pro-Badge-Sichtbarkeit + Debug-Zeilen-Flag — einmal pro Frame aus den
/// Settings gelesen (Snapshot-Pfad), damit `stats_row` ohne Lock baut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OverlayConfig {
    pub master: bool,
    pub bitrate: bool,
    pub rtt: bool,
    pub loss: bool,
    pub frame_time: bool,
    pub fps: bool,
    pub audio: bool,
    pub decoder: bool,
    pub haptics: bool,
    pub debug: bool,
}

impl OverlayConfig {
    pub fn from_settings(s: &Settings) -> Self {
        Self {
            master: s.show_stream_stats(),
            bitrate: s.overlay_bitrate(),
            rtt: s.overlay_rtt(),
            loss: s.overlay_loss(),
            frame_time: s.overlay_frametime(),
            fps: s.overlay_fps(),
            audio: s.overlay_audio(),
            decoder: s.overlay_decoder(),
            haptics: s.overlay_haptics(),
            debug: s.overlay_debug(),
        }
    }

    /// Sichtbarkeit eines Badges (gleiche Logik wie [`badge_visible`], nur
    /// auf der pro-Frame-Kopie gearbeitet).
    pub fn badge(&self, kind: BadgeKind) -> bool {
        if !self.master {
            return false;
        }
        match kind {
            BadgeKind::Bitrate => self.bitrate,
            BadgeKind::Rtt => self.rtt,
            BadgeKind::Loss => self.loss,
            BadgeKind::FrameTime => self.frame_time,
            BadgeKind::Fps => self.fps,
            BadgeKind::Audio => self.audio,
            BadgeKind::Decoder => self.decoder,
            BadgeKind::Haptics => self.haptics,
        }
    }

    /// Mindestens eine Badge sichtbar? (aus → Reihe komplett weglassen,
    /// kein leerer Streifen).
    pub fn any_badge(&self) -> bool {
        BADGE_KINDS.iter().any(|&kind| self.badge(kind))
    }
}

/// Eine Stat-Badge (Caption-Label + Wert, dunkler Pill-Hintergrund).
/// Extra: auch im Kopf des Schnellmenüs (`menu.rs`).
pub(super) fn stat_badge(label: &str, value: String) -> gpui::AnyElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .px(px(theme::SP_2))
        .py(px(theme::SP_1))
        .rounded(px(theme::RADIUS_SM))
        .bg(gpui::black().opacity(0.35))
        .border_1()
        .border_color(theme::hairline())
        .child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .font_weight(gpui::FontWeight(theme::WEIGHT_CAPTION))
                .text_color(theme::text_secondary())
                .child(label.to_string()),
        )
        .child(
            div()
                // min-width: Werte wie „—“ ↔ „50.8 ms“ sollen die Badge-
                // Reihe nicht jede Sekunde verschieben (Spec: „nichts hüpft“).
                .min_w(px(40.0))
                .text_size(px(theme::SIZE_CAPTION))
                .font_weight(gpui::FontWeight(theme::WEIGHT_CAPTION))
                .text_color(theme::text_primary())
                .whitespace_nowrap()
                .child(value),
        )
        .into_any_element()
}

/// Ancho de la barra de un widget `barra`.
const ANCHO_BARRA: f32 = 56.0;

/// Extra: un widget de una extensión: su ícono, su nombre, su valor y, si es una barra, cuánto
/// está llena.
fn widget_ext(i: usize, w: &WidgetExt) -> gpui::AnyElement {
    let barra = w.barra.map(|f| {
        div()
            .w(px(ANCHO_BARRA))
            .h(px(4.0))
            .rounded(px(2.0))
            .bg(gpui::white().opacity(0.18))
            .debug_selector(move || format!("hud-widget-{i}-barra"))
            .child(
                div()
                    .h_full()
                    .w(px(ANCHO_BARRA * f.clamp(0.0, 1.0)))
                    .rounded(px(2.0))
                    .bg(theme::accent())
                    .debug_selector(move || format!("hud-widget-{i}-relleno")),
            )
    });
    div()
        .flex()
        .items_center()
        .gap_2()
        .px(px(theme::SP_2))
        .py(px(theme::SP_1))
        .rounded(px(theme::RADIUS_SM))
        .bg(gpui::black().opacity(0.35))
        .border_1()
        .border_color(theme::accent().opacity(0.5))
        .debug_selector(move || format!("hud-widget-{i}"))
        .children(w.icono.map(|p| crate::icons::icon(p, 14.0, theme::text_secondary())))
        .child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .font_weight(gpui::FontWeight(theme::WEIGHT_CAPTION))
                .text_color(theme::text_secondary())
                .whitespace_nowrap()
                .child(w.nombre.clone()),
        )
        .child(
            div()
                .min_w(px(24.0))
                .text_size(px(theme::SIZE_CAPTION))
                .font_weight(gpui::FontWeight(theme::WEIGHT_CAPTION))
                .text_color(theme::text_primary())
                .whitespace_nowrap()
                .child(w.valor.clone()),
        )
        .children(barra)
        .into_any_element()
}

/// Extra: la fila de los widgets de las extensiones (`None` si no hay ninguno). Como la de las
/// estadísticas, se parte en varias líneas si la ventana es angosta.
pub(super) fn widgets_ext(widgets: &[WidgetExt]) -> Option<gpui::AnyElement> {
    if widgets.is_empty() {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_wrap()
            .gap(px(theme::SP_1))
            .debug_selector(|| "hud-extensiones".to_owned())
            .children(widgets.iter().enumerate().map(|(i, w)| widget_ext(i, w)))
            .into_any_element(),
    )
}

/// Format-Helfer: F32 mit einer Nachkommastelle.
pub(super) fn f1(v: f32) -> String {
    format!("{v:.1}")
}

/// Die Stats-Badge-Zeile (ausblendbar via Taste H / HUD-Toggle), gefiltert
/// nach den Overlay-Einzel-Toggles: Master aus → `None`, alle Einzel-
/// Toggles aus → `None` (kein leerer Streifen). Die Reihe bricht bei
/// schmalen Fenstern um (`flex_wrap`), statt zu clippen.
pub fn stats_row(snap: &StreamSnapshot) -> Option<gpui::AnyElement> {
    let cfg = &snap.overlay;
    if !cfg.any_badge() {
        return None;
    }
    let HudStats { bitrate_mbit, rtt_ms, loss_pct, frame_time_ms, fps, audio_fill_ms, decoder, haptics } =
        &snap.stats;
    let mut badges: Vec<gpui::AnyElement> = Vec::new();
    if cfg.badge(BadgeKind::Bitrate) {
        badges.push(stat_badge(
            t!("stream.hud.bitrate"),
            if *bitrate_mbit > 0.0 { format!("{f} Mbit/s", f = f1(*bitrate_mbit)) } else { "—".into() },
        ));
    }
    if cfg.badge(BadgeKind::Rtt) {
        badges.push(stat_badge(
            t!("stream.hud.rtt"),
            rtt_ms.map(|v| format!("{f} ms", f = f1(v))).unwrap_or_else(|| "—".into()),
        ));
    }
    if cfg.badge(BadgeKind::Loss) {
        badges.push(stat_badge(
            t!("stream.hud.loss"),
            loss_pct.map(|v| format!("{f} %", f = f1(v))).unwrap_or_else(|| "—".into()),
        ));
    }
    if cfg.badge(BadgeKind::FrameTime) {
        badges.push(stat_badge(
            t!("stream.hud.frame_time"),
            if *frame_time_ms > 0.0 { format!("{f} ms", f = f1(*frame_time_ms)) } else { "—".into() },
        ));
    }
    if cfg.badge(BadgeKind::Fps) {
        badges.push(stat_badge(t!("stream.hud.fps"), if *fps > 0.5 { f1(*fps) } else { "—".into() }));
    }
    if cfg.badge(BadgeKind::Audio) {
        badges.push(stat_badge(t!("stream.hud.audio"), format!("{f} ms", f = f1(*audio_fill_ms))));
    }
    if cfg.badge(BadgeKind::Decoder) {
        badges.push(stat_badge(t!("stream.hud.decoder"), decoder.clone()));
    }
    if cfg.badge(BadgeKind::Haptics) {
        badges.push(stat_badge(t!("stream.hud.haptics"), haptics.clone()));
    }
    let mut row = div().flex().flex_wrap().gap_2();
    for badge in badges {
        row = row.child(badge);
    }
    Some(row.into_any_element())
}

/// Die optionale Debug-Zeile unterm HUD (settings/overlay_debug):
/// monospaced Caption-Stil, live Werte aus Presenter-/Sink-/Slot-Statistik
/// (Zusammenbau siehe `state::StreamUiState::update_stats`).
pub fn debug_line(text: &str) -> gpui::AnyElement {
    div()
        .min_w_0()
        .max_w_full()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(px(theme::SIZE_CAPTION))
        .font_family("Consolas")
        .text_color(theme::text_secondary())
        .child(text.to_string())
        .into_any_element()
}

/// VSR-Badge oben rechts: „● NVIDIA VSR · 2x" (grün) solange VSR aktiv
/// (Extra: „● AMD VideoSR" mit der superresolución AMD, „● RTX VSR · HDR" con RTX Video,
/// „● Fluidez AMD · 30 → 60 fps" con la fluidez AMD).
pub fn vsr_badge(snap: &StreamSnapshot) -> Option<gpui::AnyElement> {
    let escalado = snap.vsr_active || snap.amd_sr_active || snap.rtx.activa();
    if !(escalado || snap.fluidez.is_some()) || !snap.vsr_badge_wanted {
        return None;
    }
    let label = if !escalado {
        String::new()
    } else if let Some(rtx) = snap.rtx.etiqueta() {
        format!("● {rtx}")
    } else if !snap.vsr_active {
        "● AMD VideoSR".to_string()
    } else if snap.vsr_scale > 100 {
        format!("● NVIDIA VSR · {}x", snap.vsr_scale / 100)
    } else {
        "● NVIDIA VSR".to_string()
    };
    // Extra: fluidez AMD.
    let label = match snap.fluidez {
        Some((de, a)) => {
            let fluidez = t!("stream.hud.fluidez", de = de, a = a);
            if label.is_empty() {
                format!("● {fluidez}")
            } else {
                format!("{label} · {fluidez}")
            }
        }
        None => label,
    };
    Some(
        div()
            .flex()
            .items_center()
            .px(px(theme::SP_2))
            .py(px(theme::SP_1))
            .rounded(px(theme::RADIUS_SM))
            .bg(gpui::black().opacity(0.35))
            .border_1()
            .border_color(theme::success())
            .child(
                div()
                    .text_size(px(theme::SIZE_CAPTION))
                    .font_weight(gpui::FontWeight(theme::WEIGHT_CAPTION))
                    .text_color(theme::success())
                    .child(label),
            )
            .into_any_element(),
    )
}

/// Live-Badge + Host-Name oben links.
pub fn live_badge(snap: &StreamSnapshot) -> gpui::AnyElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .child(StatusBadge::new(StatusKind::Ready).label(if snap.fake { t!("stream.hud.live_fake") } else { t!("stream.hud.live") }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                // Lange Host-Namen: eine Zeile, rechts geclippt.
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(theme::SIZE_BODY))
                .font_weight(gpui::FontWeight(theme::WEIGHT_HEADLINE))
                .text_color(theme::text_primary())
                .child(snap.host_label.clone()),
        )
        .into_any_element()
}

/// Options-IconButton (Panel-Toggle) für die Topbar.
pub fn options_button(
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::AnyElement {
    IconButton::new("stream-options", crate::icons::paths::SETTINGS, t!("stream.panel.options"))
        .active(active)
        .size(40.0)
        .on_click(on_click)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chiaki_settings::settings::SettingsPaths;

    fn test_settings() -> Settings {
        let base = std::env::temp_dir().join(format!(
            "chiaki-ui-hud-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        Settings::open_at(SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base,
        })
        .unwrap()
    }

    /// Defaults: Master aus (C++-Default) → gar keine Badges, egal was die
    /// Einzel-Toggles liefern; Master an + Defaults → alle 8 Badges an.
    #[test]
    fn badge_visible_defaults() {
        let s = test_settings();
        // Master-Default (false, wie im C++) schaltet die ganze Reihe aus.
        for kind in BADGE_KINDS {
            assert!(!badge_visible(kind, &s), "{kind:?} muss hinter dem Master hängen");
        }
        let mut s = test_settings();
        s.set_show_stream_stats(true);
        for kind in BADGE_KINDS {
            assert!(badge_visible(kind, &s), "{kind:?} Default muss AN sein");
        }
        assert!(!s.overlay_debug(), "Debug-Zeile Default muss AUS sein");
    }

    /// Einzel-Toggles: pro Badge einer, die anderen bleiben an.
    #[test]
    fn badge_visible_single_toggles() {
        let mut s = test_settings();
        s.set_show_stream_stats(true);
        s.set_overlay_bitrate(false);
        s.set_overlay_fps(false);
        s.set_overlay_debug(true);
        assert!(!badge_visible(BadgeKind::Bitrate, &s));
        assert!(!badge_visible(BadgeKind::Fps, &s));
        for kind in BADGE_KINDS {
            if matches!(kind, BadgeKind::Bitrate | BadgeKind::Fps) {
                continue;
            }
            assert!(badge_visible(kind, &s), "{kind:?} darf nicht mit aus");
        }
        // Master aus → auch eingeschaltete Einzel-Toggles zeigen nichts.
        s.set_show_stream_stats(false);
        assert!(!badge_visible(BadgeKind::Rtt, &s));
    }

    /// OverlayConfig (Snapshot-Kopie) spiegelt badge_visible und liefert
    /// any_badge() = false, wenn alles aus ist (Reihe ganz weglassen).
    #[test]
    fn overlay_config_mirrors_badge_visible() {
        let mut s = test_settings();
        s.set_show_stream_stats(true);
        let cfg = OverlayConfig::from_settings(&s);
        assert!(cfg.any_badge());
        for kind in BADGE_KINDS {
            assert!(cfg.badge(kind));
        }
        assert!(!cfg.debug);

        s.set_overlay_decoder(false);
        s.set_overlay_haptics(false);
        let cfg = OverlayConfig::from_settings(&s);
        assert!(!cfg.badge(BadgeKind::Decoder));
        assert!(!cfg.badge(BadgeKind::Haptics));
        assert!(cfg.any_badge(), "6 Badges noch an → Reihe bleibt");

        // Master aus → any_badge false (auch bei allen Einzel-Toggles an).
        let mut s = test_settings();
        let cfg = OverlayConfig::from_settings(&s);
        assert!(!cfg.any_badge());
        // Debug-Flag unabhängig vom Master.
        s.set_overlay_debug(true);
        let cfg = OverlayConfig::from_settings(&s);
        assert!(cfg.debug);
        assert!(!cfg.any_badge());
    }

    /// Los widgets de las extensiones: uno por valor, en su fila; la barra, llena según su
    /// valor; sin widgets, no hay fila.
    #[gpui::test]
    fn se_dibujan_los_widgets_de_las_extensiones(cx: &mut gpui::TestAppContext) {
        use gpui::{Context, Render};
        struct Hud(Vec<WidgetExt>);
        impl Render for Hud {
            fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
                div().w(px(720.0)).flex().flex_col().children(widgets_ext(&self.0))
            }
        }
        let w = |valor: &str, barra| WidgetExt {
            clave: 0,
            nombre: "Clips".into(),
            icono: Some(crate::icons::paths::SCISSORS),
            valor: valor.into(),
            barra,
        };
        let (_, vcx) = cx.add_window_view(|_, _| Hud(vec![w("3", None), w("1 / 4", Some(0.25))]));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("hud-extensiones").is_some());
        assert!(vcx.debug_bounds("hud-widget-0").is_some());
        assert!(vcx.debug_bounds("hud-widget-0-barra").is_none(), "un número no lleva barra");
        let barra = vcx.debug_bounds("hud-widget-1-barra").expect("sin la barra");
        let relleno = vcx.debug_bounds("hud-widget-1-relleno").unwrap();
        assert_eq!(barra.size.width, px(ANCHO_BARRA));
        assert_eq!(relleno.size.width, px(ANCHO_BARRA * 0.25));
        let (_, vcx) = cx.add_window_view(|_, _| Hud(Vec::new()));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("hud-extensiones").is_none());
    }
}
