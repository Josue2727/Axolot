// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot.
//! Esperar un cuadro clave limpio después de un daño en el video.
//!
//! En H.264 cada cuadro P se arma sobre los anteriores: si se perdió uno (paquetes que no
//! llegaron) o el decodificador tuvo que tapar errores, los que siguen arrastran el daño
//! (manchas, bloques corridos) hasta el próximo cuadro clave, y la Xbox manda uno cada 20–30 s.
//! Lo mismo que hace Moonlight: se descartan esos cuadros (queda la última imagen buena), se pide
//! un cuadro clave y se vuelve a mostrar con él. Si no llega en [`ESPERA_MAXIMA`] se vuelve a
//! mostrar igual: mejor manchado que congelado.

use std::time::{Duration, Instant};

/// Lo más que se espera el cuadro clave con la imagen quieta.
pub const ESPERA_MAXIMA: Duration = Duration::from_millis(1500);

/// Qué hacer con un cuadro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paso {
    /// Mostrarlo (todo normal).
    Mostrar,
    /// Descartarlo y pedir un cuadro clave (los pedidos ya van espaciados donde se mandan).
    Descartar,
    /// Llegó el cuadro clave: se muestra y se termina la espera.
    Recuperado { espera: Duration, descartados: u32 },
    /// Pasó [`ESPERA_MAXIMA`] sin cuadro clave: se muestra y se termina la espera.
    SinClave { descartados: u32 },
}

#[derive(Debug, Default)]
pub struct EsperaClave {
    desde: Option<Instant>,
    descartados: u32,
}

impl EsperaClave {
    /// Hay un daño sin cuadro clave todavía.
    pub fn esperando(&self) -> bool {
        self.desde.is_some()
    }

    /// Un cuadro: `danado` si viene con el daño (o después de un hueco), `clave` si es un cuadro
    /// clave (desde él la imagen vuelve a estar limpia).
    pub fn cuadro(&mut self, danado: bool, clave: bool, ahora: Instant) -> Paso {
        let Some(desde) = self.desde else {
            if !danado {
                return Paso::Mostrar;
            }
            self.desde = Some(ahora);
            self.descartados = 1;
            return Paso::Descartar;
        };
        let espera = ahora.saturating_duration_since(desde);
        if clave && !danado {
            self.desde = None;
            return Paso::Recuperado {
                espera,
                descartados: self.descartados,
            };
        }
        if espera >= ESPERA_MAXIMA {
            self.desde = None;
            return Paso::SinClave {
                descartados: self.descartados,
            };
        }
        self.descartados += 1;
        Paso::Descartar
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUADRO: Duration = Duration::from_millis(16);

    #[test]
    fn sin_dano_se_muestra_todo() {
        let mut e = EsperaClave::default();
        let t = Instant::now();
        for i in 0..100 {
            assert_eq!(e.cuadro(false, i % 30 == 0, t + CUADRO * i), Paso::Mostrar);
        }
        assert!(!e.esperando());
    }

    #[test]
    fn tras_el_dano_espera_el_cuadro_clave() {
        let mut e = EsperaClave::default();
        let t = Instant::now();
        assert_eq!(e.cuadro(false, false, t), Paso::Mostrar);
        // El cuadro dañado y los que se arman sobre él no se muestran.
        assert_eq!(e.cuadro(true, false, t + CUADRO), Paso::Descartar);
        assert!(e.esperando());
        for i in 2..10 {
            assert_eq!(e.cuadro(false, false, t + CUADRO * i), Paso::Descartar);
        }
        // Un cuadro clave dañado tampoco sirve.
        assert_eq!(e.cuadro(true, true, t + CUADRO * 10), Paso::Descartar);
        // El limpio sí: se muestra y se cuenta lo que se ocultó.
        assert_eq!(
            e.cuadro(false, true, t + CUADRO * 11),
            Paso::Recuperado {
                espera: CUADRO * 10,
                descartados: 10
            }
        );
        assert!(!e.esperando());
        assert_eq!(e.cuadro(false, false, t + CUADRO * 12), Paso::Mostrar);
    }

    #[test]
    fn sin_cuadro_clave_vuelve_a_mostrar() {
        let mut e = EsperaClave::default();
        let t = Instant::now();
        assert_eq!(e.cuadro(true, false, t), Paso::Descartar);
        assert_eq!(e.cuadro(false, false, t + ESPERA_MAXIMA / 2), Paso::Descartar);
        assert_eq!(
            e.cuadro(false, false, t + ESPERA_MAXIMA),
            Paso::SinClave { descartados: 2 }
        );
        assert!(!e.esperando());
        assert_eq!(e.cuadro(false, false, t + ESPERA_MAXIMA + CUADRO), Paso::Mostrar);
        // Un daño nuevo vuelve a empezar la espera.
        assert_eq!(e.cuadro(true, false, t + ESPERA_MAXIMA * 2), Paso::Descartar);
        assert!(e.esperando());
    }
}
