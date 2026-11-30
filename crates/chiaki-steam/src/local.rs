// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: el ajuste «Steam Input» de cada acceso, en `userdata/<id>/config/localconfig.vdf`.
//!
//! Steam guarda ahí el ajuste por juego de Steam Input:
//! `UserLocalConfigStore/apps/<appid>/UseSteamControllerConfig`, con `"0"` apagado, `"1"` lo
//! de la configuración general y `"2"` encendido (los mismos valores que escribe Steam ROM
//! Manager, `src/models/parser.model.ts`). Para un acceso que no es de Steam, `<appid>` es el
//! `appid` de 32 bits de `shortcuts.vdf`, en decimal y sin signo.
//!
//! Steam reescribe el archivo al cerrarse, así que solo se cambia con Steam cerrado (ver
//! [`crate::vida`]). Es un archivo grande con todo lo de la cuenta: aquí se cambia solo esa
//! clave (y se agregan las que falten) y el resto queda byte por byte como estaba.

use std::ops::Range;

use crate::SteamError;

/// Lo que dice el acceso sobre Steam Input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SteamInput {
    /// Lo de la configuración general de Steam (también si no hay nada escrito).
    General,
    /// Apagado para este acceso: el programa ve el mando de verdad.
    Apagado,
    /// Encendido para este acceso.
    Encendido,
}

impl SteamInput {
    fn valor(self) -> &'static str {
        match self {
            SteamInput::Apagado => "0",
            SteamInput::General => "1",
            SteamInput::Encendido => "2",
        }
    }

    fn de(valor: &str) -> Self {
        match valor.trim() {
            "0" => SteamInput::Apagado,
            "2" => SteamInput::Encendido,
            _ => SteamInput::General,
        }
    }
}

const RAIZ: &str = "UserLocalConfigStore";
const APPS: &str = "apps";
const CLAVE: &str = "UseSteamControllerConfig";
/// Lo que Steam ROM Manager agrega si falta, junto con la clave de arriba.
const POR_DEFECTO: [(&str, &str); 2] =
    [("SteamControllerRumble", "-1"), ("SteamControllerRumbleIntensity", "320")];

/// El valor de Steam Input del acceso `app_id` en el texto de `localconfig.vdf`.
pub fn leer(texto: &str, app_id: &str) -> Result<SteamInput, SteamError> {
    let raiz = arbol(texto)?;
    let valor = buscar(&raiz, RAIZ)
        .and_then(|n| hijos(n).and_then(|h| buscar(h, APPS)))
        .and_then(|n| hijos(n).and_then(|h| buscar(h, app_id)))
        .and_then(|n| hijos(n).and_then(|h| buscar(h, CLAVE)))
        .and_then(|n| match &n.valor {
            Valor::Texto(r) => Some(desescapar(&texto[r.clone()])),
            Valor::Objeto { .. } => None,
        });
    Ok(valor.map_or(SteamInput::General, |v| SteamInput::de(&v)))
}

/// El texto de `localconfig.vdf` con Steam Input en `valor` para el acceso `app_id`. Si ya
/// estaba así, devuelve el mismo texto.
pub fn poner(texto: &str, app_id: &str, valor: SteamInput) -> Result<String, SteamError> {
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(SteamError::InvalidArgument(format!("not a Steam app id: {app_id:?}")));
    }
    let nl = if texto.contains("\r\n") { "\r\n" } else { "\n" };
    let raiz = arbol(texto)?;
    let Some(tienda) = buscar(&raiz, RAIZ) else {
        return Err(SteamError::VdfParse(format!("localconfig.vdf has no {RAIZ}")));
    };
    let Valor::Objeto { cierra, hijos: en_tienda } = &tienda.valor else {
        return Err(SteamError::VdfParse(format!("{RAIZ} is not an object")));
    };
    let Some(apps) = buscar(en_tienda, APPS) else {
        let bloque = objeto(APPS, &[objeto(app_id, &lineas_nuevas(valor))]);
        return Ok(insertar(texto, *cierra, std::slice::from_ref(&bloque), nl));
    };
    let Valor::Objeto { cierra, hijos: en_apps } = &apps.valor else {
        return Err(SteamError::VdfParse("apps is not an object".into()));
    };
    let Some(app) = buscar(en_apps, app_id) else {
        let bloque = objeto(app_id, &lineas_nuevas(valor));
        return Ok(insertar(texto, *cierra, std::slice::from_ref(&bloque), nl));
    };
    let Valor::Objeto { cierra, hijos: en_app } = &app.valor else {
        return Err(SteamError::VdfParse(format!("apps/{app_id} is not an object")));
    };

    // Lo que falta, al final del objeto; la clave que ya está, en su lugar.
    let mut faltan: Vec<Linea> = POR_DEFECTO
        .iter()
        .filter(|(k, _)| buscar(en_app, k).is_none())
        .map(|(k, v)| Linea::Par((*k).to_owned(), (*v).to_owned()))
        .collect();
    let reemplazo = match buscar(en_app, CLAVE).map(|n| &n.valor) {
        Some(Valor::Texto(r)) => Some(r.clone()),
        Some(Valor::Objeto { .. }) => {
            return Err(SteamError::VdfParse(format!("{CLAVE} is not a value")));
        }
        None => {
            faltan.push(Linea::Par(CLAVE.to_owned(), valor.valor().to_owned()));
            None
        }
    };
    let mut nuevo = texto.to_owned();
    // Primero lo que va más atrás en el texto, así los rangos de antes siguen valiendo.
    if !faltan.is_empty() {
        nuevo = insertar(&nuevo, *cierra, &faltan, nl);
    }
    if let Some(r) = reemplazo {
        if desescapar(&texto[r.clone()]) != valor.valor() {
            nuevo.replace_range(r, &format!("\"{}\"", valor.valor()));
        }
    }
    Ok(nuevo)
}

fn lineas_nuevas(valor: SteamInput) -> Vec<Linea> {
    POR_DEFECTO
        .iter()
        .map(|(k, v)| Linea::Par((*k).to_owned(), (*v).to_owned()))
        .chain(std::iter::once(Linea::Par(CLAVE.to_owned(), valor.valor().to_owned())))
        .collect()
}

/// Una línea para escribir: `"clave"\t\t"valor"` o un objeto con sus líneas.
#[derive(Debug, Clone)]
enum Linea {
    Par(String, String),
    Objeto(String, Vec<Linea>),
}

fn objeto(clave: &str, lineas: &[Linea]) -> Linea {
    Linea::Objeto(clave.to_owned(), lineas.to_vec())
}

fn escribir(linea: &Linea, sangria: &str, nl: &str, out: &mut String) {
    match linea {
        Linea::Par(k, v) => {
            out.push_str(&format!("{sangria}\"{}\"\t\t\"{}\"{nl}", escapar(k), escapar(v)));
        }
        Linea::Objeto(k, hijos) => {
            out.push_str(&format!("{sangria}\"{}\"{nl}{sangria}{{{nl}", escapar(k)));
            let dentro = format!("{sangria}\t");
            for h in hijos {
                escribir(h, &dentro, nl, out);
            }
            out.push_str(&format!("{sangria}}}{nl}"));
        }
    }
}

/// Mete `lineas` justo antes de la llave que cierra en `cierra`, con una tabulación más que
/// ella (Steam escribe con tabulaciones).
fn insertar(texto: &str, cierra: usize, lineas: &[Linea], nl: &str) -> String {
    let inicio_linea = texto[..cierra].rfind('\n').map_or(0, |i| i + 1);
    let antes = &texto[inicio_linea..cierra];
    let mut bloque = String::new();
    if antes.chars().all(|c| c == ' ' || c == '\t') {
        // La llave está sola en su línea: las líneas nuevas van encima, con su sangría.
        let sangria = format!("{antes}\t");
        for l in lineas {
            escribir(l, &sangria, nl, &mut bloque);
        }
        let mut out = String::with_capacity(texto.len() + bloque.len());
        out.push_str(&texto[..inicio_linea]);
        out.push_str(&bloque);
        out.push_str(&texto[inicio_linea..]);
        out
    } else {
        // `{}` o la llave pegada a otra cosa: salto de línea, las líneas y la llave.
        let sangria: String =
            antes.chars().take_while(|c| *c == ' ' || *c == '\t').collect::<String>() + "\t";
        bloque.push_str(nl);
        for l in lineas {
            escribir(l, &sangria, nl, &mut bloque);
        }
        let mut out = String::with_capacity(texto.len() + bloque.len());
        out.push_str(&texto[..cierra]);
        out.push_str(&bloque);
        out.push_str(&texto[cierra..]);
        out
    }
}

// ---------------------------------------------------------------------------
// Lectura del texto VDF (KeyValues) con las posiciones de cada cosa.
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct Nodo {
    clave: String,
    valor: Valor,
}

#[derive(Debug)]
enum Valor {
    /// El rango del valor en el texto, con las comillas si las tiene.
    Texto(Range<usize>),
    /// `cierra` es la posición de la `}`.
    Objeto { cierra: usize, hijos: Vec<Nodo> },
}

fn hijos(n: &Nodo) -> Option<&[Nodo]> {
    match &n.valor {
        Valor::Objeto { hijos, .. } => Some(hijos),
        Valor::Texto(_) => None,
    }
}

/// Steam no distingue mayúsculas en las claves (`apps` y `Apps` son lo mismo).
fn buscar<'a>(nodos: &'a [Nodo], clave: &str) -> Option<&'a Nodo> {
    nodos.iter().find(|n| n.clave.eq_ignore_ascii_case(clave))
}

#[derive(Debug, PartialEq)]
enum Token {
    Texto(Range<usize>),
    Abre,
    Cierra(usize),
}

fn tokens(texto: &str) -> Result<Vec<Token>, SteamError> {
    let b = texto.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        match b[i] {
            c if c.is_ascii_whitespace() => i += 1,
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' => {
                out.push(Token::Abre);
                i += 1;
            }
            b'}' => {
                out.push(Token::Cierra(i));
                i += 1;
            }
            // Condiciones como `[$WIN32]` detrás de un valor: no importan aquí.
            b'[' => {
                while i < b.len() && b[i] != b']' {
                    i += 1;
                }
                i += 1;
            }
            b'"' => {
                let inicio = i;
                i += 1;
                loop {
                    match b.get(i) {
                        None => return Err(SteamError::VdfParse("unterminated string".into())),
                        Some(b'\\') => i += 2,
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(_) => i += 1,
                    }
                }
                out.push(Token::Texto(inicio..i));
            }
            _ => {
                let inicio = i;
                while i < b.len()
                    && !b[i].is_ascii_whitespace()
                    && !matches!(b[i], b'{' | b'}' | b'"')
                {
                    i += 1;
                }
                out.push(Token::Texto(inicio..i));
            }
        }
    }
    Ok(out)
}

fn arbol(texto: &str) -> Result<Vec<Nodo>, SteamError> {
    let toks = tokens(texto)?;
    let mut pos = 0;
    let nodos = nivel(texto, &toks, &mut pos, false)?;
    if pos != toks.len() {
        return Err(SteamError::VdfParse("unexpected '}'".into()));
    }
    Ok(nodos)
}

fn nivel(texto: &str, toks: &[Token], pos: &mut usize, dentro: bool) -> Result<Vec<Nodo>, SteamError> {
    let mut nodos = Vec::new();
    loop {
        match toks.get(*pos) {
            None if dentro => return Err(SteamError::VdfParse("missing '}'".into())),
            None => return Ok(nodos),
            Some(Token::Cierra(_)) if dentro => return Ok(nodos),
            Some(Token::Cierra(_)) | Some(Token::Abre) => {
                return Err(SteamError::VdfParse("expected a key".into()));
            }
            Some(Token::Texto(r)) => {
                let clave = desescapar(&texto[r.clone()]);
                *pos += 1;
                match toks.get(*pos) {
                    Some(Token::Texto(v)) => {
                        nodos.push(Nodo { clave, valor: Valor::Texto(v.clone()) });
                        *pos += 1;
                    }
                    Some(Token::Abre) => {
                        *pos += 1;
                        let hijos = nivel(texto, toks, pos, true)?;
                        let Some(Token::Cierra(cierra)) = toks.get(*pos) else {
                            return Err(SteamError::VdfParse("missing '}'".into()));
                        };
                        nodos.push(Nodo { clave, valor: Valor::Objeto { cierra: *cierra, hijos } });
                        *pos += 1;
                    }
                    _ => return Err(SteamError::VdfParse(format!("key {clave:?} has no value"))),
                }
            }
        }
    }
}

fn desescapar(token: &str) -> String {
    let Some(dentro) = token.strip_prefix('"').and_then(|t| t.strip_suffix('"')) else {
        return token.to_owned();
    };
    let mut out = String::with_capacity(dentro.len());
    let mut chars = dentro.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn escapar(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "\"UserLocalConfigStore\"\n{\n\t\"friends\"\n\t{\n\t\t\"x\"\t\t\"y\"\n\t}\n\t\"apps\"\n\t{\n\t\t\"440\"\n\t\t{\n\t\t\t\"cloud\"\t\t\"1\"\n\t\t}\n\t}\n\t\"Software\"\t\t\"z\"\n}\n";

    #[test]
    fn sin_nada_escrito_es_lo_general() {
        assert_eq!(leer(BASE, "3000000000").unwrap(), SteamInput::General);
    }

    #[test]
    fn agrega_el_acceso_y_lo_demas_no_cambia() {
        let nuevo = poner(BASE, "3000000000", SteamInput::Apagado).unwrap();
        assert_eq!(leer(&nuevo, "3000000000").unwrap(), SteamInput::Apagado);
        // Todo lo de antes sigue igual, en el mismo orden.
        let esperado = BASE.replace(
            "\t\t}\n\t}\n\t\"Software\"",
            "\t\t}\n\t\t\"3000000000\"\n\t\t{\n\t\t\t\"SteamControllerRumble\"\t\t\"-1\"\n\t\t\t\"SteamControllerRumbleIntensity\"\t\t\"320\"\n\t\t\t\"UseSteamControllerConfig\"\t\t\"0\"\n\t\t}\n\t}\n\t\"Software\"",
        );
        assert_eq!(nuevo, esperado);
        assert_eq!(leer(&nuevo, "440").unwrap(), SteamInput::General);
    }

    #[test]
    fn cambia_solo_el_valor_que_ya_estaba() {
        let uno = poner(BASE, "3000000000", SteamInput::Apagado).unwrap();
        let dos = poner(&uno, "3000000000", SteamInput::General).unwrap();
        assert_eq!(leer(&dos, "3000000000").unwrap(), SteamInput::General);
        assert_eq!(dos.len(), uno.len());
        assert_eq!(dos.replace("\"UseSteamControllerConfig\"\t\t\"1\"", "\"UseSteamControllerConfig\"\t\t\"0\""), uno);
        // Ya estaba así: el mismo texto.
        assert_eq!(poner(&dos, "3000000000", SteamInput::General).unwrap(), dos);
    }

    #[test]
    fn acceso_que_ya_existe_con_otras_claves() {
        let nuevo = poner(BASE, "440", SteamInput::Encendido).unwrap();
        assert_eq!(leer(&nuevo, "440").unwrap(), SteamInput::Encendido);
        assert!(nuevo.contains("\t\t\t\"cloud\"\t\t\"1\"\n\t\t\t\"SteamControllerRumble\""));
    }

    #[test]
    fn sin_apps_lo_crea_dentro_de_la_raiz() {
        let texto = "\"UserLocalConfigStore\"\n{\n\t\"a\"\t\t\"b\"\n}\n";
        let nuevo = poner(texto, "12", SteamInput::Apagado).unwrap();
        assert_eq!(leer(&nuevo, "12").unwrap(), SteamInput::Apagado);
        assert!(nuevo.starts_with("\"UserLocalConfigStore\"\n{\n\t\"a\"\t\t\"b\"\n\t\"apps\"\n\t{\n\t\t\"12\"\n"));
        assert!(nuevo.ends_with("\t\t}\n\t}\n}\n"));
    }

    #[test]
    fn claves_sin_distinguir_mayusculas_crlf_y_comentarios() {
        let texto = "// hola\r\n\"userlocalconfigstore\"\r\n{\r\n\t\"Apps\"\r\n\t{\r\n\t\t\"7\"\r\n\t\t{\r\n\t\t\t\"usesteamcontrollerconfig\"\t\t\"2\" [$WIN32]\r\n\t\t}\r\n\t}\r\n}\r\n";
        assert_eq!(leer(texto, "7").unwrap(), SteamInput::Encendido);
        let nuevo = poner(texto, "7", SteamInput::Apagado).unwrap();
        assert_eq!(leer(&nuevo, "7").unwrap(), SteamInput::Apagado);
        assert!(!nuevo.replace("\r\n", "").contains('\n'), "solo CRLF");
        assert!(nuevo.contains("\"usesteamcontrollerconfig\"\t\t\"0\" [$WIN32]"));
    }

    #[test]
    fn llave_vacia_en_la_misma_linea() {
        let texto = "\"UserLocalConfigStore\"\n{\n\t\"apps\"\t{}\n}\n";
        let nuevo = poner(texto, "9", SteamInput::Apagado).unwrap();
        assert_eq!(leer(&nuevo, "9").unwrap(), SteamInput::Apagado);
    }

    #[test]
    fn textos_con_comillas_y_barras_escapadas() {
        let texto = "\"UserLocalConfigStore\"\n{\n\t\"n\"\t\t\"a \\\"b\\\" {c} \\\\\"\n\t\"apps\"\n\t{\n\t}\n}\n";
        let nuevo = poner(texto, "5", SteamInput::Apagado).unwrap();
        assert!(nuevo.contains("\"a \\\"b\\\" {c} \\\\\""));
        assert_eq!(leer(&nuevo, "5").unwrap(), SteamInput::Apagado);
    }

    #[test]
    fn archivo_roto_o_id_invalido_no_se_toca() {
        assert!(poner("\"UserLocalConfigStore\"\n{\n\t\"apps\"\n\t{\n", "5", SteamInput::Apagado).is_err());
        assert!(poner("\"a\" \"b\" }", "5", SteamInput::Apagado).is_err());
        assert!(poner("\"Otra\"\n{\n}\n", "5", SteamInput::Apagado).is_err());
        assert!(poner(BASE, "12a", SteamInput::Apagado).is_err());
        assert!(poner(BASE, "", SteamInput::Apagado).is_err());
    }
}
