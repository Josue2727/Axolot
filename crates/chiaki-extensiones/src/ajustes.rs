//! Los valores de los ajustes de cada extensión (los que declara en `[[ajustes]]`), en
//! `<extensiones>/.datos/<id>/ajustes.toml`. Los cambia el usuario en Ajustes › Extensiones; la
//! extensión solo los lee. Nunca están en los ajustes de la app.
//!
//! Al leerlos, lo que no vale para su ajuste (o no está declarado) se ignora y queda el valor de
//! entrada.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use crate::instalar;
use crate::manifiesto::{tabla_toml, Manifiesto};

/// El archivo, en la carpeta de datos de la extensión.
pub const ARCHIVO: &str = "ajustes.toml";
const MAX_ARCHIVO: u64 = 64 * 1024;

/// Los valores de todos los ajustes de `m` (los guardados que valen y, si no, los de entrada).
pub fn valores_en(base: &Path, id: &str, m: &Manifiesto) -> BTreeMap<String, String> {
    let guardados = leer_en(base, id);
    m.ajustes
        .iter()
        .map(|a| {
            let v = guardados
                .get(&a.clave)
                .and_then(|v| a.normalizar(v))
                .unwrap_or_else(|| a.defecto());
            (a.clave.clone(), v)
        })
        .collect()
}

/// [`valores_en`] en la carpeta de extensiones.
pub fn valores(id: &str, m: &Manifiesto) -> BTreeMap<String, String> {
    valores_en(&instalar::carpeta(), id, m)
}

/// Lo que hay guardado, sin comprobar contra el manifiesto.
fn leer_en(base: &Path, id: &str) -> BTreeMap<String, String> {
    let ruta = instalar::datos_en(base, id).join(ARCHIVO);
    let texto = match fs::symlink_metadata(&ruta) {
        Ok(m) if m.is_file() && m.len() <= MAX_ARCHIVO => fs::read_to_string(&ruta).unwrap_or_default(),
        _ => return BTreeMap::new(),
    };
    let Ok(t) = tabla_toml(&texto) else {
        tracing::warn!("extensions: the option values of {id} are damaged; using the defaults");
        return BTreeMap::new();
    };
    t.into_iter()
        .filter_map(|(k, v)| {
            let v = match v {
                toml::Value::String(s) => s,
                toml::Value::Boolean(b) => b.to_string(),
                toml::Value::Integer(n) => n.to_string(),
                _ => return None,
            };
            Some((k, v))
        })
        .collect()
}

/// Guarda `valor` para el ajuste `clave` de la extensión `id` y devuelve cómo quedó. `None` si el
/// ajuste no existe o el valor no vale para él (no se guarda nada).
pub fn guardar_en(
    base: &Path,
    id: &str,
    m: &Manifiesto,
    clave: &str,
    valor: &str,
) -> io::Result<Option<String>> {
    let Some(a) = m.ajuste(clave) else {
        return Ok(None);
    };
    let Some(valor) = a.normalizar(valor) else {
        return Ok(None);
    };
    if !crate::manifiesto::id_valido(id) {
        return Ok(None);
    }
    let mut todos = valores_en(base, id, m);
    todos.insert(clave.to_owned(), valor.clone());
    let mut t = toml::Table::new();
    for (k, v) in todos {
        t.insert(k, toml::Value::String(v));
    }
    let dir = instalar::datos_en(base, id);
    fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{ARCHIVO}.tmp"));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(format!("# Values of the options of this extension (changed in the app).\n{t}").as_bytes())?;
        f.sync_all()?;
    }
    fs::rename(&tmp, dir.join(ARCHIVO))?;
    Ok(Some(valor))
}

/// [`guardar_en`] en la carpeta de extensiones.
pub fn guardar(id: &str, m: &Manifiesto, clave: &str, valor: &str) -> io::Result<Option<String>> {
    guardar_en(&instalar::carpeta(), id, m, clave, valor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifiesto;

    const M: &str = r#"
formato = 1
id = "ajustada"
nombre = "Ajustada"
version = "1.0.0"
autor = "Alguien"
licencia = "MIT"
mundo = "axolot:extension@0.1.0"
capacidades = ["ajustes"]

[[ajustes]]
clave = "avisar"
tipo = "interruptor"
nombre = "Avisar"
defecto = true

[[ajustes]]
clave = "cada"
tipo = "numero"
nombre = "Cada"
min = 1
max = 10
defecto = 5
"#;

    #[test]
    fn guarda_y_lee() {
        let base = std::env::temp_dir().join(format!("axolot-ajustes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let m = manifiesto::leer(M).unwrap();
        let v = valores_en(&base, "ajustada", &m);
        assert_eq!(v.get("avisar").map(String::as_str), Some("true"));
        assert_eq!(v.get("cada").map(String::as_str), Some("5"));
        assert_eq!(guardar_en(&base, "ajustada", &m, "cada", "7").unwrap().as_deref(), Some("7"));
        assert_eq!(guardar_en(&base, "ajustada", &m, "cada", "70").unwrap(), None);
        assert_eq!(guardar_en(&base, "ajustada", &m, "otra", "1").unwrap(), None);
        assert_eq!(guardar_en(&base, "ajustada", &m, "avisar", "false").unwrap().as_deref(), Some("false"));
        let v = valores_en(&base, "ajustada", &m);
        assert_eq!(v.get("cada").map(String::as_str), Some("7"));
        assert_eq!(v.get("avisar").map(String::as_str), Some("false"));
        // Cambiado a mano con algo que no vale: queda el de entrada.
        let ruta = instalar::datos_en(&base, "ajustada").join(ARCHIVO);
        fs::write(&ruta, "cada = 99\navisar = \"tal vez\"\nextra = 1\n").unwrap();
        let v = valores_en(&base, "ajustada", &m);
        assert_eq!(v.get("cada").map(String::as_str), Some("5"));
        assert_eq!(v.get("avisar").map(String::as_str), Some("true"));
        assert_eq!(v.len(), 2);
        fs::write(&ruta, "esto no es toml = =").unwrap();
        assert_eq!(valores_en(&base, "ajustada", &m).len(), 2);
        fs::remove_dir_all(&base).unwrap();
    }
}
