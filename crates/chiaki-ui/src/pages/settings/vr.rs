// SPDX-License-Identifier: AGPL-3.0-only
//! Extra: «Pantalla grande en VR» en Ajustes › Imagen (ver docs/VR.md). En una compilación sin
//! OpenXR (Linux, o sin el feature) la sección no aparece. Sin runtime de OpenXR no se puede
//! encender, y la sección dice qué falta.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use chiaki_i18n::t;
use chiaki_settings::settings::{Settings, VR_METROS};
use chiaki_vr::{Deteccion, Estado};

use super::{info_row, slider_row_campo, toggle_row_with, Section};

const TAGS: &str = "vr openxr headset steamvr psvr2 ps vr2 quest steam frame virtual reality big screen                     visor realidad virtual pantalla grande cine";

/// El runtime de OpenXR elegido (se vuelve a mirar cada 3 s, no en cada cuadro).
fn deteccion() -> Deteccion {
    static CACHE: Mutex<Option<(Instant, Deteccion)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cuando, d)) = &*c {
        if cuando.elapsed() < Duration::from_secs(3) {
            return d.clone();
        }
    }
    let d = chiaki_vr::runtime::detectar();
    *c = Some((Instant::now(), d.clone()));
    d
}

pub(super) fn seccion(s: &Settings) -> Option<Section> {
    chiaki_vr::DISPONIBLE.then(|| seccion_con(s, &deteccion(), &chiaki_vr::estado()))
}

pub(super) fn seccion_con(s: &Settings, d: &Deteccion, estado: &Estado) -> Section {
    let encendido = s.vr_pantalla_grande();
    let listo = matches!(d, Deteccion::Listo(_));
    let mut sec = Section::new(t!("vr.seccion"));
    // Sin runtime no se puede encender (sí apagar, si quedó encendido).
    sec.push(toggle_row_with(
        "video-vr",
        t!("vr.activar"),
        Some(t!("vr.activar_desc")),
        TAGS,
        listo || encendido,
        encendido,
        |v, s| s.set_vr_pantalla_grande(v),
    ));
    let runtime = match d {
        Deteccion::Listo(r) => t!("vr.listo", nombre = r.nombre),
        Deteccion::SinRuntime => t!("vr.sin_runtime").to_owned(),
        Deteccion::Roto(_) => t!("vr.roto").to_owned(),
    };
    sec.push(info_row(&runtime, TAGS));
    if encendido && s.video_output() == "cpu" {
        // El visor recibe el cuadro del sink de GPU (chiaki-render).
        sec.push(info_row(t!("stream.menu.needs_gpu"), TAGS));
    }
    if encendido {
        let como_va = match estado {
            Estado::Apagado => None,
            Estado::Esperando => Some(t!("vr.esperando")),
            Estado::Mostrando => Some(t!("vr.mostrando")),
            Estado::Error(_) => Some(t!("vr.error")),
        };
        if let Some(texto) = como_va {
            sec.push(info_row(texto, TAGS));
        }
    }
    let panel = chiaki_vr::Panel::nuevo(s.vr_ancho() as f32, s.vr_distancia() as f32);
    let pulgadas = format!("{:.0}", panel.pulgadas(16, 9));
    sec.push(slider_row_campo(
        "video-vr-width",
        t!("vr.ancho"),
        Some(&t!("vr.ancho_desc", pulgadas = pulgadas)),
        TAGS,
        encendido,
        s.vr_ancho(),
        (VR_METROS.0, VR_METROS.1, 0.1),
        "m",
        |v, s| s.set_vr_ancho(v),
    ));
    sec.push(slider_row_campo(
        "video-vr-distance",
        t!("vr.distancia"),
        None,
        TAGS,
        encendido,
        s.vr_distancia(),
        (VR_METROS.0, VR_METROS.1, 0.1),
        "m",
        |v, s| s.set_vr_distancia(v),
    ));
    sec
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Si se ve cada fila.
    fn filas(sec: &Section) -> Vec<bool> {
        sec.rows.iter().map(|r| r.visible).collect()
    }

    #[test]
    fn sin_runtime_no_se_enciende_y_dice_que_falta() {
        let base = std::env::temp_dir().join(format!("axolot-ui-vr-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let mut s = Settings::open_at(chiaki_settings::settings::SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.default.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base: base.clone(),
        })
        .unwrap();
        let listo = Deteccion::Listo(chiaki_vr::Runtime {
            nombre: "SteamVR".into(),
            manifiesto: "steamxr.json".into(),
            biblioteca: "vrclient.dll".into(),
        });
        // Interruptor, el runtime y los dos deslizadores (ancho y distancia).
        let sec = seccion_con(&s, &Deteccion::SinRuntime, &Estado::Apagado);
        assert_eq!(filas(&sec), [false, true, false, false]);
        let sec = seccion_con(&s, &Deteccion::Roto("x".into()), &Estado::Apagado);
        assert_eq!(filas(&sec), [false, true, false, false]);
        let sec = seccion_con(&s, &listo, &Estado::Apagado);
        assert_eq!(filas(&sec), [true, true, false, false]);
        // Encendido: se ven los deslizadores y, si no anda, cómo va.
        s.set_vr_pantalla_grande(true);
        let sec = seccion_con(&s, &listo, &Estado::Apagado);
        assert_eq!(filas(&sec), [true, true, true, true]);
        let sec = seccion_con(&s, &listo, &Estado::Error("x".into()));
        assert_eq!(filas(&sec), [true, true, true, true, true]);
        // Si el runtime desaparece con el modo encendido, todavía se puede apagar.
        let sec = seccion_con(&s, &Deteccion::SinRuntime, &Estado::Apagado);
        assert!(filas(&sec)[0]);
        // Con la salida de video por CPU, avisa que hace falta la GPU.
        s.set_video_output("cpu");
        let sec = seccion_con(&s, &listo, &Estado::Apagado);
        assert_eq!(filas(&sec), [true, true, true, true, true]);
        drop(s);
        let _ = std::fs::remove_dir_all(&base);
    }
}
