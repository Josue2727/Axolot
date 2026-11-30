//! El código de una extensión (`extension.wasm`, fase 2): un componente de WebAssembly hecho
//! para el mundo WIT de las extensiones (`crates/extension-sdk/wit/extension.wit`).
//!
//! Aquí solo se comprueba, sin ejecutar ni compilar nada (eso lo hace `chiaki-extensiones-codigo`
//! en su propio hilo):
//!
//! - que sea un componente válido (con `wasmparser`, sin hilos, GC, excepciones ni memoria de
//!   64 bits);
//! - que solo importe interfaces del mundo de la app, de una versión que esta app sabe dar (nada de
//!   WASI ni de otros paquetes);
//! - que cada interfaz que importa esté pedida en `capacidades` (avisos → `notificar`, almacén →
//!   `almacen`, ajustes → `ajustes`);
//! - que exporte lo que el mundo pide (`iniciar`, `al-evento`, `al-cambiar-ajuste`).
//!
//! Un `.cwasm` (código ya compilado) nunca se acepta en un paquete: el paquete solo admite
//! `extension.wasm` y su contenido tiene que empezar como un componente.

use std::fmt;

use wasmparser::{ComponentTypeRef, Parser, Payload, TypeBounds, Validator, WasmFeatures};

use crate::manifiesto::Capacidad;
use crate::marca;

/// El archivo del código, en la raíz del paquete.
pub const ARCHIVO: &str = "extension.wasm";
/// Tamaño máximo del código.
pub const MAX_CODIGO: u64 = 8 * 1024 * 1024;
/// La versión del mundo que da esta app (`@0.1.0`).
pub const MUNDO: (u64, u64, u64) = (0, 1, 0);
/// Lo que el mundo exporta (todas son obligatorias; el SDK pone las que la extensión no usa).
pub const EXPORTA: [&str; 3] = ["iniciar", "al-evento", "al-cambiar-ajuste"];
/// Los tipos que el mundo toma de `tipos` (`use tipos.{evento};`). Un componente los importa
/// sueltos, como un tipo igual al de la interfaz: no traen nada que correr.
pub const TIPOS_DEL_MUNDO: [&str; 1] = ["evento"];

/// Cómo empieza un componente: `\0asm`, versión 0x0d y capa 1.
pub const CABECERA: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00];

/// Las interfaces del mundo que un componente puede importar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Interfaz {
    /// Solo tipos (los eventos).
    Tipos,
    Avisos,
    Almacen,
    Ajustes,
    /// El registro de la app: siempre se da.
    Registro,
}

impl Interfaz {
    pub const TODAS: [Interfaz; 5] = [
        Interfaz::Tipos,
        Interfaz::Avisos,
        Interfaz::Almacen,
        Interfaz::Ajustes,
        Interfaz::Registro,
    ];

    /// El nombre en el WIT.
    pub fn nombre(self) -> &'static str {
        match self {
            Interfaz::Tipos => "tipos",
            Interfaz::Avisos => "avisos",
            Interfaz::Almacen => "almacen",
            Interfaz::Ajustes => "ajustes",
            Interfaz::Registro => "registro",
        }
    }

    /// La capacidad que hay que pedir para importarla (`None`: ninguna).
    pub fn capacidad(self) -> Option<Capacidad> {
        match self {
            Interfaz::Tipos | Interfaz::Registro => None,
            Interfaz::Avisos => Some(Capacidad::Notificar),
            Interfaz::Almacen => Some(Capacidad::Almacen),
            Interfaz::Ajustes => Some(Capacidad::Ajustes),
        }
    }

    fn de(nombre: &str) -> Option<Interfaz> {
        Self::TODAS.into_iter().find(|i| i.nombre() == nombre)
    }
}

/// Lo que se sabe de un componente que pasó [`revisar`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoCodigo {
    /// Las interfaces que importa, sin repetir y en orden.
    pub importa: Vec<Interfaz>,
}

/// Por qué el código no vale. El texto (`Display`) es para el registro, en inglés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorCodigo {
    /// No es un componente (un módulo suelto, un `.cwasm` u otra cosa).
    NoEsComponente,
    /// No pasa la validación de WebAssembly.
    Invalido(String),
    /// Importa algo que la app no da (`wasi:cli/environment@0.2.0`…).
    ImportaDesconocido(String),
    /// Está hecho para una versión del mundo que esta app no da.
    MundoDistinto(String),
    /// No exporta una de las funciones del mundo.
    FaltaExport(&'static str),
    /// Importa una interfaz sin pedir su capacidad.
    SinCapacidad { interfaz: &'static str, capacidad: Capacidad },
}

impl fmt::Display for ErrorCodigo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorCodigo::NoEsComponente => {
                write!(f, "{ARCHIVO} is not a WebAssembly component")
            }
            ErrorCodigo::Invalido(e) => write!(f, "{ARCHIVO} is not valid: {e}"),
            ErrorCodigo::ImportaDesconocido(n) => {
                write!(f, "{ARCHIVO} imports `{n}`, which the app does not provide")
            }
            ErrorCodigo::MundoDistinto(v) => write!(
                f,
                "{ARCHIVO} is made for interface version {v} (this app provides {}.{}.{})",
                MUNDO.0, MUNDO.1, MUNDO.2
            ),
            ErrorCodigo::FaltaExport(e) => write!(f, "{ARCHIVO} does not export `{e}`"),
            ErrorCodigo::SinCapacidad { interfaz, capacidad } => write!(
                f,
                "{ARCHIVO} uses `{interfaz}` without asking for `{}`",
                capacidad.id()
            ),
        }
    }
}

/// Las propuestas de WebAssembly que se aceptan: las de siempre, sin hilos, GC, excepciones,
/// memoria de 64 bits, cambio de pila ni lo asíncrono del modelo de componentes (lo mismo que
/// compila el motor de la app).
pub fn propuestas() -> WasmFeatures {
    let mut f = WasmFeatures::default();
    for quitar in [
        WasmFeatures::THREADS,
        WasmFeatures::SHARED_EVERYTHING_THREADS,
        WasmFeatures::GC,
        WasmFeatures::FUNCTION_REFERENCES,
        WasmFeatures::EXCEPTIONS,
        WasmFeatures::LEGACY_EXCEPTIONS,
        WasmFeatures::MEMORY64,
        WasmFeatures::STACK_SWITCHING,
        WasmFeatures::CUSTOM_PAGE_SIZES,
        WasmFeatures::MEMORY_CONTROL,
        WasmFeatures::CM_ASYNC,
        WasmFeatures::CM_ASYNC_STACKFUL,
        WasmFeatures::CM_MORE_ASYNC_BUILTINS,
        WasmFeatures::CM_THREADING,
        WasmFeatures::CM_ERROR_CONTEXT,
        WasmFeatures::CM_GC,
    ] {
        f.remove(quitar);
    }
    f
}

/// Parte `paquete:nombre/interfaz@version` en interfaz y versión, si es del mundo de la app.
fn del_mundo(nombre: &str) -> Option<(&str, &str)> {
    let resto = nombre.strip_prefix(marca::PAQUETE_WIT)?.strip_prefix('/')?;
    resto.split_once('@')
}

/// ¿La versión `v` de un import la da esta app? Es la misma serie (0.1) y no más nueva.
pub(crate) fn version_que_se_da(v: &str) -> bool {
    match semver::Version::parse(v) {
        Ok(v) => {
            v.major == MUNDO.0 && v.minor == MUNDO.1 && v.patch <= MUNDO.2 && v.pre.is_empty()
        }
        Err(_) => false,
    }
}

/// Comprueba el código y dice qué importa. No mira las capacidades (ver [`con_capacidades`]).
pub fn revisar(bytes: &[u8]) -> Result<InfoCodigo, ErrorCodigo> {
    if !bytes.starts_with(&CABECERA) {
        return Err(ErrorCodigo::NoEsComponente);
    }
    Validator::new_with_features(propuestas())
        .validate_all(bytes)
        .map_err(|e| ErrorCodigo::Invalido(e.to_string()))?;
    let mut importa = Vec::new();
    let mut exporta = Vec::new();
    let mut hondo = 0usize;
    for payload in Parser::new(0).parse_all(bytes) {
        let payload = payload.map_err(|e| ErrorCodigo::Invalido(e.to_string()))?;
        match payload {
            Payload::ModuleSection { .. } | Payload::ComponentSection { .. } => hondo += 1,
            Payload::End(_) => hondo = hondo.saturating_sub(1),
            Payload::ComponentImportSection(lector) if hondo == 0 => {
                for import in lector {
                    let import = import.map_err(|e| ErrorCodigo::Invalido(e.to_string()))?;
                    let nombre = import.name.name;
                    if TIPOS_DEL_MUNDO.contains(&nombre)
                        && matches!(import.ty, ComponentTypeRef::Type(TypeBounds::Eq(_)))
                    {
                        continue;
                    }
                    let Some((interfaz, version)) = del_mundo(nombre) else {
                        return Err(ErrorCodigo::ImportaDesconocido(nombre.to_owned()));
                    };
                    let Some(i) = Interfaz::de(interfaz) else {
                        return Err(ErrorCodigo::ImportaDesconocido(nombre.to_owned()));
                    };
                    if !version_que_se_da(version) {
                        return Err(ErrorCodigo::MundoDistinto(version.to_owned()));
                    }
                    if !importa.contains(&i) {
                        importa.push(i);
                    }
                }
            }
            Payload::ComponentExportSection(lector) if hondo == 0 => {
                for export in lector {
                    let export = export.map_err(|e| ErrorCodigo::Invalido(e.to_string()))?;
                    if export.kind == wasmparser::ComponentExternalKind::Func {
                        exporta.push(export.name.name.to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(falta) = EXPORTA.into_iter().find(|e| !exporta.iter().any(|x| x == e)) {
        return Err(ErrorCodigo::FaltaExport(falta));
    }
    importa.sort();
    Ok(InfoCodigo { importa })
}

/// Comprueba que cada interfaz importada esté pedida en `capacidades`.
pub fn con_capacidades(info: &InfoCodigo, capacidades: &[Capacidad]) -> Result<(), ErrorCodigo> {
    for i in &info.importa {
        if let Some(c) = i.capacidad() {
            if !capacidades.contains(&c) {
                return Err(ErrorCodigo::SinCapacidad { interfaz: i.nombre(), capacidad: c });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod pruebas {
    //! Componentes de prueba escritos en el formato de texto (WAT).

    /// Los tipos del mundo, importados de `tipos` como lo hace un componente hecho con el SDK.
    pub fn tipos() -> String {
        let p = crate::marca::PAQUETE_WIT;
        format!(
            r#"
  (import "{p}/tipos@0.1.0" (instance $tipos
    (type $consola-t (enum "ps5" "ps4" "xbox" "capturadora" "otra"))
    (export "consola" (type $consola (eq $consola-t)))
    (type $sesion-t (record (field "consola" $consola) (field "nombre" string) (field "juego" (option string))))
    (export "sesion" (type $sesion (eq $sesion-t)))
    (type $terminada-t (record (field "sesion" $sesion) (field "segundos" u32)))
    (export "sesion-terminada" (type $terminada (eq $terminada-t)))
    (type $estado-t (enum "encendida" "reposo" "apagada" "desconocido"))
    (export "estado" (type $estado (eq $estado-t)))
    (type $cambio-t (record (field "consola" $consola) (field "nombre" string) (field "estado" $estado)))
    (export "cambio-de-consola" (type $cambio (eq $cambio-t)))
    (type $clip-t (record (field "archivo" string) (field "segundos" u32) (field "juego" (option string))))
    (export "clip" (type $clip (eq $clip-t)))
    (type $evento-t (variant
      (case "sesion-iniciada" $sesion)
      (case "sesion-terminada" $terminada)
      (case "consola" $cambio)
      (case "clip-guardado" $clip)
      (case "grabacion-iniciada")
      (case "grabacion-detenida" u32)))
    (export "evento" (type $evento (eq $evento-t)))))
  (alias export $tipos "evento" (type $evento-de-tipos))
  (import "evento" (type $evento (eq $evento-de-tipos)))
"#
        )
    }

    /// Un componente con las tres funciones del mundo. `cuerpo_evento` es el cuerpo (WAT) de
    /// `al-evento` en el módulo; `importes` y `usos` agregan importaciones al componente y al
    /// módulo.
    pub fn componente(cuerpo_iniciar: &str, cuerpo_evento: &str, importes: &str, usos: &str) -> String {
        let tipos = tipos();
        format!(
            r#"(component
  {tipos}
  {importes}
  (core module $m
    {usos}
    (memory (export "memory") 1)
    (global $tope (mut i32) (i32.const 1024))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      (local $r i32)
      (local.set $r (global.get $tope))
      (global.set $tope (i32.add (global.get $tope) (local.get 3)))
      (local.get $r))
    (func (export "iniciar") {cuerpo_iniciar})
    (func (export "al-evento") (param i32 i32 i32 i32 i32 i32 i32 i32) {cuerpo_evento})
    (func (export "al-cambiar-ajuste") (param i32 i32 i32 i32)))
  (core instance $i (instantiate $m))
  (func (export "iniciar") (canon lift (core func $i "iniciar")))
  (func (export "al-evento") (param "e" $evento)
    (canon lift (core func $i "al-evento") (memory $i "memory") (realloc (func $i "realloc"))))
  (func (export "al-cambiar-ajuste") (param "clave" string) (param "valor" string)
    (canon lift (core func $i "al-cambiar-ajuste") (memory $i "memory") (realloc (func $i "realloc"))))
)"#
        )
    }

    /// El componente más simple: no hace nada.
    pub fn vacio() -> Vec<u8> {
        wat::parse_str(componente("", "", "", "")).expect("WAT de prueba")
    }

    /// Uno que importa `nombre` (una función sin parámetros) y la llama al iniciar.
    pub fn que_importa(nombre: &str) -> Vec<u8> {
        let importes = format!(
            r#"(import "{nombre}" (instance $imp (export "f" (func))))
  (core func $f (canon lower (func $imp "f")))
  (core instance $imps (export "f" (func $f)))"#
        );
        let texto = componente("(call $f)", "", &importes, r#"(import "imp" "f" (func $f))"#)
            .replace("(instantiate $m)", "(instantiate $m (with \"imp\" (instance $imps)))");
        wat::parse_str(texto).expect("WAT de prueba")
    }
}

#[cfg(test)]
mod tests {
    use super::pruebas::*;
    use super::*;

    #[test]
    fn un_componente_bueno() {
        let info = revisar(&vacio()).unwrap();
        // Los tipos del mundo, como un componente del SDK.
        assert_eq!(info.importa, [Interfaz::Tipos]);
        assert!(con_capacidades(&info, &[]).is_ok());
    }

    #[test]
    fn no_es_un_componente() {
        assert_eq!(revisar(b""), Err(ErrorCodigo::NoEsComponente));
        // Un módulo suelto (versión 1), no un componente.
        let modulo = wat::parse_str("(module)").unwrap();
        assert_eq!(revisar(&modulo), Err(ErrorCodigo::NoEsComponente));
        // Lo que deja wasmtime al compilar (un ELF): nunca se acepta.
        assert_eq!(revisar(b"\x7fELF\x02\x01\x01\0rest"), Err(ErrorCodigo::NoEsComponente));
        // La cabecera sola, cortado.
        assert!(matches!(revisar(&CABECERA[..]), Ok(_) | Err(ErrorCodigo::FaltaExport(_))));
        let mut cortado = vacio();
        cortado.truncate(cortado.len() / 2);
        assert!(matches!(revisar(&cortado), Err(ErrorCodigo::Invalido(_))));
    }

    /// `evento` llega suelto, como un tipo igual al de `tipos`; nada más puede llegar así.
    #[test]
    fn los_tipos_del_mundo_van_sueltos() {
        let bueno = componente("", "", "", "");
        let suelto = r#"(import "evento" (type $evento (eq $evento-de-tipos)))"#;
        assert!(bueno.contains(suelto));
        let otro = bueno.replace(suelto, r#"(import "otro" (type $evento (eq $evento-de-tipos)))"#);
        assert_eq!(revisar(&wat::parse_str(otro).unwrap()), Err(ErrorCodigo::ImportaDesconocido("otro".into())));
        // Un recurso abstracto con ese nombre: no es un tipo del mundo.
        let recurso = bueno
            .replace(r#"(type $evento-de-tipos)"#, r#"(type $evento)"#)
            .replace(suelto, r#"(import "evento" (type (sub resource)))"#);
        assert_eq!(
            revisar(&wat::parse_str(recurso).unwrap()),
            Err(ErrorCodigo::ImportaDesconocido("evento".into()))
        );
    }

    #[test]
    fn solo_importa_lo_del_mundo() {
        let p = marca::PAQUETE_WIT;
        let info = revisar(&que_importa(&format!("{p}/avisos@0.1.0"))).unwrap();
        assert_eq!(info.importa, [Interfaz::Tipos, Interfaz::Avisos]);
        assert_eq!(
            con_capacidades(&info, &[]),
            Err(ErrorCodigo::SinCapacidad { interfaz: "avisos", capacidad: Capacidad::Notificar })
        );
        assert!(con_capacidades(&info, &[Capacidad::Notificar]).is_ok());
        for nombre in [
            "wasi:cli/environment@0.2.0".to_owned(),
            "wasi:filesystem/types@0.2.0".to_owned(),
            "wasi:sockets/tcp@0.2.0".to_owned(),
            "wasi:http/outgoing-handler@0.2.0".to_owned(),
            format!("{p}/red@0.1.0"),
            format!("{p}/secretos@0.1.0"),
            format!("{p}/mando@0.1.0"),
            "otro:paquete/avisos@0.1.0".to_owned(),
            "avisos".to_owned(),
        ] {
            assert_eq!(
                revisar(&que_importa(&nombre)),
                Err(ErrorCodigo::ImportaDesconocido(nombre.clone())),
                "{nombre}"
            );
        }
        for version in ["0.2.0", "0.1.1", "1.0.0", "0.0.9", "0.1.0-rc.1"] {
            assert_eq!(
                revisar(&que_importa(&format!("{p}/avisos@{version}"))),
                Err(ErrorCodigo::MundoDistinto(version.into())),
                "{version}"
            );
        }
    }

    #[test]
    fn exporta_lo_del_mundo() {
        let sin = componente("", "", "", "").replace(
            r#"(func (export "iniciar") (canon lift (core func $i "iniciar")))"#,
            "",
        );
        assert_eq!(revisar(&wat::parse_str(sin).unwrap()), Err(ErrorCodigo::FaltaExport("iniciar")));
    }

    #[test]
    fn sin_hilos_ni_memoria_compartida() {
        let texto = componente("", "", "", "").replace(
            r#"(memory (export "memory") 1)"#,
            r#"(memory (export "memory") 1 2 shared)"#,
        );
        assert!(matches!(revisar(&wat::parse_str(texto).unwrap()), Err(ErrorCodigo::Invalido(_))));
    }

    /// Bytes al azar a partir de uno bueno: nunca hace caer a la app.
    #[test]
    fn bytes_al_azar_no_lo_rompen() {
        let bueno = vacio();
        let mut semilla = 0x1234_5678_9abc_def0u64;
        let mut azar = move || {
            semilla ^= semilla << 13;
            semilla ^= semilla >> 7;
            semilla ^= semilla << 17;
            semilla
        };
        for _ in 0..3000 {
            let mut b = bueno.clone();
            for _ in 0..(1 + azar() % 8) {
                let i = (azar() as usize) % b.len();
                b[i] = azar() as u8;
            }
            if azar() % 5 == 0 {
                let n = (azar() as usize) % b.len();
                b.truncate(n);
            }
            let _ = revisar(&b);
        }
    }

    /// El WIT es la frontera de seguridad: cada palabra que tiene está revisada en esta lista, y
    /// ninguna nombra secretos, cuentas, ajustes de la app, red, archivos, procesos ni entrada a
    /// la consola. Si el WIT cambia, esta prueba falla hasta que se revise a propósito.
    #[test]
    fn el_wit_solo_tiene_lo_permitido() {
        use std::collections::BTreeSet;
        const WIT: &str = include_str!("../../extension-sdk/wit/extension.wit");
        let sin_comentarios: String = WIT
            .lines()
            .map(|l| l.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("
");
        let (a, b, c) = MUNDO;
        assert!(
            sin_comentarios.contains(&format!("package {}@{a}.{b}.{c};", marca::PAQUETE_WIT)),
            "el paquete del WIT no es {}@{a}.{b}.{c}",
            marca::PAQUETE_WIT
        );
        let partir = |t: &str| -> Vec<String> {
            t.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'))
                // `->` deja un `-` suelto.
                .map(|w| w.trim_matches('-'))
                .filter(|w| !w.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let palabras: BTreeSet<String> = partir(&sin_comentarios).into_iter().collect();
        let mut permitidas: BTreeSet<String> = [
            // WIT
            "package", "interface", "world", "use", "import", "export", "func", "enum", "record",
            "variant", "option", "result", "list", "string", "u8", "u32", "_", "0", "1",
            // tipos
            "tipos", "consola", "ps5", "ps4", "xbox", "capturadora", "otra", "sesion", "nombre",
            "juego", "sesion-terminada", "segundos", "estado", "encendida", "reposo", "apagada",
            "desconocido", "cambio-de-consola", "clip", "archivo", "evento", "sesion-iniciada",
            "clip-guardado", "grabacion-iniciada", "grabacion-detenida",
            // avisos, almacen, ajustes, registro
            "avisos", "notificar", "titulo", "texto", "almacen", "fallo", "lleno", "clave-invalida",
            "valor-grande", "no-se-pudo", "guardar", "clave", "valor", "leer", "borrar", "claves",
            "ajustes", "registro", "escribir",
            // el mundo
            "extension", "iniciar", "al-evento", "e", "al-cambiar-ajuste",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        permitidas.extend(partir(marca::PAQUETE_WIT));
        let prohibidas = [
            // secretos y cuentas
            "token", "password", "contrasena", "secret", "secreto", "credential", "credencial",
            "pin", "psn", "regist", "registro-de-consola", "rp", "cuenta", "account", "dpapi",
            "keyring", "llavero", "obs", "websocket", "discord",
            // los ajustes de la app
            "settings", "ini", "perfil", "profile", "config", "configuracion",
            // red, archivos, procesos, reloj del sistema
            "wasi", "socket", "tcp", "udp", "http", "https", "url", "red", "network", "dns",
            "host", "ip", "mac", "filesystem", "path", "ruta", "carpeta", "directorio",
            "descriptor", "file", "abrir", "open", "proceso", "process", "exec", "env", "clock",
            "reloj", "random",
            // entrada a la consola, vídeo y audio
            "mando", "gamepad", "controller", "input", "entrada", "teclado", "keyboard",
            "boton", "button", "tecla", "raton", "mouse", "video", "audio", "microfono",
            "microphone",
        ];
        for p in &permitidas {
            for parte in p.split('-') {
                assert!(!prohibidas.contains(&parte), "la lista de permitidas tiene `{p}`");
            }
        }
        for w in &palabras {
            assert!(permitidas.contains(w), "palabra nueva en el WIT, sin revisar: `{w}`");
            for parte in w.split(['-', '_']) {
                assert!(!prohibidas.contains(&parte), "palabra prohibida en el WIT: `{w}`");
            }
        }
        // Las interfaces son justo las que conoce el validador, y el mundo exporta lo que pide.
        let interfaces: BTreeSet<String> = sin_comentarios
            .lines()
            .filter_map(|l| l.trim().strip_prefix("interface "))
            .map(|r| r.trim_end_matches(['{', ' ']).to_owned())
            .collect();
        let conocidas: BTreeSet<String> = Interfaz::TODAS.iter().map(|i| i.nombre().to_owned()).collect();
        assert_eq!(interfaces, conocidas);
        let exportadas: BTreeSet<String> = sin_comentarios
            .lines()
            .filter_map(|l| l.trim().strip_prefix("export "))
            .filter_map(|r| r.split(':').next())
            .map(|n| n.trim().to_owned())
            .collect();
        assert_eq!(exportadas, EXPORTA.iter().map(|e| e.to_string()).collect());
        let importadas: BTreeSet<String> = sin_comentarios
            .lines()
            .filter_map(|l| l.trim().strip_prefix("import "))
            .map(|r| r.trim_end_matches(';').trim().to_owned())
            .collect();
        let esperadas: BTreeSet<String> = Interfaz::TODAS
            .iter()
            .filter(|i| **i != Interfaz::Tipos)
            .map(|i| i.nombre().to_owned())
            .collect();
        assert_eq!(importadas, esperadas);
        // Lo único que el mundo toma suelto son los tipos que el validador deja importar así.
        let usados: BTreeSet<String> = sin_comentarios
            .lines()
            .filter_map(|l| l.trim().strip_prefix("use "))
            .flat_map(|r| {
                let nombres = r.strip_prefix("tipos.{").and_then(|r| r.strip_suffix("};"));
                let nombres = nombres.unwrap_or_else(|| panic!("`use` que no es de tipos: {r}"));
                nombres.split(',').map(|n| n.trim().to_owned()).collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(usados, TIPOS_DEL_MUNDO.iter().map(|t| t.to_string()).collect());
        // Ninguna interfaz da más que su capacidad (avisos, almacén y ajustes las piden).
        for i in Interfaz::TODAS {
            match i {
                Interfaz::Tipos | Interfaz::Registro => assert!(i.capacidad().is_none()),
                _ => assert!(i.capacidad().is_some_and(Capacidad::de_codigo)),
            }
        }
    }
}
