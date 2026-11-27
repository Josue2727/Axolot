// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Resumen de calidad de cada sesión: duración, bitrate medio, frames perdidos y cortes de
//! audio, con un consejo si algo fue mal. Se muestra al terminar y se guarda en
//! `data\calidad.jsonl` para ver la tendencia.

use std::time::Duration;

use chiaki_i18n::t;

/// Contadores de la sesión (de la telemetría del stream).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Contadores {
    pub bytes: u64,
    pub frames: u64,
    pub perdidos: u64,
    pub cortes_audio: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resumen {
    pub duracion: Duration,
    pub mbps: f64,
    /// % de frames perdidos sobre los recibidos + perdidos.
    pub perdida: f64,
    pub c: Contadores,
}

/// Por debajo de esto no se resume (conexiones fallidas, pruebas).
pub const MINIMO: Duration = Duration::from_secs(30);

pub fn resumir(c: Contadores, duracion: Duration) -> Option<Resumen> {
    if duracion < MINIMO || c.frames == 0 {
        return None;
    }
    let s = duracion.as_secs_f64();
    let total = (c.frames + c.perdidos) as f64;
    Some(Resumen {
        duracion,
        mbps: c.bytes as f64 * 8.0 / s / 1e6,
        perdida: c.perdidos as f64 * 100.0 / total,
        c,
    })
}

impl Resumen {
    /// ¿Hubo problemas visibles?
    pub fn con_problemas(&self) -> bool {
        self.perdida >= 0.5 || self.c.cortes_audio >= 20
    }

    pub fn texto(&self) -> String {
        let min = self.duracion.as_secs() / 60;
        let dur = if min >= 1 {
            format!("{min} min")
        } else {
            format!("{} s", self.duracion.as_secs())
        };
        let perdidos = if self.c.perdidos == 0 {
            t!("plus.quality.no_lost_frames").to_owned()
        } else {
            t!(
                "plus.quality.lost_frames",
                n = self.c.perdidos,
                pct = format!("{:.2}", self.perdida)
            )
        };
        let audio = match self.c.cortes_audio {
            0 => String::new(),
            n => format!(" · {}", t!("plus.quality.audio_dropouts", n = n)),
        };
        t!(
            "plus.quality.summary",
            duration = dur,
            mbps = format!("{:.0}", self.mbps),
            lost = perdidos,
            audio = audio
        )
    }

    /// Consejo si la calidad no fue buena.
    pub fn consejo(&self) -> Option<&'static str> {
        if self.perdida >= 2.0 {
            Some(t!("plus.quality.tip_heavy_loss"))
        } else if self.perdida >= 0.5 {
            Some(t!("plus.quality.tip_some_loss"))
        } else if self.c.cortes_audio >= 20 {
            Some(t!("plus.quality.tip_audio"))
        } else {
            None
        }
    }

    /// Línea JSON para `calidad.jsonl`.
    pub fn json(&self, fecha_unix: u64) -> String {
        serde_json::json!({
            "fecha": fecha_unix,
            "segundos": self.duracion.as_secs(),
            "mbps": (self.mbps * 10.0).round() / 10.0,
            "frames": self.c.frames,
            "perdidos": self.c.perdidos,
            "perdida_pct": (self.perdida * 100.0).round() / 100.0,
            "cortes_audio": self.c.cortes_audio,
        })
        .to_string()
    }
}

/// Añade la sesión al historial.
pub fn guardar(r: &Resumen) {
    use std::io::Write;
    let ahora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let ruta = crate::carpeta_datos().join("calidad.jsonl");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ruta)
    {
        let _ = writeln!(f, "{}", r.json(ahora));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_una_sesion_limpia() {
        chiaki_i18n::usar("es-419");
        let c = Contadores {
            bytes: 12_500_000 * 600, // 100 Mbps durante 10 min
            frames: 36_000,
            perdidos: 0,
            cortes_audio: 0,
        };
        let r = resumir(c, Duration::from_secs(600)).unwrap();
        assert!((r.mbps - 100.0).abs() < 0.01);
        assert_eq!(
            r.texto(),
            "Sesión de 10 min · 100 Mbps en promedio · sin cuadros perdidos"
        );
        assert!(!r.con_problemas() && r.consejo().is_none());
        assert!(r.json(1).contains("\"mbps\":100.0"));
    }

    #[test]
    fn avisa_si_hubo_perdidas() {
        chiaki_i18n::usar("es-419");
        let c = Contadores {
            bytes: 1,
            frames: 9_700,
            perdidos: 300,
            cortes_audio: 3,
        };
        let r = resumir(c, Duration::from_secs(200)).unwrap();
        assert!((r.perdida - 3.0).abs() < 1e-9);
        assert!(r.con_problemas());
        assert!(r.consejo().unwrap().starts_with("Muchas pérdidas"));
        assert!(r
            .texto()
            .ends_with("300 cuadros perdidos (3.00 %) · 3 cortes de audio"));
    }

    #[test]
    fn ignora_sesiones_cortas_o_vacias() {
        let c = Contadores {
            frames: 100,
            ..Default::default()
        };
        assert!(resumir(c, Duration::from_secs(10)).is_none());
        assert!(resumir(Contadores::default(), Duration::from_secs(100)).is_none());
    }
}
