//! Extra (plus): estadísticas de red de la sesión, para el log (en inglés).
//!
//! Junta lo que cuentan la cola de video de Takion ([`crate::colavideo`]), el receptor de
//! video ([`crate::videoreceiver`]) y Takion. `StreamConnection` escribe una línea cada 10 s
//! («Network (last 10 s): ...») y otra al cerrar («Network summary for this session ...»):
//! sirven para comparar antes y después jugando de verdad. No llevan direcciones ni nada
//! personal.

use crate::colavideo::EstadisticasVideo;
use crate::videoreceiver::EstadisticasReceptor;

/// Foto de los contadores de la sesión (o la diferencia entre dos fotos).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct EstadisticasRed {
    pub video: EstadisticasVideo,
    pub receptor: EstadisticasReceptor,
    pub paquetes_audio: u64,
    /// Mensajes de control que Takion volvió a mandar porque la consola no los confirmó.
    pub reenvios: u64,
    /// La pérdida que se le informa a la consola (0..1), la última medida.
    pub perdida_informada: f64,
}

impl EstadisticasRed {
    /// Lo que pasó desde `antes`. El jitter y la pérdida informada son los de ahora.
    pub fn desde(&self, antes: &EstadisticasRed) -> EstadisticasRed {
        let (v, a) = (&self.video, &antes.video);
        let (r, b) = (&self.receptor, &antes.receptor);
        EstadisticasRed {
            video: EstadisticasVideo {
                paquetes: v.paquetes.saturating_sub(a.paquetes),
                tardios: v.tardios.saturating_sub(a.tardios),
                duplicados: v.duplicados.saturating_sub(a.duplicados),
                desordenados: v.desordenados.saturating_sub(a.desordenados),
                esperas: v.esperas.saturating_sub(a.esperas),
                esperas_vencidas: v.esperas_vencidas.saturating_sub(a.esperas_vencidas),
                cuadros_sin_paquetes: v.cuadros_sin_paquetes.saturating_sub(a.cuadros_sin_paquetes),
                jitter_us: v.jitter_us,
            },
            receptor: EstadisticasReceptor {
                cuadros: r.cuadros.saturating_sub(b.cuadros),
                cuadros_fec: r.cuadros_fec.saturating_sub(b.cuadros_fec),
                cuadros_perdidos: r.cuadros_perdidos.saturating_sub(b.cuadros_perdidos),
                esperando_clave: r.esperando_clave.saturating_sub(b.esperando_clave),
                unidades: r.unidades.saturating_sub(b.unidades),
                unidades_perdidas: r.unidades_perdidas.saturating_sub(b.unidades_perdidas),
                pedidos_clave: r.pedidos_clave.saturating_sub(b.pedidos_clave),
                avisos_danados: r.avisos_danados.saturating_sub(b.avisos_danados),
            },
            paquetes_audio: self.paquetes_audio.saturating_sub(antes.paquetes_audio),
            reenvios: self.reenvios.saturating_sub(antes.reenvios),
            perdida_informada: self.perdida_informada,
        }
    }

    /// La línea del log (en inglés).
    pub fn linea(&self) -> String {
        let (v, r) = (&self.video, &self.receptor);
        let perdida = if r.unidades > 0 {
            r.unidades_perdidas as f64 * 100.0 / r.unidades as f64
        } else {
            0.0
        };
        format!(
            "video packets {} (lost {} = {perdida:.2}%, late {}, duplicate {}, reordered {}), audio packets {}; \
             frames shown {}, rebuilt with FEC {}, lost {} (skipped until a keyframe {}, with no packets {}); \
             waits for late packets {} (gave up {}); frame jitter {:.1} ms; \
             keyframe requests {}, damaged-frame reports {}; control resends {}; loss reported to the console {:.1}%",
            v.paquetes,
            r.unidades_perdidas,
            v.tardios,
            v.duplicados,
            v.desordenados,
            self.paquetes_audio,
            r.cuadros,
            r.cuadros_fec,
            r.cuadros_perdidos,
            r.esperando_clave,
            v.cuadros_sin_paquetes,
            v.esperas,
            v.esperas_vencidas,
            v.jitter_us as f64 / 1000.0,
            r.pedidos_clave,
            r.avisos_danados,
            self.reenvios,
            self.perdida_informada * 100.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diferencia_y_linea() {
        let antes = EstadisticasRed {
            video: EstadisticasVideo { paquetes: 100, esperas: 1, jitter_us: 300, ..Default::default() },
            receptor: EstadisticasReceptor { cuadros: 10, unidades: 100, ..Default::default() },
            paquetes_audio: 50,
            ..Default::default()
        };
        let ahora = EstadisticasRed {
            video: EstadisticasVideo { paquetes: 1100, esperas: 3, tardios: 2, jitter_us: 800, ..Default::default() },
            receptor: EstadisticasReceptor {
                cuadros: 70,
                cuadros_fec: 5,
                unidades: 1100,
                unidades_perdidas: 5,
                ..Default::default()
            },
            paquetes_audio: 150,
            reenvios: 1,
            perdida_informada: 0.004,
        };
        let d = ahora.desde(&antes);
        assert_eq!((d.video.paquetes, d.video.esperas, d.video.jitter_us), (1000, 2, 800));
        assert_eq!((d.receptor.cuadros, d.receptor.unidades), (60, 1000));
        let l = d.linea();
        assert!(l.starts_with("video packets 1000 (lost 5 = 0.50%, late 2,"), "{l}");
        assert!(l.contains("audio packets 100;"), "{l}");
        assert!(l.contains("frames shown 60, rebuilt with FEC 5"), "{l}");
        assert!(l.contains("waits for late packets 2 (gave up 0)"), "{l}");
        assert!(l.contains("frame jitter 0.8 ms"), "{l}");
        assert!(l.ends_with("control resends 1; loss reported to the console 0.4%"), "{l}");
        // Sin datos no divide por cero.
        assert!(EstadisticasRed::default().linea().contains("lost 0 = 0.00%"));
    }
}
