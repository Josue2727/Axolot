// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Catálogo de juegos de Discord: la lista pública de aplicaciones detectables
//! (`/api/v9/applications/detectable`, la misma que usan arRPC y el propio Discord).
//! Con el ID oficial del juego, Discord muestra «Jugando a <juego>» con su nombre e icono,
//! sin crear ninguna aplicación (como hace GTA-VI-RPC con GTA VI, pero para cualquier juego).
//! Solo se descarga la lista: no se envía nada tuyo.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value as Json};

const URL: &str = "https://discord.com/api/v9/applications/detectable";
/// Se vuelve a bajar si la copia tiene más de una semana.
const CADUCA: Duration = Duration::from_secs(7 * 24 * 3600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entrada {
    pub id: String,
    pub nombre: String,
    pub icono: Option<String>,
}

impl Entrada {
    /// Icono del juego en el CDN de Discord.
    pub fn url_icono(&self) -> Option<String> {
        self.icono.as_ref().map(|h| {
            format!(
                "https://cdn.discordapp.com/app-icons/{}/{h}.png?size=256",
                self.id
            )
        })
    }
}

/// Minúsculas, sin ™®©, `&` → «and», solo letras y números separados por un espacio.
pub fn normalizar(s: &str) -> String {
    let mut t = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '™' | '®' | '©' => {}
            '&' => t.push_str(" and "),
            c if c.is_alphanumeric() => t.extend(c.to_lowercase()),
            _ => t.push(' '),
        }
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Variantes del título de la consola para buscar: tal cual, sin «(…)» y sin coletillas
/// de plataforma o edición («PS5», «PS4 & PS5», «Standard Edition»…).
fn variantes(titulo: &str) -> Vec<String> {
    let mut v = vec![normalizar(titulo)];
    let sin_parentesis: String = {
        let mut dentro = 0u32;
        titulo
            .chars()
            .filter(|&c| {
                match c {
                    '(' | '[' => dentro += 1,
                    ')' | ']' => {
                        dentro = dentro.saturating_sub(1);
                        return false;
                    }
                    _ => {}
                }
                dentro == 0
            })
            .collect()
    };
    v.push(normalizar(&sin_parentesis));
    const COLETILLAS: [&str; 9] = [
        " ps4 and ps5",
        " ps5 and ps4",
        " playstation 5 edition",
        " ps5 edition",
        " standard edition",
        " digital edition",
        " playstation 5",
        " ps5",
        " ps4",
    ];
    for base in v.clone() {
        let mut b = base;
        loop {
            let antes = b.len();
            for c in COLETILLAS {
                if let Some(r) = b.strip_suffix(c) {
                    b = r.trim_end().to_owned();
                }
            }
            if b.len() == antes {
                break;
            }
        }
        v.push(b);
    }
    v.retain(|s| !s.is_empty());
    v.dedup();
    v
}

#[derive(Default)]
pub struct Catalogo {
    por_nombre: HashMap<String, Entrada>,
}

impl Catalogo {
    /// Desde la respuesta de Discord o desde la copia compacta (mismas claves).
    pub fn desde_json(j: &Json) -> Catalogo {
        let mut por_nombre: HashMap<String, Entrada> = HashMap::new();
        for a in j.as_array().map(Vec::as_slice).unwrap_or_default() {
            let (Some(id), Some(nombre)) = (
                a.get("id").and_then(Json::as_str),
                a.get("name").and_then(Json::as_str),
            ) else {
                continue;
            };
            let e = Entrada {
                id: id.to_owned(),
                nombre: nombre.to_owned(),
                icono: a
                    .get("icon_hash")
                    .and_then(Json::as_str)
                    .filter(|h| !h.is_empty())
                    .map(str::to_owned),
            };
            let alias = a
                .get("aliases")
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
                .filter_map(Json::as_str);
            for n in std::iter::once(nombre).chain(alias) {
                let k = normalizar(n);
                if k.is_empty() {
                    continue;
                }
                // Si se repite el nombre, gana la que tiene icono.
                let reemplazar = por_nombre
                    .get(&k)
                    .is_none_or(|v| v.icono.is_none() && e.icono.is_some());
                if reemplazar {
                    por_nombre.insert(k, e.clone());
                }
            }
        }
        Catalogo { por_nombre }
    }

    pub fn len(&self) -> usize {
        self.por_nombre.len()
    }

    pub fn is_empty(&self) -> bool {
        self.por_nombre.is_empty()
    }

    /// El juego de Discord con el mismo nombre (sin adivinar parecidos).
    pub fn buscar(&self, titulo: &str) -> Option<&Entrada> {
        variantes(titulo)
            .iter()
            .find_map(|v| self.por_nombre.get(v))
    }
}

/// Copia compacta (solo id, nombre, alias e icono) de la lista de Discord.
fn compactar(j: &Json) -> Json {
    Json::Array(
        j.as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|a| {
                json!({
                    "id": a.get("id"),
                    "name": a.get("name"),
                    "aliases": a.get("aliases"),
                    "icon_hash": a.get("icon_hash"),
                })
            })
            .collect(),
    )
}

fn ruta() -> PathBuf {
    crate::carpeta_datos().join("discord-juegos.json")
}

fn bajar() -> Result<Json, String> {
    let r = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .user_agent("chiaki-plus")
        .build()
        .get(URL)
        .call()
        .map_err(|e| e.to_string())?;
    let mut texto = String::new();
    std::io::Read::read_to_string(
        &mut std::io::Read::take(r.into_reader(), 64 << 20),
        &mut texto,
    )
    .map_err(|e| e.to_string())?;
    let j: Json = serde_json::from_str(&texto).map_err(|e| e.to_string())?;
    if !j.is_array() {
        return Err("respuesta inesperada de Discord".into());
    }
    Ok(compactar(&j))
}

/// La copia guardada, renovándola si caducó. Sin red, vale la copia vieja.
pub fn cargar() -> Catalogo {
    let p = ruta();
    let fresca = std::fs::metadata(&p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|edad| edad < CADUCA);
    if !fresca {
        match bajar() {
            Ok(j) => {
                let _ = std::fs::write(&p, j.to_string());
                let c = Catalogo::desde_json(&j);
                tracing::info!("plus: catálogo de juegos de Discord: {} nombres", c.len());
                return c;
            }
            Err(e) => tracing::warn!("plus: no se pudo bajar la lista de juegos de Discord: {e}"),
        }
    }
    std::fs::read_to_string(&p)
        .ok()
        .and_then(|t| serde_json::from_str::<Json>(&t).ok())
        .map(|j| Catalogo::desde_json(&j))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogo() -> Catalogo {
        Catalogo::desde_json(&json!([
            {"id": "1445160676522856458", "name": "Grand Theft Auto VI",
             "aliases": ["GTA VI"], "icon_hash": "251322eb2a778edc62ecce8d791e3701"},
            {"id": "1", "name": "ASTRO BOT", "aliases": [], "icon_hash": null},
            {"id": "2", "name": "ASTRO BOT", "aliases": [], "icon_hash": "abc"},
            {"id": "3", "name": "Marvel's Spider-Man 2", "aliases": []},
            {"id": "4", "name": "Call of Duty: Black Ops III", "aliases": []},
        ]))
    }

    #[test]
    fn normaliza() {
        assert_eq!(
            normalizar("Marvel’s Spider-Man™ 2"),
            "marvel s spider man 2"
        );
        assert_eq!(normalizar("  Ratchet & Clank "), "ratchet and clank");
    }

    #[test]
    fn encuentra_el_juego_de_la_consola() {
        let c = catalogo();
        let gta = c.buscar("Grand Theft Auto VI").unwrap();
        assert_eq!(gta.id, "1445160676522856458");
        assert_eq!(
            gta.url_icono().unwrap(),
            "https://cdn.discordapp.com/app-icons/1445160676522856458/251322eb2a778edc62ecce8d791e3701.png?size=256"
        );
        assert_eq!(c.buscar("GTA VI").unwrap().id, gta.id);
        // Coletillas de la PS5 y paréntesis.
        assert_eq!(c.buscar("ASTRO BOT PS5").unwrap().id, "2");
        assert_eq!(c.buscar("Marvel's Spider-Man 2 (PS5)").unwrap().id, "3");
        assert_eq!(c.buscar("Marvel's Spider-Man 2 PS4 & PS5").unwrap().id, "3");
        // Sin parecidos: otro Call of Duty no cuenta.
        assert!(c.buscar("Call of Duty: Black Ops 6").is_none());
        assert!(c.buscar("").is_none());
    }

    #[test]
    fn compacta_sin_perder_lo_necesario() {
        let j = json!([{"id": "9", "name": "X Game", "aliases": ["XG"], "icon_hash": "h",
                        "executables": [{"name": "x.exe"}], "themes": ["a"]}]);
        let c = compactar(&j);
        assert!(c[0].get("executables").is_none());
        assert_eq!(Catalogo::desde_json(&c).buscar("XG").unwrap().id, "9");
    }
}
