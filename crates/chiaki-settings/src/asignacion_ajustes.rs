// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: lo que guarda la pantalla «Configurar controles…» (Ajustes › Control).
//!
//! Solo texto: qué significa cada valor lo sabe `chiaki_input::asignacion`. El teclado sigue
//! en `keymap/*` (ver [`Settings::controller_mapping`]), así que la asignación de siempre no se
//! migra ni se pierde. Lo nuevo:
//!
//! - `asignacion_mandos/<clave>/<destino>`: la asignación de un modelo de mando (`045e-028e`),
//!   más `zona_izq`, `zona_der`, `rango_izq`, `rango_der` y `perfil` (el último perfil cargado
//!   o guardado). Sin grupo, el mando va como de fábrica.
//! - `perfiles_entrada/<n>/…` (arreglo de QSettings): perfiles con nombre, `tipo` (`teclado`
//!   o `mando`) y los mismos pares que arriba (o `keymap` para el teclado).
//! - `asignacion/perfil_teclado`: el último perfil del teclado.

use crate::ini::Value;

use super::Settings;

const MANDOS: &str = "asignacion_mandos";
const PERFILES: &str = "perfiles_entrada";
const PERFIL_TECLADO: &str = "asignacion/perfil_teclado";
/// Subclave del último perfil de un mando (no es un destino).
const PERFIL: &str = "perfil";

/// Tipo de perfil del teclado.
pub const TIPO_TECLADO: &str = "teclado";
/// Tipo de perfil de un mando.
pub const TIPO_MANDO: &str = "mando";

/// Un perfil de entrada guardado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerfilEntrada {
    pub nombre: String,
    /// [`TIPO_TECLADO`] o [`TIPO_MANDO`].
    pub tipo: String,
    /// (destino o ajuste, valor), como los de `asignacion_mandos` o `keymap`.
    pub pares: Vec<(String, String)>,
}

/// Una clave de mando válida para el INI (letras, dígitos y `-`).
fn clave_valida(clave: &str) -> bool {
    !clave.is_empty()
        && clave.len() <= 32
        && clave.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn texto(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        otro => otro.to_variant_string(),
    }
}

impl Settings {
    /// Los mandos con asignación propia (sus claves).
    pub fn mandos_con_asignacion(&self) -> Vec<String> {
        let prefijo = format!("{MANDOS}/");
        let mut v: Vec<String> = self
            .store
            .keys()
            .into_iter()
            .filter_map(|k| {
                k.strip_prefix(&prefijo)?
                    .split_once('/')
                    .map(|(c, _)| c.to_owned())
            })
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// La asignación guardada de un mando: (destino o ajuste, valor), sin `perfil`. Vacía si
    /// el mando va como de fábrica.
    pub fn asignacion_mando(&self, clave: &str) -> Vec<(String, String)> {
        if !clave_valida(clave) {
            return Vec::new();
        }
        let prefijo = format!("{MANDOS}/{clave}/");
        self.store
            .entries()
            .iter()
            .filter_map(|(k, _)| {
                let sub = k.strip_prefix(&prefijo)?;
                (sub != PERFIL && !sub.contains('/'))
                    .then(|| (sub.to_owned(), self.store.string_or(k, "")))
            })
            .collect()
    }

    /// Guarda la asignación de un mando (reemplaza la anterior, conserva su `perfil`).
    pub fn set_asignacion_mando(&mut self, clave: &str, pares: &[(String, String)]) {
        if !clave_valida(clave) {
            tracing::warn!("input mapping: ignoring invalid controller key '{clave}'");
            return;
        }
        let perfil = self.perfil_de_mando(clave);
        let prefijo = format!("{MANDOS}/{clave}/");
        self.store.remove_prefix(&prefijo);
        for (k, v) in pares {
            if k == PERFIL || k.contains('/') || k.is_empty() {
                continue;
            }
            self.store
                .set_value(&format!("{prefijo}{k}"), Value::Str(v.clone()));
        }
        if !perfil.is_empty() {
            self.set_perfil_de_mando(clave, &perfil);
        }
    }

    /// El mando vuelve a ir como de fábrica (sin asignación ni perfil).
    pub fn quitar_asignacion_mando(&mut self, clave: &str) {
        if clave_valida(clave) {
            self.store.remove_prefix(&format!("{MANDOS}/{clave}/"));
        }
    }

    /// El último perfil cargado o guardado en un mando (vacío si ninguno).
    pub fn perfil_de_mando(&self, clave: &str) -> String {
        if !clave_valida(clave) {
            return String::new();
        }
        self.store
            .string_or(&format!("{MANDOS}/{clave}/{PERFIL}"), "")
    }

    pub fn set_perfil_de_mando(&mut self, clave: &str, nombre: &str) {
        if !clave_valida(clave) {
            return;
        }
        let k = format!("{MANDOS}/{clave}/{PERFIL}");
        if nombre.is_empty() {
            self.store.remove(&k);
        } else {
            self.store.set_value(&k, Value::Str(nombre.to_owned()));
        }
    }

    /// El último perfil cargado o guardado en el teclado (vacío si ninguno).
    pub fn perfil_teclado(&self) -> String {
        self.store.string_or(PERFIL_TECLADO, "")
    }

    pub fn set_perfil_teclado(&mut self, nombre: &str) {
        if nombre.is_empty() {
            self.store.remove(PERFIL_TECLADO);
        } else {
            self.store
                .set_value(PERFIL_TECLADO, Value::Str(nombre.to_owned()));
        }
    }

    /// Todos los perfiles de entrada (en el orden en que se guardaron).
    pub fn perfiles_entrada(&self) -> Vec<PerfilEntrada> {
        self.store
            .read_array(PERFILES)
            .into_iter()
            .filter_map(|item| {
                let mut nombre = String::new();
                let mut tipo = String::new();
                let mut pares = Vec::new();
                for (k, v) in item {
                    match k.as_str() {
                        "nombre" => nombre = texto(&v),
                        "tipo" => tipo = texto(&v),
                        _ if !k.contains('/') => pares.push((k, texto(&v))),
                        _ => {}
                    }
                }
                (!nombre.trim().is_empty() && (tipo == TIPO_TECLADO || tipo == TIPO_MANDO))
                    .then_some(PerfilEntrada {
                        nombre,
                        tipo,
                        pares,
                    })
            })
            .collect()
    }

    /// Reemplaza todos los perfiles de entrada.
    pub fn set_perfiles_entrada(&mut self, perfiles: &[PerfilEntrada]) {
        let items = perfiles.iter().map(|p| {
            let mut item = vec![
                ("nombre".to_owned(), Value::Str(p.nombre.clone())),
                ("tipo".to_owned(), Value::Str(p.tipo.clone())),
            ];
            item.extend(
                p.pares
                    .iter()
                    .filter(|(k, _)| k != "nombre" && k != "tipo" && !k.contains('/'))
                    .map(|(k, v)| (k.clone(), Value::Str(v.clone()))),
            );
            item
        });
        self.store.write_array(PERFILES, items);
    }

    /// Los pares de `keymap/*` tal como están en el INI (solo los que el usuario cambió).
    pub fn keymap_guardado(&self) -> Vec<(String, String)> {
        self.store
            .entries()
            .iter()
            .filter_map(|(k, _)| {
                let sub = k.strip_prefix("keymap/")?;
                (!sub.contains('/')).then(|| (sub.to_owned(), self.store.string_or(k, "")))
            })
            .collect()
    }

    /// `keymap/<nombre>` = `tecla` (nombre de Qt; vacío = sin tecla).
    pub fn set_keymap_por_nombre(&mut self, nombre: &str, tecla: &str) {
        if nombre.is_empty() || nombre.contains('/') {
            return;
        }
        self.store
            .set_value(&format!("keymap/{nombre}"), Value::Str(tecla.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{buttons, SettingsPaths};

    fn ajustes(nombre: &str) -> (Settings, std::path::PathBuf) {
        let base = std::env::temp_dir().join(format!(
            "axolot-asignacion-{nombre}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let paths = SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base: base.clone(),
        };
        (Settings::open_at(paths).unwrap(), base)
    }

    fn reabrir(base: &std::path::Path) -> Settings {
        Settings::open_at(SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base: base.to_path_buf(),
        })
        .unwrap()
    }

    #[test]
    fn asignacion_de_mando_se_guarda_y_se_quita() {
        let (mut s, base) = ajustes("mando");
        assert!(s.mandos_con_asignacion().is_empty());
        assert!(s.asignacion_mando("045e-028e").is_empty());
        let pares = vec![
            ("cross".to_owned(), "b.moon".to_owned()),
            ("moon".to_owned(), "b.cross".to_owned()),
            ("ps".to_owned(), String::new()),
            ("zona_izq".to_owned(), "12".to_owned()),
        ];
        s.update(|s| {
            s.set_asignacion_mando("045e-028e", &pares);
            s.set_perfil_de_mando("045e-028e", "Sala");
        })
        .unwrap();

        let s2 = reabrir(&base);
        assert_eq!(s2.mandos_con_asignacion(), vec!["045e-028e".to_owned()]);
        assert_eq!(s2.asignacion_mando("045e-028e"), pares);
        assert_eq!(s2.perfil_de_mando("045e-028e"), "Sala");

        // Guardar de nuevo reemplaza (la clave vieja desaparece) y conserva el perfil.
        let mut s2 = s2;
        s2.set_asignacion_mando("045e-028e", &[("cross".to_owned(), "b.box".to_owned())]);
        assert_eq!(
            s2.asignacion_mando("045e-028e"),
            vec![("cross".to_owned(), "b.box".to_owned())]
        );
        assert_eq!(s2.perfil_de_mando("045e-028e"), "Sala");
        s2.quitar_asignacion_mando("045e-028e");
        assert!(s2.asignacion_mando("045e-028e").is_empty());
        assert_eq!(s2.perfil_de_mando("045e-028e"), "");
        // Claves raras no entran al INI.
        s2.set_asignacion_mando("../x", &pares);
        assert!(s2.mandos_con_asignacion().is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn perfiles_de_ida_y_vuelta() {
        let (mut s, base) = ajustes("perfiles");
        let perfiles = vec![
            PerfilEntrada {
                nombre: "Lucha, versión 2; «rápida»".into(),
                tipo: TIPO_MANDO.into(),
                pares: vec![
                    ("cross".into(), "a.ly-".into()),
                    ("rango_der".into(), "90".into()),
                ],
            },
            PerfilEntrada {
                nombre: "Teclado WASD".into(),
                tipo: TIPO_TECLADO.into(),
                pares: vec![("box".into(), "\\".into()), ("l1".into(), "=".into())],
            },
        ];
        s.update(|s| {
            s.set_perfiles_entrada(&perfiles);
            s.set_perfil_teclado("Teclado WASD");
        })
        .unwrap();
        let s2 = reabrir(&base);
        assert_eq!(s2.perfiles_entrada(), perfiles);
        assert_eq!(s2.perfil_teclado(), "Teclado WASD");
        // Borrar uno reescribe el arreglo sin restos.
        let mut s2 = s2;
        s2.set_perfiles_entrada(&perfiles[1..]);
        assert_eq!(s2.perfiles_entrada(), perfiles[1..].to_vec());
        let _ = std::fs::remove_dir_all(base);
    }

    /// La asignación de teclas de antes (keymap/* del cliente original) se lee igual y la pantalla
    /// nueva escribe en el mismo formato: no se pierde nada al actualizar.
    #[test]
    fn keymap_viejo_se_conserva() {
        let (s, base) = ajustes("keymap");
        drop(s);
        // Un settings.ini de una versión anterior, con teclas cambiadas a mano.
        std::fs::write(
            base.join("settings.ini"),
            "[keymap]\ncross=Space\npyramid=Q\nl2=\"=\"\n\n[settings]\nstick_deadzone=15\n",
        )
        .unwrap();
        let mut s = reabrir(&base);
        let mapa = s.controller_mapping();
        let tecla = |b: u32| mapa.iter().find(|(x, _)| *x == b).unwrap().1.clone();
        assert_eq!(tecla(buttons::CROSS), "Space");
        assert_eq!(tecla(buttons::PYRAMID), "Q");
        assert_eq!(tecla(buttons::ANALOG_L2), "=");
        assert_eq!(
            tecla(buttons::MOON),
            "Backspace",
            "lo no tocado sigue de fábrica"
        );
        assert_eq!(s.stick_deadzone(), 15);
        let mut guardado = s.keymap_guardado();
        guardado.sort();
        assert_eq!(
            guardado,
            vec![
                ("cross".to_owned(), "Space".to_owned()),
                ("l2".to_owned(), "=".to_owned()),
                ("pyramid".to_owned(), "Q".to_owned()),
            ]
        );
        // La pantalla nueva: quitar la tecla de Share y poner otra en ○.
        s.update(|s| {
            s.set_keymap_por_nombre("share", "");
            s.set_keymap_por_nombre("moon", "E");
        })
        .unwrap();
        let s2 = reabrir(&base);
        let mapa = s2.controller_mapping();
        let tecla = |b: u32| mapa.iter().find(|(x, _)| *x == b).unwrap().1.clone();
        assert_eq!(tecla(buttons::CROSS), "Space");
        assert_eq!(tecla(buttons::SHARE), "");
        assert_eq!(tecla(buttons::MOON), "E");
        // Restablecer las teclas sigue funcionando como siempre.
        let mut s2 = s2;
        s2.clear_key_mapping();
        let mapa = s2.controller_mapping();
        let tecla = |b: u32| mapa.iter().find(|(x, _)| *x == b).unwrap().1.clone();
        assert_eq!(tecla(buttons::CROSS), "Return");
        assert_eq!(tecla(buttons::SHARE), "F");
        let _ = std::fs::remove_dir_all(base);
    }
}
