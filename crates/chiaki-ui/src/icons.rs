//! Eingebettete SVG-Icons + gpui-`AssetSource`.
//!
//! gpui 0.2.2 rendert `svg()`-Elemente über den `SvgRenderer`, der Pfade
//! über die `AssetSource` der Anwendung auflöst. [`IconAssets`] liefert die
//! hier eingebetteten Feather/Lucide-artigen 24×24-Stroke-Icons als Bytes;
//! die Tintenfarbe kommt aus `.text_color(...)` am svg-Element (gpui rendert
//! die Alpha-Maske in der Textfarbe).
//!
//! Neue Icons: hier eine `include_str!`-freie Konstante ergänzen und in
//! [`ICONS`] registrieren. Pfade immer über [`paths`] referenzieren.

use gpui::{svg, Svg, Styled as _};
use std::borrow::Cow;

/// Icon-Pfade (Schlüssel der Asset-Quelle).
pub mod paths {
    pub const HOME: &str = "icons/home.svg";
    pub const CONSOLE: &str = "icons/console.svg";
    pub const SETTINGS: &str = "icons/settings.svg";
    pub const INFO: &str = "icons/info.svg";
    pub const POWER: &str = "icons/power.svg";
    pub const PLAY: &str = "icons/play.svg";
    pub const CLOSE: &str = "icons/close.svg";
    pub const CHEVRON_DOWN: &str = "icons/chevron-down.svg";
    pub const CHECK: &str = "icons/check.svg";
    pub const SEARCH: &str = "icons/search.svg";
    pub const GLOBE: &str = "icons/globe.svg";
    pub const EDIT: &str = "icons/edit.svg";
    pub const TRASH: &str = "icons/trash.svg";
    pub const PULSE: &str = "icons/pulse.svg";
    pub const LINK: &str = "icons/link.svg";
    pub const USER_PLUS: &str = "icons/user-plus.svg";
    pub const NETWORK: &str = "icons/network.svg";
    pub const MAP_PIN: &str = "icons/map-pin.svg";
    pub const CLOCK: &str = "icons/clock.svg";
    pub const LIGHTBULB: &str = "icons/lightbulb.svg";
    pub const CHEVRON_RIGHT: &str = "icons/chevron-right.svg";
    pub const MORE: &str = "icons/more-horizontal.svg";
    // Extra: carpeta (acceso a Clips en Inicio).
    pub const FOLDER: &str = "icons/folder.svg";
    // Extra: filas del menú rápido del stream (`pages::stream::menu`).
    pub const POINTER: &str = "icons/pointer.svg";
    pub const MIC: &str = "icons/mic.svg";
    pub const MIC_OFF: &str = "icons/mic-off.svg";
    pub const RATIO: &str = "icons/ratio.svg";
    pub const MAXIMIZE: &str = "icons/maximize.svg";
    pub const CHART: &str = "icons/chart.svg";
    pub const REFRESH: &str = "icons/refresh.svg";
    pub const LAYERS: &str = "icons/layers.svg";
    pub const SPARKLES: &str = "icons/sparkles.svg";
    pub const SUN: &str = "icons/sun.svg";
    pub const SCISSORS: &str = "icons/scissors.svg";
    pub const RECORD: &str = "icons/record.svg";
    pub const RADIO: &str = "icons/radio.svg";
    pub const EYE_OFF: &str = "icons/eye-off.svg";
    pub const MOON: &str = "icons/moon.svg";
    pub const LOG_OUT: &str = "icons/log-out.svg";
    // Extra: consolas genéricas (sin logos), ver `crate::consola`.
    pub const CONSOLA_VERTICAL: &str = "icons/consola-vertical.svg";
    pub const CONSOLA_PLANA: &str = "icons/consola-plana.svg";
    pub const CONSOLA_CURVA: &str = "icons/consola-curva.svg";
    pub const CONSOLA_CAJA: &str = "icons/consola-caja.svg";
    pub const CONSOLA_TORRE: &str = "icons/consola-torre.svg";
    // Extra: rediseño (barra lateral, Inicio, perfiles, Big Picture).
    pub const CHEVRON_UP: &str = "icons/chevron-up.svg";
    pub const FILM: &str = "icons/film.svg";
    pub const CAPTURA: &str = "icons/captura.svg";
    pub const STAR: &str = "icons/star.svg";
    pub const ARROW_UP: &str = "icons/arrow-up.svg";
    pub const ARROW_DOWN: &str = "icons/arrow-down.svg";
    pub const LOCK: &str = "icons/lock.svg";
    pub const GAMEPAD: &str = "icons/gamepad.svg";
    pub const DELETE: &str = "icons/delete.svg";
    pub const PLUS: &str = "icons/plus.svg";
    pub const USERS: &str = "icons/users.svg";
    pub const MAXIMIZE_BP: &str = "icons/big-picture.svg";
}

// Extra: rediseño. Mismo estilo (24×24, trazo 2, Lucide).
const ICON_CHEVRON_UP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"##;
const ICON_FILM: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M7 3v18"/><path d="M3 7.5h4"/><path d="M3 12h18"/><path d="M3 16.5h4"/><path d="M17 3v18"/><path d="M17 7.5h4"/><path d="M17 16.5h4"/></svg>"##;
const ICON_CAPTURA: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="7" width="15" height="10" rx="2"/><path d="M17 10h3a2 2 0 0 1 2 2v0a2 2 0 0 1-2 2h-3"/><path d="M6 11h5"/><path d="M6 14h3"/></svg>"##;
const ICON_STAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z"/></svg>"##;
const ICON_ARROW_UP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12 7-7 7 7"/><path d="M12 19V5"/></svg>"##;
const ICON_ARROW_DOWN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5v14"/><path d="m19 12-7 7-7-7"/></svg>"##;
const ICON_LOCK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>"##;
const ICON_GAMEPAD: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="6" x2="10" y1="12" y2="12"/><line x1="8" x2="8" y1="10" y2="14"/><line x1="15" x2="15.01" y1="13" y2="13"/><line x1="18" x2="18.01" y1="11" y2="11"/><rect width="20" height="12" x="2" y="6" rx="2"/></svg>"##;
const ICON_DELETE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 5a2 2 0 0 0-1.344.519l-6.328 5.74a1 1 0 0 0 0 1.481l6.328 5.741A2 2 0 0 0 10 19h10a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2z"/><path d="m12 9 6 6"/><path d="m18 9-6 6"/></svg>"##;
const ICON_PLUS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"##;
const ICON_USERS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/></svg>"##;
const ICON_BIG_PICTURE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="14" x="2" y="3" rx="2"/><path d="M8 21h8"/><path d="M12 17v4"/></svg>"##;
const ICON_HOME: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 9l9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg>"##;
const ICON_CONSOLE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="6" x2="10" y1="11" y2="11"/><line x1="8" x2="8" y1="9" y2="13"/><line x1="15" x2="15.01" y1="12" y2="12"/><line x1="18" x2="18.01" y1="10" y2="10"/><path d="M17.32 5H6.68a4 4 0 0 0-3.978 3.59c-.006.052-.01.101-.017.152C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258-.007-.05-.011-.1-.017-.151A4 4 0 0 0 17.32 5z"/></svg>"##;
const ICON_SETTINGS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>"##;
const ICON_INFO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>"##;
const ICON_POWER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18.36 6.64a9 9 0 1 1-12.73 0"/><line x1="12" x2="12" y1="2" y2="12"/></svg>"##;
const ICON_PLAY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="5 3 19 12 5 21 5 3"/></svg>"##;
const ICON_CLOSE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"##;
const ICON_CHEVRON_DOWN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"##;
const ICON_CHECK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"##;
const ICON_SEARCH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"##;
const ICON_GLOBE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/><path d="M2 12h20"/></svg>"##;
const ICON_EDIT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 3a2.85 2.83 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z"/></svg>"##;
const ICON_TRASH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>"##;
const ICON_PULSE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="22 12 18 12 15 21 9 3 6 12 2 12"/></svg>"##;
const ICON_LINK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>"##;
const ICON_USER_PLUS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><line x1="19" x2="19" y1="8" y2="14"/><line x1="22" x2="16" y1="11" y2="11"/></svg>"##;
const ICON_NETWORK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="16" y="16" width="6" height="6" rx="1"/><rect x="2" y="16" width="6" height="6" rx="1"/><rect x="9" y="2" width="6" height="6" rx="1"/><path d="M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3"/><line x1="12" x2="12" y1="8" y2="12"/></svg>"##;
const ICON_MAP_PIN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 10c0 6-8 12-8 12s-8-6-8-12a8 8 0 0 1 16 0Z"/><circle cx="12" cy="10" r="3"/></svg>"##;
const ICON_CLOCK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/></svg>"##;
const ICON_LIGHTBULB: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5"/><path d="M9 18h6"/><path d="M10 22h4"/></svg>"##;
const ICON_CHEVRON_RIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"##;
const ICON_MORE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/></svg>"##;
// Extra: consolas genéricas. Vertical con alas (PS5), plana en capas (PS4), caja con rejilla
// (Xbox One) y torre (Xbox Series). Extra: la de tapa curva con ranura al frente (PS3).
const ICON_CONSOLA_CURVA: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 18v-6c3-3.2 6.6-4.6 10-4.6s7 1.4 10 4.6v6z"/><path d="M6 14.5h12"/></svg>"##;
const ICON_CONSOLA_VERTICAL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3h4a2 2 0 0 1 2 2v14H8V5a2 2 0 0 1 2-2z"/><path d="M8 6.5C6 7.5 5.5 10 5.5 13s.8 5 2.5 6"/><path d="M16 6.5c2 1 2.5 3.5 2.5 6.5s-.8 5-2.5 6"/><path d="M7 22h10"/></svg>"##;
const ICON_CONSOLA_PLANA: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 7h14l3 4H2z"/><path d="M2 11h20l-1.5 6h-17z"/><path d="M8 9h8"/></svg>"##;
const ICON_CONSOLA_CAJA: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 6h14l3 4H2z"/><rect x="2" y="10" width="20" height="9" rx="1.5"/><path d="M5 13h7"/><path d="M5 16h7"/><path d="M18 14.5h.01"/></svg>"##;
const ICON_CONSOLA_TORRE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 6l3-3h8l-3 3"/><rect x="7" y="6" width="8" height="16" rx="1"/><path d="M15 6l3-3v16l-3 3"/><path d="M9.5 9h.01"/></svg>"##;
const ICON_FOLDER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"##;

// Extra: íconos del menú rápido del stream (Lucide, ISC, mismo trazo que los de arriba).
const ICON_POINTER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 9 5 12 1.8-5.2L21 14Z"/><path d="M7.2 2.2 8 5.1"/><path d="m5.1 8-2.9-.8"/><path d="M14 4.1 12 6"/><path d="m6 12-1.9 2"/></svg>"##;
const ICON_MIC: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/></svg>"##;
const ICON_MIC_OFF: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="2" x2="22" y1="2" y2="22"/><path d="M18.89 13.23A7.12 7.12 0 0 0 19 12v-2"/><path d="M5 10v2a7 7 0 0 0 12 5"/><path d="M15 9.34V5a3 3 0 0 0-5.68-1.33"/><path d="M9 9v3a3 3 0 0 0 5.12 2.12"/><line x1="12" x2="12" y1="19" y2="22"/></svg>"##;
const ICON_RATIO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="12" height="20" x="6" y="2" rx="2"/><rect width="20" height="12" x="2" y="6" rx="2"/></svg>"##;
const ICON_MAXIMIZE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3H5a2 2 0 0 0-2 2v3"/><path d="M21 8V5a2 2 0 0 0-2-2h-3"/><path d="M3 16v3a2 2 0 0 0 2 2h3"/><path d="M16 21h3a2 2 0 0 0 2-2v-3"/></svg>"##;
const ICON_CHART: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3v16a2 2 0 0 0 2 2h16"/><path d="M18 17V9"/><path d="M13 17V5"/><path d="M8 17v-3"/></svg>"##;
const ICON_REFRESH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/></svg>"##;
const ICON_LAYERS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z"/><path d="m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65"/><path d="m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65"/></svg>"##;
const ICON_SPARKLES: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/><path d="M4 17v2"/><path d="M5 18H3"/></svg>"##;
const ICON_SUN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/></svg>"##;
const ICON_SCISSORS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="6" r="3"/><path d="M8.12 8.12 12 12"/><path d="M20 4 8.12 15.88"/><circle cx="6" cy="18" r="3"/><path d="M14.8 14.8 20 20"/></svg>"##;
const ICON_RECORD: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="4" fill="#000"/></svg>"##;
const ICON_RADIO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.9 19.1C1 15.2 1 8.8 4.9 4.9"/><path d="M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5"/><circle cx="12" cy="12" r="2"/><path d="M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5"/><path d="M19.1 4.9C23 8.8 23 15.1 19.1 19"/></svg>"##;
const ICON_EYE_OFF: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49"/><path d="M14.084 14.158a3 3 0 0 1-4.242-4.242"/><path d="M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143"/><path d="m2 2 20 20"/></svg>"##;
const ICON_MOON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>"##;
const ICON_LOG_OUT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" x2="9" y1="12" y2="12"/></svg>"##;

/// Alle Icons: Pfad → SVG-Quelltext.
pub static ICONS: &[(&str, &str)] = &[
    (paths::HOME, ICON_HOME),
    (paths::CONSOLE, ICON_CONSOLE),
    (paths::SETTINGS, ICON_SETTINGS),
    (paths::INFO, ICON_INFO),
    (paths::POWER, ICON_POWER),
    (paths::PLAY, ICON_PLAY),
    (paths::CLOSE, ICON_CLOSE),
    (paths::CHEVRON_DOWN, ICON_CHEVRON_DOWN),
    (paths::CHECK, ICON_CHECK),
    (paths::SEARCH, ICON_SEARCH),
    (paths::GLOBE, ICON_GLOBE),
    (paths::EDIT, ICON_EDIT),
    (paths::TRASH, ICON_TRASH),
    (paths::PULSE, ICON_PULSE),
    (paths::LINK, ICON_LINK),
    (paths::USER_PLUS, ICON_USER_PLUS),
    (paths::NETWORK, ICON_NETWORK),
    (paths::MAP_PIN, ICON_MAP_PIN),
    (paths::CLOCK, ICON_CLOCK),
    (paths::LIGHTBULB, ICON_LIGHTBULB),
    (paths::CHEVRON_RIGHT, ICON_CHEVRON_RIGHT),
    (paths::MORE, ICON_MORE),
    (paths::FOLDER, ICON_FOLDER),
    // Extra: menú rápido del stream.
    (paths::POINTER, ICON_POINTER),
    (paths::MIC, ICON_MIC),
    (paths::MIC_OFF, ICON_MIC_OFF),
    (paths::RATIO, ICON_RATIO),
    (paths::MAXIMIZE, ICON_MAXIMIZE),
    (paths::CHART, ICON_CHART),
    (paths::REFRESH, ICON_REFRESH),
    (paths::LAYERS, ICON_LAYERS),
    (paths::SPARKLES, ICON_SPARKLES),
    (paths::SUN, ICON_SUN),
    (paths::SCISSORS, ICON_SCISSORS),
    (paths::RECORD, ICON_RECORD),
    (paths::RADIO, ICON_RADIO),
    (paths::EYE_OFF, ICON_EYE_OFF),
    (paths::MOON, ICON_MOON),
    (paths::LOG_OUT, ICON_LOG_OUT),
    (paths::CONSOLA_VERTICAL, ICON_CONSOLA_VERTICAL),
    (paths::CONSOLA_PLANA, ICON_CONSOLA_PLANA),
    (paths::CONSOLA_CURVA, ICON_CONSOLA_CURVA),
    (paths::CONSOLA_CAJA, ICON_CONSOLA_CAJA),
    (paths::CONSOLA_TORRE, ICON_CONSOLA_TORRE),
    (paths::CHEVRON_UP, ICON_CHEVRON_UP),
    (paths::FILM, ICON_FILM),
    (paths::CAPTURA, ICON_CAPTURA),
    (paths::STAR, ICON_STAR),
    (paths::ARROW_UP, ICON_ARROW_UP),
    (paths::ARROW_DOWN, ICON_ARROW_DOWN),
    (paths::LOCK, ICON_LOCK),
    (paths::GAMEPAD, ICON_GAMEPAD),
    (paths::DELETE, ICON_DELETE),
    (paths::PLUS, ICON_PLUS),
    (paths::USERS, ICON_USERS),
    (paths::MAXIMIZE_BP, ICON_BIG_PICTURE),
];

/// Eingebettete Raster-Bilder (Prototyp-Assets): Pfad → PNG-Bytes.
pub mod image_paths {
    pub const BG_SWOOSH: &str = "images/bg-swoosh.png";
    // Extra: el ajolote (antes ps5.png y cabeza.png) ahora es SVG según el tema: `crate::mascota`.
    // Extra: fondos de Inicio (ver `crate::fondos`).
    // Extra: the gallery's previews (the full pictures are downloaded, see `crate::galeria`).
    pub const GALERIA_NEBULOSA: &str = "images/galeria/nebulosa.jpg";
    pub const GALERIA_GALAXIAS: &str = "images/galeria/galaxias.jpg";
    pub const GALERIA_VIA_LACTEA: &str = "images/galeria/via_lactea.jpg";
    pub const GALERIA_ECLIPSE: &str = "images/galeria/eclipse.jpg";
    pub const GALERIA_COMETA: &str = "images/galeria/cometa.jpg";
    pub const GALERIA_AURORA: &str = "images/galeria/aurora.jpg";
    pub const GALERIA_AURORA_VIOLETA: &str = "images/galeria/aurora_violeta.jpg";
    pub const GALERIA_CIUDAD: &str = "images/galeria/ciudad.jpg";
    pub const GALERIA_REFLEJOS: &str = "images/galeria/reflejos.jpg";
    pub const GALERIA_ATARDECER: &str = "images/galeria/atardecer.jpg";
    pub const GALERIA_CUMBRE: &str = "images/galeria/cumbre.jpg";
    pub const GALERIA_CASCADA: &str = "images/galeria/cascada.jpg";
    pub const GALERIA_PANTANO: &str = "images/galeria/pantano.jpg";
    pub const GALERIA_OLAS: &str = "images/galeria/olas.jpg";
    pub const GALERIA_MONTANAS: &str = "images/galeria/montanas.jpg";
    pub const GALERIA_VOLCANES: &str = "images/galeria/volcanes.jpg";
    pub const GALERIA_DESIERTO: &str = "images/galeria/desierto.jpg";
    pub const GALERIA_CANON: &str = "images/galeria/canon.jpg";
    pub const GALERIA_XOCHIMILCO: &str = "images/galeria/xochimilco.jpg";
    pub const GALERIA_AJOLOTE: &str = "images/galeria/ajolote.jpg";
    pub const GALERIA_TROUVILLE: &str = "images/galeria/trouville.jpg";
}

static IMAGE_BG_SWOOSH: &[u8] = include_bytes!("../assets/bg-swoosh.png");

/// Alle Raster-Bilder: Pfad → PNG-Bytes.
pub static IMAGES: &[(&str, &[u8])] = &[
    (image_paths::BG_SWOOSH, IMAGE_BG_SWOOSH),
    (image_paths::GALERIA_NEBULOSA, include_bytes!("../assets/galeria/nebulosa.jpg")),
    (image_paths::GALERIA_GALAXIAS, include_bytes!("../assets/galeria/galaxias.jpg")),
    (image_paths::GALERIA_VIA_LACTEA, include_bytes!("../assets/galeria/via_lactea.jpg")),
    (image_paths::GALERIA_ECLIPSE, include_bytes!("../assets/galeria/eclipse.jpg")),
    (image_paths::GALERIA_COMETA, include_bytes!("../assets/galeria/cometa.jpg")),
    (image_paths::GALERIA_AURORA, include_bytes!("../assets/galeria/aurora.jpg")),
    (image_paths::GALERIA_AURORA_VIOLETA, include_bytes!("../assets/galeria/aurora_violeta.jpg")),
    (image_paths::GALERIA_CIUDAD, include_bytes!("../assets/galeria/ciudad.jpg")),
    (image_paths::GALERIA_REFLEJOS, include_bytes!("../assets/galeria/reflejos.jpg")),
    (image_paths::GALERIA_ATARDECER, include_bytes!("../assets/galeria/atardecer.jpg")),
    (image_paths::GALERIA_CUMBRE, include_bytes!("../assets/galeria/cumbre.jpg")),
    (image_paths::GALERIA_CASCADA, include_bytes!("../assets/galeria/cascada.jpg")),
    (image_paths::GALERIA_PANTANO, include_bytes!("../assets/galeria/pantano.jpg")),
    (image_paths::GALERIA_OLAS, include_bytes!("../assets/galeria/olas.jpg")),
    (image_paths::GALERIA_MONTANAS, include_bytes!("../assets/galeria/montanas.jpg")),
    (image_paths::GALERIA_VOLCANES, include_bytes!("../assets/galeria/volcanes.jpg")),
    (image_paths::GALERIA_DESIERTO, include_bytes!("../assets/galeria/desierto.jpg")),
    (image_paths::GALERIA_CANON, include_bytes!("../assets/galeria/canon.jpg")),
    (image_paths::GALERIA_XOCHIMILCO, include_bytes!("../assets/galeria/xochimilco.jpg")),
    (image_paths::GALERIA_AJOLOTE, include_bytes!("../assets/galeria/ajolote.jpg")),
    (image_paths::GALERIA_TROUVILLE, include_bytes!("../assets/galeria/trouville.jpg")),
];

/// gpui-`AssetSource`, die nur die eingebetteten Icons kennt.
/// Extra: también arma los SVG de varios colores según el tema (`mascota/…` y `consolas/…`).
pub struct IconAssets;

impl gpui::AssetSource for IconAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, src)) = ICONS.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(src.as_bytes())));
        }
        if let Some((_, bytes)) = IMAGES.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        if let Some(svg) = crate::mascota::cargar(path).or_else(|| crate::consola::cargar(path)) {
            return Ok(Some(Cow::Owned(svg)));
        }
        // Extra: el dibujo del mando de «Configurar controles…».
        if let Some(svg) = crate::pages::settings::asignacion::cargar_svg(path) {
            return Ok(Some(Cow::Owned(svg)));
        }
        Ok(None)
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| gpui::SharedString::from(*p))
            .collect())
    }
}

/// Ein SVG-Icon mit Größe und Farbe (Textfarbe wird zur Tinte).
pub fn icon(path: &'static str, size_px: f32, color: gpui::Hsla) -> Svg {
    svg()
        .path(path)
        .w(gpui::px(size_px))
        .h(gpui::px(size_px))
        .flex_shrink_0()
        .text_color(color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AssetSource as _;

    #[test]
    fn alle_icons_sind_gueltige_eintraege() {
        assert!(!ICONS.is_empty());
        for (path, src) in ICONS {
            assert!(path.starts_with("icons/") && path.ends_with(".svg"), "{path}");
            assert!(src.contains("<svg"), "{path}: kein SVG-Markup");
            assert!(src.contains("viewBox"), "{path}: kein viewBox");
        }
        // Duplikate?
        let mut seen = std::collections::HashSet::new();
        for (path, _) in ICONS {
            assert!(seen.insert(*path), "Duplikat: {path}");
        }
    }

    #[test]
    fn asset_source_laedt_icons_und_unbekannte_leer() {
        let assets = IconAssets;
        let home = assets.load(paths::HOME).unwrap().expect("home.svg muss existieren");
        assert!(home.starts_with(b"<svg"));
        assert!(assets.load("icons/gibt-es-nicht.svg").unwrap().is_none());
        // Extra: los SVG según el tema también salen de aquí.
        let ajolote = assets.load("mascota/cabeza/vice/rosa/64x40.svg").unwrap().expect("ajolote");
        assert!(ajolote.starts_with(b"<svg"));
        let consola = assets.load("consolas/ps4/grafito/78x112.svg").unwrap().expect("consola");
        assert!(consola.starts_with(b"<svg"));
        assert!(assets.load("mascota/cabeza/vice/rosa/64x40.png").unwrap().is_none());
        let listed = assets.list("icons/").unwrap();
        assert_eq!(listed.len(), ICONS.len());
    }
}
