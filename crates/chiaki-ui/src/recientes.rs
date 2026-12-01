//! Extra: lo último que jugaste, para la sección «Recientes» de la barra lateral.
//!
//! Se guarda en `plus/recientes` (por perfil, como el resto de los ajustes) como una lista
//! corta (ver [`crate::lista_ini`]): el dispositivo (su id de Inicio, ver
//! [`crate::dispositivos`]), qué es, cómo se llama y cuándo fue.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::lista_ini;

/// Cuántos se recuerdan.
pub const MAXIMO: usize = 4;

/// Qué fue: decide el ícono y el texto de la línea de abajo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    Ps5,
    Ps4,
    Xbox,
    Captura,
    /// Extra: una PS3 por la capturadora. Una versión anterior de Axolot no la conoce y se la
    /// salta al leer (como todo lo que no entiende).
    Ps3,
}

impl Clase {
    fn id(self) -> &'static str {
        match self {
            Clase::Ps5 => "ps5",
            Clase::Ps4 => "ps4",
            Clase::Xbox => "xbox",
            Clase::Captura => "captura",
            Clase::Ps3 => "ps3",
        }
    }

    fn de(id: &str) -> Option<Clase> {
        [Clase::Ps5, Clase::Ps4, Clase::Xbox, Clase::Captura, Clase::Ps3]
            .into_iter()
            .find(|c| c.id() == id)
    }

    /// El modelo para mostrar («PS5», «Xbox», «HDMI»); no se traduce. La PS3 dice por dónde
    /// llega (la capturadora), que sí se traduce.
    pub fn modelo(self) -> &'static str {
        match self {
            Clase::Ps5 => "PS5",
            Clase::Ps4 => "PS4",
            Clase::Xbox => "Xbox",
            Clase::Captura => "HDMI",
            Clase::Ps3 => chiaki_i18n::t!("ajustes.capturadora"),
        }
    }
}

/// Una sesión reciente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reciente {
    /// Id del dispositivo en Inicio.
    pub id: String,
    pub nombre: String,
    pub clase: Clase,
    /// Hora unix.
    pub hora: i64,
}

/// La lista guardada (las entradas que no se entienden se saltan).
pub fn leer(texto: &str) -> Vec<Reciente> {
    lista_ini::leer(texto)
        .into_iter()
        .filter_map(|c| match c.as_slice() {
            [clase, id, nombre, hora] if !id.is_empty() => Some(Reciente {
                clase: Clase::de(clase)?,
                id: id.clone(),
                nombre: nombre.clone(),
                hora: hora.parse().ok()?,
            }),
            _ => None,
        })
        .take(MAXIMO)
        .collect()
}

/// La lista lista para guardar.
pub fn escribir(lista: &[Reciente]) -> String {
    lista_ini::escribir(lista.iter().take(MAXIMO).map(|r| {
        [
            r.clase.id().to_owned(),
            r.id.clone(),
            r.nombre.clone(),
            r.hora.to_string(),
        ]
    }))
}

/// Pone `nuevo` primero (sin repetir el mismo dispositivo) y recorta a [`MAXIMO`].
pub fn sumar(mut lista: Vec<Reciente>, nuevo: Reciente) -> Vec<Reciente> {
    lista.retain(|r| r.id != nuevo.id);
    lista.insert(0, nuevo);
    lista.truncate(MAXIMO);
    lista
}

fn ahora() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Anota que se empezó a jugar con un dispositivo.
pub fn recordar(
    settings: &std::sync::Mutex<chiaki_settings::Settings>,
    id: &str,
    nombre: &str,
    clase: Clase,
) {
    if id.is_empty() {
        return;
    }
    // Extra: también en el historial de sesiones (de qué consola es cada clip). La capturadora
    // la anota su visor, que también se abre sin pasar por aquí.
    if id != chiaki_plus::sesiones::ID_CAPTURA {
        chiaki_plus::sesiones::empezar_stream(id);
    }
    let mut s = settings.lock().unwrap_or_else(|e| e.into_inner());
    let lista = sumar(
        leer(&s.plus_recientes()),
        Reciente {
            id: id.to_owned(),
            nombre: nombre.to_owned(),
            clase,
            hora: ahora(),
        },
    );
    if let Err(e) = s.update(|s| s.set_plus_recientes(escribir(&lista))) {
        tracing::warn!("recent: could not save: {e}");
    }
}

/// Los recientes del perfil, del más nuevo al más viejo.
pub fn lista(settings: &chiaki_settings::Settings) -> Vec<Reciente> {
    leer(&settings.plus_recientes())
}

/// Segundos desde `hora` (para «hace 2 h»).
pub fn hace(hora: i64) -> i64 {
    ahora() - hora
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(id: &str, nombre: &str, clase: Clase, hora: i64) -> Reciente {
        Reciente {
            id: id.into(),
            nombre: nombre.into(),
            clase,
            hora,
        }
    }

    #[test]
    fn ida_y_vuelta_con_nombres_raros() {
        let lista = vec![
            r(
                "a1b2c3d4e5f6",
                "PS5 de la sala; «la buena», 100%",
                Clase::Ps5,
                1_700_000_000,
            ),
            r(
                "xbox:F4000000",
                "Cuarto + tele ~ niños",
                Clase::Xbox,
                1_700_000_100,
            ),
            r("captura", "USB3.0 Capture", Clase::Captura, 5),
            r("captura", "PS3", Clase::Ps3, 6),
        ];
        let texto = escribir(&lista);
        assert!(!texto.contains([',', ';', ' ']), "{texto}");
        assert_eq!(leer(&texto), lista);
    }

    #[test]
    fn lo_que_no_se_entiende_se_salta() {
        assert!(leer("").is_empty());
        assert!(leer("basura").is_empty());
        let texto = format!(
            "{}~ps9+x+y+1~ps4+%ZZ+y+1~ps4++y+1~ps4+i+n+nohora",
            escribir(&[r("i", "n", Clase::Ps4, 3)])
        );
        assert_eq!(leer(&texto), vec![r("i", "n", Clase::Ps4, 3)]);
    }

    /// Extra: lo guardado antes de la PS3 se lee igual, y la PS3 se guarda con su propio id
    /// (una versión anterior se la salta, como a «ps9» en la prueba de arriba).
    #[test]
    fn la_ps3_no_cambia_lo_de_antes() {
        let antes = "captura+captura+Capturadora+5~ps5+a1b2+Sala+4";
        assert_eq!(
            leer(antes),
            vec![
                r("captura", "Capturadora", Clase::Captura, 5),
                r("a1b2", "Sala", Clase::Ps5, 4)
            ]
        );
        let texto = escribir(&[r("captura", "PS3", Clase::Ps3, 7)]);
        assert_eq!(texto, "ps3+captura+PS3+7");
    }

    #[test]
    fn el_nuevo_va_primero_sin_repetir() {
        let mut l = Vec::new();
        for (i, id) in ["a", "b", "c", "d", "e"].iter().enumerate() {
            l = sumar(l, r(id, id, Clase::Ps5, i as i64));
        }
        let ids: Vec<&str> = l.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["e", "d", "c", "b"]);
        let l = sumar(l, r("c", "c otra vez", Clase::Ps5, 9));
        let ids: Vec<&str> = l.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["c", "e", "d", "b"]);
        assert_eq!(l[0].nombre, "c otra vez");
    }
}
