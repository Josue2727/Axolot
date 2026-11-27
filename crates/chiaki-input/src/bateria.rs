//! Extra: batería de los mandos.
//!
//! El DualSense la manda en cada reporte de entrada (byte 52 del estado, como leen SDL y
//! hid-playstation); los demás (Xbox, 8BitDo…) la dan por SDL3 (`SDL_GetGamepadPowerInfo`).
//! Aquí queda lo último que se supo de cada mando, para mostrarlo y avisar cuando está baja.

use std::collections::BTreeMap;
use std::sync::Mutex;

/// Con este porcentaje o menos (y sin cargar) la batería está baja.
pub const BAJA: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carga {
    /// Funcionando con la batería.
    Descargando,
    Cargando,
    Llena,
    /// Con cable y sin batería (o sin dato de carga).
    SinBateria,
    Desconocida,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bateria {
    pub nombre: String,
    /// 0–100, si el mando lo dice.
    pub porcentaje: Option<u8>,
    pub carga: Carga,
}

impl Bateria {
    /// ¿Hay que avisar? Baja y sin cargar.
    pub fn baja(&self) -> bool {
        self.carga == Carga::Descargando && self.porcentaje.is_some_and(|p| p <= BAJA)
    }
}

static MANDOS: Mutex<BTreeMap<String, Bateria>> = Mutex::new(BTreeMap::new());

fn mandos() -> std::sync::MutexGuard<'static, BTreeMap<String, Bateria>> {
    MANDOS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Anota la batería de un mando (`clave` lo distingue de los demás).
pub fn anotar(clave: &str, b: Bateria) {
    let mut m = mandos();
    if m.get(clave) != Some(&b) {
        tracing::debug!(
            "controllers: battery of '{}': {:?} {:?}",
            b.nombre,
            b.porcentaje,
            b.carga
        );
        m.insert(clave.to_owned(), b);
    }
}

/// El mando se desconectó.
pub fn quitar(clave: &str) {
    mandos().remove(clave);
}

/// Lo último de cada mando conectado.
pub fn todas() -> Vec<Bateria> {
    mandos().values().cloned().collect()
}

/// Byte de estado del DualSense: nivel 0–10 abajo, carga arriba (0 batería, 1 cargando,
/// 2 llena).
pub fn de_dualsense(nombre: &str, estado: u8) -> Bateria {
    let nivel = estado & 0x0F;
    let carga = match estado >> 4 {
        0 => Carga::Descargando,
        1 => Carga::Cargando,
        2 => Carga::Llena,
        _ => Carga::Desconocida,
    };
    Bateria {
        nombre: nombre.to_owned(),
        porcentaje: Some((nivel * 10 + 5).min(100)),
        carga,
    }
}

/// Estado de SDL3 (`SDL_PowerState`) y porcentaje (−1 si no se sabe). `None` si SDL no
/// sabe nada (o falló).
pub fn de_sdl(nombre: &str, estado: i32, porcentaje: i32) -> Option<Bateria> {
    let carga = match estado {
        1 => Carga::Descargando,
        2 => Carga::SinBateria,
        3 => Carga::Cargando,
        4 => Carga::Llena,
        _ => return None,
    };
    let porcentaje = (0..=100).contains(&porcentaje).then_some(porcentaje as u8);
    if porcentaje.is_none() && carga == Carga::Descargando {
        return None;
    }
    Some(Bateria {
        nombre: nombre.to_owned(),
        porcentaje,
        carga,
    })
}

/// Recuerda a qué mandos ya se les avisó la batería baja, para avisar una sola vez (y de
/// nuevo solo después de cargarlos).
#[derive(Default)]
pub struct Avisos {
    avisados: std::collections::BTreeSet<String>,
}

impl Avisos {
    /// Los mandos con la batería recién baja.
    pub fn nuevas_bajas(&mut self) -> Vec<Bateria> {
        let ahora = todas();
        self.avisados
            .retain(|n| ahora.iter().any(|b| &b.nombre == n && b.baja()));
        ahora
            .into_iter()
            .filter(|b| b.baja() && self.avisados.insert(b.nombre.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_el_byte_del_dualsense() {
        let b = de_dualsense("DualSense", 0x08);
        assert_eq!(b.porcentaje, Some(85));
        assert_eq!(b.carga, Carga::Descargando);
        assert!(!b.baja());
        let b = de_dualsense("DualSense", 0x01);
        assert_eq!(b.porcentaje, Some(15));
        assert!(b.baja());
        let b = de_dualsense("DualSense", 0x13);
        assert_eq!(b.carga, Carga::Cargando);
        assert!(!b.baja(), "cargando no avisa");
        assert_eq!(de_dualsense("DualSense", 0x2A).porcentaje, Some(100));
        assert_eq!(de_dualsense("DualSense", 0x2A).carga, Carga::Llena);
    }

    #[test]
    fn lee_lo_de_sdl() {
        let b = de_sdl("Xbox", 1, 40).unwrap();
        assert_eq!((b.porcentaje, b.carga), (Some(40), Carga::Descargando));
        assert_eq!(de_sdl("Xbox", 2, -1).unwrap().carga, Carga::SinBateria);
        assert_eq!(de_sdl("Xbox", 3, 70).unwrap().carga, Carga::Cargando);
        assert!(de_sdl("Xbox", 0, -1).is_none(), "desconocido");
        assert!(de_sdl("Xbox", -1, -1).is_none(), "error");
        assert!(
            de_sdl("Xbox", 1, -1).is_none(),
            "con batería pero sin porcentaje"
        );
    }

    #[test]
    fn avisa_una_vez_hasta_cargar() {
        let clave = "prueba-avisos";
        let mut avisos = Avisos::default();
        anotar(clave, de_dualsense("Mando de prueba", 0x01));
        let bajas = |a: &mut Avisos| {
            a.nuevas_bajas()
                .into_iter()
                .filter(|b| b.nombre == "Mando de prueba")
                .count()
        };
        assert_eq!(bajas(&mut avisos), 1);
        assert_eq!(bajas(&mut avisos), 0, "ya avisado");
        anotar(clave, de_dualsense("Mando de prueba", 0x11));
        assert_eq!(bajas(&mut avisos), 0, "cargando");
        anotar(clave, de_dualsense("Mando de prueba", 0x01));
        assert_eq!(bajas(&mut avisos), 1, "otra vez baja después de cargar");
        quitar(clave);
    }
}
