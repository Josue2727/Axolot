//! Extra: batería de los mandos en Axolot (ver `chiaki_input::bateria`): el texto para
//! Ajustes y el aviso de batería baja (una vez por mando hasta que se carga).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use chiaki_i18n::t;
use chiaki_input::bateria::{self, Avisos, Bateria, Carga};
use gpui::Context;

use crate::app::AppShell;
use crate::components::{ToastData, ToastKind};

/// Cada cuánto se mira si algún mando quedó con poca batería.
const CADA: Duration = Duration::from_secs(10);

static ESTADO: Mutex<Option<(Instant, Avisos)>> = Mutex::new(None);

/// «DualSense 80 %», «DualSense 40 % (cargando)», «Xbox (con cable)».
pub fn texto(b: &Bateria) -> String {
    let extra = match b.carga {
        Carga::Cargando => Some(t!("settings.extras.battery_charging")),
        Carga::Llena => Some(t!("settings.extras.battery_full")),
        Carga::SinBateria => Some(t!("settings.extras.battery_wired")),
        Carga::Descargando | Carga::Desconocida => None,
    };
    let mut s = b.nombre.clone();
    if let Some(p) = b.porcentaje {
        s.push(' ');
        s.push_str(&t!("settings.extras.percent_value", n = p));
    }
    if let Some(e) = extra {
        s.push_str(&format!(" ({e})"));
    }
    s
}

/// Todos los mandos conectados, o `None` si no hay ninguno con dato de batería.
pub fn lista() -> Option<String> {
    let todas = bateria::todas();
    if todas.is_empty() {
        return None;
    }
    Some(todas.iter().map(texto).collect::<Vec<_>>().join(" · "))
}

/// Se llama desde el bucle de eventos: avisa (si está encendido en Ajustes) cuando un mando
/// queda con la batería baja.
pub(crate) fn vigilar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let bajas = {
        let mut g = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
        let (ultima, avisos) = g.get_or_insert_with(|| (Instant::now(), Avisos::default()));
        if ultima.elapsed() < CADA {
            return;
        }
        *ultima = Instant::now();
        let activa = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .plus_bateria();
        // Apagado: igual se anotan, para no avisar de golpe al encenderlo.
        let bajas = avisos.nuevas_bajas();
        if !activa {
            return;
        }
        bajas
    };
    for b in bajas {
        tracing::info!("controllers: low battery on '{}'", b.nombre);
        shell.push_toast(
            ToastData::new(ToastKind::Warn, t!("settings.extras.battery_low_title"))
                .message(t!(
                    "settings.extras.battery_low_body",
                    name = b.nombre,
                    percent = b.porcentaje.unwrap_or(0)
                ))
                .timeout(Duration::from_secs(10)),
            cx,
        );
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn textos_de_bateria() {
        let b = Bateria {
            nombre: "DualSense".into(),
            porcentaje: Some(80),
            carga: Carga::Descargando,
        };
        assert_eq!(
            texto(&b),
            format!("DualSense {}", t!("settings.extras.percent_value", n = 80))
        );
        let c = Bateria {
            carga: Carga::Cargando,
            ..b.clone()
        };
        assert!(texto(&c).ends_with(&format!("({})", t!("settings.extras.battery_charging"))));
        let x = Bateria {
            nombre: "Xbox".into(),
            porcentaje: None,
            carga: Carga::SinBateria,
        };
        assert_eq!(
            texto(&x),
            format!("Xbox ({})", t!("settings.extras.battery_wired"))
        );
    }
}
