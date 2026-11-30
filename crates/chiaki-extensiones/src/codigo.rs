//! El código de una extensión (`extension.wasm`, fase 2): un componente de WebAssembly hecho
//! para el mundo WIT de las extensiones (`crates/extension-sdk/wit/extension.wit`).
//!
//! Aquí solo se comprueba, sin ejecutar ni compilar nada (eso lo hace `chiaki-extensiones-codigo`
//! en su propio hilo):
//!
//! - que sea un componente válido (con `wasmparser`, sin hilos, GC, excepciones ni memoria de
//!   64 bits);
//! - que solo importe interfaces del mundo de la app, de una versión que esta app sabe dar (nada de
//!   WASI ni de otros paquetes), y todas de la misma versión;
//! - que cada interfaz que importa esté pedida en `capacidades` (avisos → `notificar`, almacén →
//!   `almacen`, ajustes → `ajustes`, menú → `menu.stream`, HUD → `hud`);
//! - que exporte lo que su versión del mundo pide (`iniciar`, `al-evento`, `al-cambiar-ajuste` y,
//!   desde la 0.2, `al-comando`).
//!
//! La app da dos versiones del mundo ([`VersionMundo`]): la 0.1 (la de la fase 2, congelada en
//! `wit/v0.1/extension.wit`) y la 0.2 (la de ahora, con los comandos del menú del stream y los
//! widgets del HUD). Una extensión hecha para la 0.1 sigue funcionando igual.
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
/// Los tipos que el mundo toma de `tipos` (`use tipos.{evento};`). Un componente los importa
/// sueltos, como un tipo igual al de la interfaz: no traen nada que correr.
pub const TIPOS_DEL_MUNDO: [&str; 1] = ["evento"];

/// Cómo empieza un componente: `\0asm`, versión 0x0d y capa 1.
pub const CABECERA: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00];

/// Una versión del mundo WIT que da esta app. Cada una es una serie 0.x: un componente hecho para
/// `0.2.0` pide `@0.2.0` en todo lo que importa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VersionMundo {
    /// La de la fase 2 (`wit/v0.1/extension.wit`, congelada).
    V0_1,
    /// La de ahora (`wit/extension.wit`): suma los comandos del menú del stream y el HUD.
    V0_2,
}

impl VersionMundo {
    pub const TODAS: [VersionMundo; 2] = [VersionMundo::V0_1, VersionMundo::V0_2];
    /// La que usa el SDK.
    pub const ULTIMA: VersionMundo = VersionMundo::V0_2;

    pub fn numeros(self) -> (u64, u64, u64) {
        match self {
            VersionMundo::V0_1 => (0, 1, 0),
            VersionMundo::V0_2 => (0, 2, 0),
        }
    }

    /// `0.1.0`, `0.2.0`.
    pub fn texto(self) -> &'static str {
        match self {
            VersionMundo::V0_1 => "0.1.0",
            VersionMundo::V0_2 => "0.2.0",
        }
    }

    /// La versión de `v` (`0.2.0`) si es una que da esta app: la misma serie y no más nueva.
    pub fn de(v: &str) -> Option<VersionMundo> {
        let v = semver::Version::parse(v).ok()?;
        if !v.pre.is_empty() {
            return None;
        }
        Self::TODAS.into_iter().find(|m| {
            let (a, b, c) = m.numeros();
            v.major == a && v.minor == b && v.patch <= c
        })
    }

    /// Las funciones que exporta un componente de esta versión (todas son obligatorias; el SDK
    /// pone las que la extensión no usa).
    pub fn exporta(self) -> &'static [&'static str] {
        match self {
            VersionMundo::V0_1 => &["iniciar", "al-evento", "al-cambiar-ajuste"],
            VersionMundo::V0_2 => &["iniciar", "al-evento", "al-cambiar-ajuste", "al-comando"],
        }
    }

    /// Las interfaces que tiene esta versión.
    pub fn interfaces(self) -> impl Iterator<Item = Interfaz> {
        Interfaz::TODAS.into_iter().filter(move |i| i.desde() <= self)
    }
}

/// Las versiones que da esta app, para los mensajes (`0.1.0 and 0.2.0`).
pub fn versiones_que_se_dan() -> String {
    VersionMundo::TODAS.map(VersionMundo::texto).join(" and ")
}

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
    /// Los comandos del menú del stream (desde la 0.2).
    Menu,
    /// Los widgets del HUD del stream (desde la 0.2).
    Hud,
}

impl Interfaz {
    pub const TODAS: [Interfaz; 7] = [
        Interfaz::Tipos,
        Interfaz::Avisos,
        Interfaz::Almacen,
        Interfaz::Ajustes,
        Interfaz::Registro,
        Interfaz::Menu,
        Interfaz::Hud,
    ];

    /// El nombre en el WIT.
    pub fn nombre(self) -> &'static str {
        match self {
            Interfaz::Tipos => "tipos",
            Interfaz::Avisos => "avisos",
            Interfaz::Almacen => "almacen",
            Interfaz::Ajustes => "ajustes",
            Interfaz::Registro => "registro",
            Interfaz::Menu => "menu",
            Interfaz::Hud => "hud",
        }
    }

    /// La capacidad que hay que pedir para importarla (`None`: ninguna).
    pub fn capacidad(self) -> Option<Capacidad> {
        match self {
            Interfaz::Tipos | Interfaz::Registro => None,
            Interfaz::Avisos => Some(Capacidad::Notificar),
            Interfaz::Almacen => Some(Capacidad::Almacen),
            Interfaz::Ajustes => Some(Capacidad::Ajustes),
            Interfaz::Menu => Some(Capacidad::MenuStream),
            Interfaz::Hud => Some(Capacidad::Hud),
        }
    }

    /// La primera versión del mundo que la tiene.
    pub fn desde(self) -> VersionMundo {
        match self {
            Interfaz::Menu | Interfaz::Hud => VersionMundo::V0_2,
            _ => VersionMundo::V0_1,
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
    /// La versión del mundo de lo que importa (`None` si no importa nada del mundo: entonces vale
    /// la del manifiesto).
    pub mundo: Option<VersionMundo>,
    /// Las funciones del mundo que exporta, en orden.
    pub exporta: Vec<&'static str>,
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
    /// Está hecho para una versión del mundo que esta app no da, o mezcla versiones, o no es la
    /// que dice el manifiesto.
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
                "{ARCHIVO} is made for interface version {v} (this app provides {}, and the \
                 manifest has to say the same)",
                versiones_que_se_dan()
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

/// Todas las funciones que exporta alguna versión del mundo.
fn export_conocido(nombre: &str) -> Option<&'static str> {
    VersionMundo::ULTIMA.exporta().iter().copied().find(|e| *e == nombre)
}

/// Comprueba el código y dice qué importa y para qué versión del mundo es. No mira las
/// capacidades (ver [`con_capacidades`]) ni el manifiesto (ver [`para_mundo`]).
pub fn revisar(bytes: &[u8]) -> Result<InfoCodigo, ErrorCodigo> {
    if !bytes.starts_with(&CABECERA) {
        return Err(ErrorCodigo::NoEsComponente);
    }
    Validator::new_with_features(propuestas())
        .validate_all(bytes)
        .map_err(|e| ErrorCodigo::Invalido(e.to_string()))?;
    let mut importa = Vec::new();
    let mut mundo: Option<VersionMundo> = None;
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
                    let Some(v) = VersionMundo::de(version) else {
                        return Err(ErrorCodigo::MundoDistinto(version.to_owned()));
                    };
                    // Todo de la misma versión.
                    if mundo.is_some_and(|m| m != v) {
                        return Err(ErrorCodigo::MundoDistinto(version.to_owned()));
                    }
                    mundo = Some(v);
                    // Una interfaz de una versión que no la tiene (`menu@0.1.0`) no existe.
                    if i.desde() > v {
                        return Err(ErrorCodigo::ImportaDesconocido(nombre.to_owned()));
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
                        if let Some(e) = export_conocido(export.name.name) {
                            if !exporta.contains(&e) {
                                exporta.push(e);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // Lo que pide su versión (si no importa nada del mundo, al menos lo de la primera; el resto
    // lo mira `para_mundo` con la del manifiesto).
    let pide = mundo.unwrap_or(VersionMundo::V0_1).exporta();
    if let Some(falta) = pide.iter().copied().find(|e| !exporta.contains(e)) {
        return Err(ErrorCodigo::FaltaExport(falta));
    }
    importa.sort();
    exporta.sort();
    Ok(InfoCodigo { importa, mundo, exporta })
}

/// Comprueba que el código sea para la versión del mundo que dice el manifiesto (`version`) y que
/// exporte lo que esa versión pide.
pub fn para_mundo(info: &InfoCodigo, version: VersionMundo) -> Result<(), ErrorCodigo> {
    if let Some(m) = info.mundo {
        if m != version {
            return Err(ErrorCodigo::MundoDistinto(m.texto().to_owned()));
        }
    }
    if let Some(falta) = version.exporta().iter().copied().find(|e| !info.exporta.contains(e)) {
        return Err(ErrorCodigo::FaltaExport(falta));
    }
    Ok(())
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

    /// Los tipos del mundo `version`, importados de `tipos` como lo hace un componente hecho con el
    /// SDK (son iguales en la 0.1 y la 0.2).
    pub fn tipos_de(version: &str) -> String {
        let p = crate::marca::PAQUETE_WIT;
        format!(
            r#"
  (import "{p}/tipos@{version}" (instance $tipos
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

    /// Un componente con las tres funciones del mundo 0.1. `cuerpo_evento` es el cuerpo (WAT) de
    /// `al-evento` en el módulo; `importes` y `usos` agregan importaciones al componente y al
    /// módulo.
    pub fn componente(cuerpo_iniciar: &str, cuerpo_evento: &str, importes: &str, usos: &str) -> String {
        componente_de("0.1.0", cuerpo_iniciar, cuerpo_evento, importes, usos)
    }

    /// Lo mismo para el mundo `version`: desde la 0.2, con `al-comando`.
    pub fn componente_de(
        version: &str,
        cuerpo_iniciar: &str,
        cuerpo_evento: &str,
        importes: &str,
        usos: &str,
    ) -> String {
        let tipos = tipos_de(version);
        let (comando_modulo, comando) = if version == "0.1.0" {
            ("", "")
        } else {
            (
                r#"(func (export "al-comando") (param i32 i32))"#,
                r#"(func (export "al-comando") (param "comando" string)
    (canon lift (core func $i "al-comando") (memory $i "memory") (realloc (func $i "realloc"))))"#,
            )
        };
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
    (func (export "al-cambiar-ajuste") (param i32 i32 i32 i32))
    {comando_modulo})
  (core instance $i (instantiate $m))
  (func (export "iniciar") (canon lift (core func $i "iniciar")))
  (func (export "al-evento") (param "e" $evento)
    (canon lift (core func $i "al-evento") (memory $i "memory") (realloc (func $i "realloc"))))
  (func (export "al-cambiar-ajuste") (param "clave" string) (param "valor" string)
    (canon lift (core func $i "al-cambiar-ajuste") (memory $i "memory") (realloc (func $i "realloc"))))
  {comando}
)"#
        )
    }

    /// El componente más simple: no hace nada.
    pub fn vacio() -> Vec<u8> {
        wat::parse_str(componente("", "", "", "")).expect("WAT de prueba")
    }

    /// El más simple del mundo 0.2.
    pub fn vacio_02() -> Vec<u8> {
        wat::parse_str(componente_de("0.2.0", "", "", "", "")).expect("WAT de prueba")
    }

    /// Uno del mundo 0.1 que importa `nombre` (una función sin parámetros) y la llama al
    /// iniciar.
    pub fn que_importa(nombre: &str) -> Vec<u8> {
        que_importa_de("0.1.0", nombre)
    }

    /// Lo mismo, del mundo `version`.
    pub fn que_importa_de(version: &str, nombre: &str) -> Vec<u8> {
        let importes = format!(
            r#"(import "{nombre}" (instance $imp (export "f" (func))))
  (core func $f (canon lower (func $imp "f")))
  (core instance $imps (export "f" (func $f)))"#
        );
        let texto = componente_de(version, "(call $f)", "", &importes, r#"(import "imp" "f" (func $f))"#)
            .replace("(instantiate $m)", "(instantiate $m (with \"imp\" (instance $imps)))");
        wat::parse_str(texto).expect("WAT de prueba")
    }
}

#[cfg(test)]
mod tests {
    use super::pruebas::*;
    use super::*;

    /// La huella del WIT 0.1 (ver `la_version_0_1_esta_congelada`).
    const HUELLA_0_1: u64 = 0x0415_3aaf_a770_7712;

    #[test]
    fn un_componente_bueno() {
        let info = revisar(&vacio()).unwrap();
        // Los tipos del mundo, como un componente del SDK.
        assert_eq!(info.importa, [Interfaz::Tipos]);
        assert_eq!(info.mundo, Some(VersionMundo::V0_1));
        assert!(con_capacidades(&info, &[]).is_ok());
        assert!(para_mundo(&info, VersionMundo::V0_1).is_ok());
        // Uno de la 0.2, con `al-comando`.
        let info = revisar(&vacio_02()).unwrap();
        assert_eq!(info.mundo, Some(VersionMundo::V0_2));
        assert!(info.exporta.contains(&"al-comando"));
        assert!(para_mundo(&info, VersionMundo::V0_2).is_ok());
    }

    #[test]
    fn versiones_del_mundo() {
        assert_eq!(VersionMundo::de("0.1.0"), Some(VersionMundo::V0_1));
        assert_eq!(VersionMundo::de("0.2.0"), Some(VersionMundo::V0_2));
        for no in ["0.1.1", "0.2.1", "0.3.0", "1.0.0", "0.0.9", "0.2.0-rc.1", "x", ""] {
            assert_eq!(VersionMundo::de(no), None, "{no}");
        }
        assert_eq!(VersionMundo::ULTIMA, *VersionMundo::TODAS.last().unwrap());
        for v in VersionMundo::TODAS {
            assert_eq!(VersionMundo::de(v.texto()), Some(v));
            // Cada versión exporta lo de la anterior y tiene sus interfaces.
            assert!(VersionMundo::V0_1.exporta().iter().all(|e| v.exporta().contains(e)));
        }
        assert_eq!(VersionMundo::V0_1.interfaces().count(), 5);
        assert_eq!(VersionMundo::V0_2.interfaces().count(), 7);
    }

    /// Lo de la 0.2 (el menú y el HUD) solo existe en la 0.2, con su capacidad, y el código
    /// tiene que ser de la versión que dice el manifiesto.
    #[test]
    fn el_menu_y_el_hud_son_de_la_0_2() {
        let p = marca::PAQUETE_WIT;
        for (interfaz, i, c) in [
            ("menu", Interfaz::Menu, Capacidad::MenuStream),
            ("hud", Interfaz::Hud, Capacidad::Hud),
        ] {
            let info = revisar(&que_importa_de("0.2.0", &format!("{p}/{interfaz}@0.2.0"))).unwrap();
            assert_eq!(info.importa, [Interfaz::Tipos, i]);
            assert_eq!(
                con_capacidades(&info, &[]),
                Err(ErrorCodigo::SinCapacidad { interfaz: i.nombre(), capacidad: c })
            );
            assert!(con_capacidades(&info, &[c]).is_ok());
            // En la 0.1 no existe.
            let nombre = format!("{p}/{interfaz}@0.1.0");
            assert_eq!(revisar(&que_importa(&nombre)), Err(ErrorCodigo::ImportaDesconocido(nombre)));
        }
        // Mezclar versiones no vale (ni en un sentido ni en el otro).
        assert_eq!(
            revisar(&que_importa(&format!("{p}/hud@0.2.0"))),
            Err(ErrorCodigo::MundoDistinto("0.2.0".into()))
        );
        assert_eq!(
            revisar(&que_importa_de("0.2.0", &format!("{p}/avisos@0.1.0"))),
            Err(ErrorCodigo::MundoDistinto("0.1.0".into()))
        );
        // El código tiene que ser de la versión del manifiesto.
        let de_01 = revisar(&vacio()).unwrap();
        let de_02 = revisar(&vacio_02()).unwrap();
        assert_eq!(para_mundo(&de_01, VersionMundo::V0_2), Err(ErrorCodigo::MundoDistinto("0.1.0".into())));
        assert_eq!(para_mundo(&de_02, VersionMundo::V0_1), Err(ErrorCodigo::MundoDistinto("0.2.0".into())));
        // Uno de la 0.2 sin `al-comando` no vale.
        let sin = componente_de("0.2.0", "", "", "", "").replace(
            r#"(func (export "al-comando") (param "comando" string)"#,
            r#"(func (export "otra-cosa") (param "comando" string)"#,
        );
        assert_eq!(revisar(&wat::parse_str(sin).unwrap()), Err(ErrorCodigo::FaltaExport("al-comando")));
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
        // Con los tipos de la 0.1: otra versión (aunque sea una que la app da) no vale.
        for version in ["0.2.0", "0.1.1", "0.3.0", "1.0.0", "0.0.9", "0.1.0-rc.1"] {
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

    /// Los dos WIT que da la app: el de ahora y el de la 0.1, congelado.
    const WITS: [(VersionMundo, &str); 2] = [
        (VersionMundo::V0_1, include_str!("../../extension-sdk/wit/v0.1/extension.wit")),
        (VersionMundo::V0_2, include_str!("../../extension-sdk/wit/extension.wit")),
    ];

    /// El WIT sin comentarios y con finales de línea `\n`.
    fn sin_comentarios(wit: &str) -> String {
        wit.lines()
            .map(|l| l.split("//").next().unwrap_or("").trim_end())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// La 0.1 no cambia nunca (las extensiones hechas para ella siguen funcionando igual): si
    /// esta prueba falla, la 0.1 se tocó por error. Lo nuevo va en una versión nueva.
    #[test]
    fn la_version_0_1_esta_congelada() {
        // FNV-1a de 64 bits del WIT sin comentarios.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in sin_comentarios(WITS[0].1).bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        assert_eq!(h, HUELLA_0_1, "el WIT 0.1 cambió: {h:#x}");
    }

    /// El WIT es la frontera de seguridad: cada palabra que tiene está revisada en esta lista, y
    /// ninguna nombra secretos, cuentas, ajustes de la app, red, archivos, procesos ni entrada a
    /// la consola. Si el WIT cambia, esta prueba falla hasta que se revise a propósito. Vale para
    /// las dos versiones que da la app.
    #[test]
    fn el_wit_solo_tiene_lo_permitido() {
        use std::collections::BTreeSet;
        let partir = |t: &str| -> Vec<String> {
            t.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'))
                // `->` deja un `-` suelto.
                .map(|w| w.trim_matches('-'))
                .filter(|w| !w.is_empty())
                .map(str::to_owned)
                .collect()
        };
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
            // 0.2: el menú del stream y el HUD (solo textos y números que la app dibuja)
            "2", "bool", "f64", "menu", "comando", "poner-valor", "activar", "activo", "hud",
            "widget", "poner-texto", "poner-numero", "ocultar", "al-comando",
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
            // la interfaz de la app: la extensión no dibuja ni lee la pantalla
            "pixel", "imagen", "image", "pantalla", "screen", "captura", "ventana", "window",
        ];
        for p in &permitidas {
            for parte in p.split('-') {
                assert!(!prohibidas.contains(&parte), "la lista de permitidas tiene `{p}`");
            }
        }
        assert_eq!(WITS.map(|(v, _)| v), VersionMundo::TODAS, "falta el WIT de alguna versión");
        for (version, wit) in WITS {
            let sin_comentarios = sin_comentarios(wit);
            let (a, b, c) = version.numeros();
            assert!(
                sin_comentarios.contains(&format!("package {}@{a}.{b}.{c};", marca::PAQUETE_WIT)),
                "el paquete del WIT no es {}@{a}.{b}.{c}",
                marca::PAQUETE_WIT
            );
            let palabras: BTreeSet<String> = partir(&sin_comentarios).into_iter().collect();
            for w in &palabras {
                assert!(permitidas.contains(w), "{version:?}: palabra nueva en el WIT, sin revisar: `{w}`");
                for parte in w.split(['-', '_']) {
                    assert!(!prohibidas.contains(&parte), "{version:?}: palabra prohibida en el WIT: `{w}`");
                }
            }
            // Las interfaces son justo las que conoce el validador para esa versión, y el mundo
            // exporta lo que pide.
            let interfaces: BTreeSet<String> = sin_comentarios
                .lines()
                .filter_map(|l| l.trim().strip_prefix("interface "))
                .map(|r| r.trim_end_matches(['{', ' ']).to_owned())
                .collect();
            let conocidas: BTreeSet<String> = version.interfaces().map(|i| i.nombre().to_owned()).collect();
            assert_eq!(interfaces, conocidas, "{version:?}");
            let exportadas: BTreeSet<String> = sin_comentarios
                .lines()
                .filter_map(|l| l.trim().strip_prefix("export "))
                .filter_map(|r| r.split(':').next())
                .map(|n| n.trim().to_owned())
                .collect();
            assert_eq!(exportadas, version.exporta().iter().map(|e| e.to_string()).collect(), "{version:?}");
            let importadas: BTreeSet<String> = sin_comentarios
                .lines()
                .filter_map(|l| l.trim().strip_prefix("import "))
                .map(|r| r.trim_end_matches(';').trim().to_owned())
                .collect();
            let esperadas: BTreeSet<String> = version
                .interfaces()
                .filter(|i| *i != Interfaz::Tipos)
                .map(|i| i.nombre().to_owned())
                .collect();
            assert_eq!(importadas, esperadas, "{version:?}");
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
        }
        // Ninguna interfaz da más que su capacidad (avisos, almacén, ajustes, menú y HUD las
        // piden).
        for i in Interfaz::TODAS {
            match i {
                Interfaz::Tipos | Interfaz::Registro => assert!(i.capacidad().is_none()),
                _ => assert!(i.capacidad().is_some_and(Capacidad::de_codigo)),
            }
        }
        // Las capacidades nuevas solo existen desde la versión que trae su interfaz.
        for i in [Interfaz::Menu, Interfaz::Hud] {
            let c = i.capacidad().unwrap();
            assert_eq!(c.mundo_minimo(), Some(i.desde()), "{c:?}");
        }
    }
}
