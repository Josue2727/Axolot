// SPDX-License-Identifier: AGPL-3.0-only
// Extra: módulo nuevo de Axolot (antes en chiaki-ui; aquí lo usa también el visor).
//! Listas cortas guardadas en un solo valor del INI (recientes, orden de Inicio, datos de los
//! perfiles, qué consola hay detrás de cada capturadora).
//!
//! Cada campo lleva «%XX» para todo lo que no sea letra, número, `-`, `_` o `.`; los campos se
//! separan con `+` y las entradas con `~`. Así el INI nunca ve comas ni punto y coma (QSettings
//! las trataría como listas) ni espacios al principio o al final.

/// Un campo listo para guardar.
pub fn codificar(campo: &str) -> String {
    let mut s = String::with_capacity(campo.len());
    for b in campo.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// El campo original, o `None` si no se entiende.
pub fn decodificar(campo: &str) -> Option<String> {
    let b = campo.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Las entradas (cada una, sus campos) listas para guardar.
pub fn escribir<I, E, S>(entradas: I) -> String
where
    I: IntoIterator<Item = E>,
    E: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    entradas
        .into_iter()
        .map(|e| {
            e.into_iter()
                .map(|c| codificar(c.as_ref()))
                .collect::<Vec<_>>()
                .join("+")
        })
        .collect::<Vec<_>>()
        .join("~")
}

/// Las entradas guardadas; las que tienen un campo que no se entiende se saltan.
pub fn leer(texto: &str) -> Vec<Vec<String>> {
    if texto.is_empty() {
        return Vec::new();
    }
    texto
        .split('~')
        .filter_map(|e| e.split('+').map(decodificar).collect::<Option<Vec<_>>>())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_y_vuelta() {
        let entradas = vec![
            vec!["PS5 de la sala; «la buena», 100%".to_owned(), String::new()],
            vec!["a+b~c".to_owned(), " x ".to_owned(), "ñ".to_owned()],
        ];
        let texto = escribir(&entradas);
        assert!(!texto.contains([',', ';', ' ']), "{texto}");
        assert_eq!(leer(&texto), entradas);
    }

    #[test]
    fn vacio_y_basura() {
        assert!(leer("").is_empty());
        assert_eq!(leer("a+%ZZ~b"), vec![vec!["b".to_owned()]]);
        assert_eq!(leer("%4"), Vec::<Vec<String>>::new());
    }
}
