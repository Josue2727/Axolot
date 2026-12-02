//! Pruebas del motor con componentes de verdad: el ejemplo de la guía (hecho con el SDK, mundo
//! 0.2), el mismo ejemplo hecho para la 0.1 (para ver que sigue corriendo) y componentes escritos
//! a mano en WAT que se portan mal (bucles sin fin, traps, memoria y pila sin límite,
//! importaciones que la app no da, comandos que no terminan, un HUD que cambia sin parar).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chiaki_extensiones::codigo::VersionMundo;
use chiaki_extensiones::instalar::{self, Origen};
use chiaki_extensiones::{paquete, registro, Capacidad};
use proptest::prelude::*;
use wasmtime::{Engine, Store};

use crate::almacen::Almacen;
use crate::eventos::{Consola, Evento, Sesion};
use crate::host::Datos;
use crate::motor::{self, Compartido, Instancia, Orden};
use crate::panel::{EstadoComando, Panel, ValorWidget};
use crate::{cache, Aviso, Estado, Motivo, Salidas};

const P: &str = chiaki_extensiones::marca::PAQUETE_WIT;

fn carpeta(nombre: &str) -> PathBuf {
    let c = std::env::temp_dir().join(format!(
        "axolot-motor-{}-{nombre}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&c).unwrap();
    c
}

/// El paquete del ejemplo de la guía.
fn ejemplo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/extensiones/ejemplo-codigo/paquete")
}

/// El ejemplo de la guía como era para el mundo 0.1 (la versión 1.0.0 del paquete).
fn ejemplo_0_1() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("pruebas/contador-0.1")
}

/// Los tipos del mundo `version`, importados como lo hace un componente del SDK.
fn tipos(version: &str) -> String {
    format!(
        r#"
  (import "{P}/tipos@{version}" (instance $tipos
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

/// Un componente del mundo 0.1 con estos cuerpos (WAT) para `iniciar` y `al-evento`. `importes`
/// y `usos` agregan importaciones al componente y al módulo; `con` se agrega al `instantiate`.
fn wat(iniciar: &str, evento: &str, importes: &str, usos: &str, con: &str) -> Vec<u8> {
    let tipos = tipos("0.1.0");
    let texto = format!(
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
    (func $recursiva (export "recursiva") (call $recursiva))
    (func (export "iniciar") {iniciar})
    (func (export "al-evento") (param i32 i32 i32 i32 i32 i32 i32 i32) {evento})
    (func (export "al-cambiar-ajuste") (param i32 i32 i32 i32)))
  (core instance $i (instantiate $m {con}))
  (func (export "iniciar") (canon lift (core func $i "iniciar")))
  (func (export "al-evento") (param "e" $evento)
    (canon lift (core func $i "al-evento") (memory $i "memory") (realloc (func $i "realloc"))))
  (func (export "al-cambiar-ajuste") (param "clave" string) (param "valor" string)
    (canon lift (core func $i "al-cambiar-ajuste") (memory $i "memory") (realloc (func $i "realloc"))))
)"#
    );
    ::wat::parse_str(texto).expect("WAT de prueba")
}

/// Los textos que usan los componentes de [`wat_02`], en su memoria: `(dirección, largo)`. El
/// comando `marcar` está en (16, 6).
mod dato {
    pub const N: (i32, i32) = (32, 1);
    pub const T: (i32, i32) = (40, 1);
    pub const B: (i32, i32) = (48, 1);
    pub const HOLA: (i32, i32) = (64, 4);
    pub const OTRO: (i32, i32) = (80, 4);
    /// Un carácter que da vuelta el texto (U+202E) y una `x`.
    pub const AL_REVES: (i32, i32) = (96, 4);
}

/// Un componente del mundo 0.2 que importa `menu` y `hud`, con estos cuerpos para `iniciar`,
/// `al-evento` y `al-comando`. En el módulo están `$poner-valor`, `$activar`, `$poner-texto`,
/// `$poner-numero` y `$ocultar`, y los textos de [`dato`].
fn wat_02(iniciar: &str, evento: &str, comando: &str) -> Vec<u8> {
    let tipos = tipos("0.2.0");
    let texto = format!(
        r#"(component
  {tipos}
  (import "{P}/menu@0.2.0" (instance $menu
    (export "poner-valor" (func (param "comando" string) (param "valor" string)))
    (export "activar" (func (param "comando" string) (param "activo" bool)))))
  (import "{P}/hud@0.2.0" (instance $hud
    (export "poner-texto" (func (param "widget" string) (param "texto" string)))
    (export "poner-numero" (func (param "widget" string) (param "valor" f64)))
    (export "ocultar" (func (param "widget" string)))))
  (core module $mem (memory (export "memory") 1))
  (core instance $mi (instantiate $mem))
  (core func $poner-valor (canon lower (func $menu "poner-valor") (memory $mi "memory")))
  (core func $activar (canon lower (func $menu "activar") (memory $mi "memory")))
  (core func $poner-texto (canon lower (func $hud "poner-texto") (memory $mi "memory")))
  (core func $poner-numero (canon lower (func $hud "poner-numero") (memory $mi "memory")))
  (core func $ocultar (canon lower (func $hud "ocultar") (memory $mi "memory")))
  (core instance $imps
    (export "poner-valor" (func $poner-valor))
    (export "activar" (func $activar))
    (export "poner-texto" (func $poner-texto))
    (export "poner-numero" (func $poner-numero))
    (export "ocultar" (func $ocultar)))
  (core module $m
    (import "mem" "memory" (memory 1))
    (import "imp" "poner-valor" (func $poner-valor (param i32 i32 i32 i32)))
    (import "imp" "activar" (func $activar (param i32 i32 i32)))
    (import "imp" "poner-texto" (func $poner-texto (param i32 i32 i32 i32)))
    (import "imp" "poner-numero" (func $poner-numero (param i32 i32 f64)))
    (import "imp" "ocultar" (func $ocultar (param i32 i32)))
    (data (i32.const 16) "marcar")
    (data (i32.const 32) "n")
    (data (i32.const 40) "t")
    (data (i32.const 48) "b")
    (data (i32.const 64) "hola")
    (data (i32.const 80) "otro")
    (data (i32.const 96) "\e2\80\aex")
    (global $tope (mut i32) (i32.const 1024))
    (global $veces (mut i32) (i32.const 0))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      (local $r i32)
      (local.set $r (global.get $tope))
      (global.set $tope (i32.add (global.get $tope) (local.get 3)))
      (local.get $r))
    (func (export "iniciar") {iniciar})
    (func (export "al-evento") (param i32 i32 i32 i32 i32 i32 i32 i32) {evento})
    (func (export "al-cambiar-ajuste") (param i32 i32 i32 i32))
    (func (export "al-comando") (param i32 i32) {comando}))
  (core instance $i (instantiate $m (with "mem" (instance $mi)) (with "imp" (instance $imps))))
  (func (export "iniciar") (canon lift (core func $i "iniciar")))
  (func (export "al-evento") (param "e" $evento)
    (canon lift (core func $i "al-evento") (memory $mi "memory") (realloc (func $i "realloc"))))
  (func (export "al-cambiar-ajuste") (param "clave" string) (param "valor" string)
    (canon lift (core func $i "al-cambiar-ajuste") (memory $mi "memory") (realloc (func $i "realloc"))))
  (func (export "al-comando") (param "comando" string)
    (canon lift (core func $i "al-comando") (memory $mi "memory") (realloc (func $i "realloc"))))
)"#
    );
    ::wat::parse_str(texto).expect("WAT de prueba (0.2)")
}

/// WAT que llama a `$poner-numero` con el widget `w` y el número `n`.
fn numero(w: (i32, i32), n: &str) -> String {
    format!("(call $poner-numero (i32.const {}) (i32.const {}) (f64.const {n}))", w.0, w.1)
}

/// WAT que llama a `$poner-texto` con el widget `w` y el texto `t`.
fn texto(w: (i32, i32), t: (i32, i32)) -> String {
    format!("(call $poner-texto (i32.const {}) (i32.const {}) (i32.const {}) (i32.const {}))", w.0, w.1, t.0, t.1)
}

/// El manifiesto de las pruebas de la 0.2: el comando `marcar` y los widgets `n` (número), `t`
/// (texto) y `b` (barra de 0 a 10).
const MENU_Y_HUD: &str = "\n[[comandos]]\nid = \"marcar\"\nnombre = \"Marcar\"\n\
    \n[[widgets]]\nid = \"n\"\ntipo = \"numero\"\nnombre = \"N\"\n\
    \n[[widgets]]\nid = \"t\"\ntipo = \"texto\"\nnombre = \"T\"\n\
    \n[[widgets]]\nid = \"b\"\ntipo = \"barra\"\nnombre = \"B\"\nmin = 0\nmax = 10\n";

/// Instala un componente del mundo 0.1 como extensión `id` en `base` y devuelve su carga.
fn instalar_wasm(base: &Path, id: &str, capacidades: &str, wasm: &[u8]) -> motor::Carga {
    instalar_wasm_de(base, id, "0.1.0", capacidades, "", wasm)
}

/// Instala un componente del mundo `version` como extensión `id` en `base`, con `resto` al final
/// del manifiesto, y devuelve su carga.
fn instalar_wasm_de(base: &Path, id: &str, version: &str, capacidades: &str, resto: &str, wasm: &[u8]) -> motor::Carga {
    let dir = carpeta(&format!("paquete-{id}"));
    std::fs::write(
        dir.join("extension.toml"),
        format!(
            "formato = 1\nid = \"{id}\"\nnombre = \"{id}\"\nversion = \"1.0.0\"\nautor = \"Alguien\"\n\
             licencia = \"MIT\"\nmundo = \"{P}@{version}\"\ncapacidades = [{capacidades}]\n{resto}"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("extension.wasm"), wasm).unwrap();
    let p = paquete::analizar_bytes(&paquete::empaquetar(&dir).unwrap()).unwrap();
    instalar::instalar_en(base, &p, Origen::Archivo).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    carga(base, id)
}

fn carga(base: &Path, id: &str) -> motor::Carga {
    let c = registro::cargar_de(base, false);
    crate::cargas_de(&c, base)
        .into_iter()
        .find(|c| c.id == id)
        .expect("la extensión debía estar activa y con código")
}

fn arrancar() -> Arc<Compartido> {
    let c = Arc::new(Compartido::default());
    motor::arrancar(c.clone()).unwrap();
    c
}

/// Espera (hasta 60 s: en debug compilar tarda) a que `id` quede en un estado que cumpla `f`.
fn esperar_estado(s: &Salidas, id: &str, f: impl Fn(&Estado) -> bool) -> Estado {
    let hasta = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(e) = s.estado(id) {
            if f(&e) {
                return e;
            }
        }
        assert!(Instant::now() < hasta, "{id}: estado {:?}", s.estado(id));
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Espera (hasta 60 s) a que el panel de `id` cumpla `f`.
fn esperar_panel(s: &Salidas, id: &str, f: impl Fn(&Panel) -> bool) -> Panel {
    let hasta = Instant::now() + Duration::from_secs(60);
    loop {
        let p = s.panel(id).unwrap_or_default();
        if f(&p) {
            return p;
        }
        assert!(Instant::now() < hasta, "{id}: panel {p:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Espera los avisos hasta tener `n` (o 60 s).
fn esperar_avisos(s: &Salidas, n: usize) -> Vec<Aviso> {
    let hasta = Instant::now() + Duration::from_secs(60);
    let mut v = Vec::new();
    while v.len() < n && Instant::now() < hasta {
        v.extend(s.tomar());
        std::thread::sleep(Duration::from_millis(20));
    }
    v
}

fn clip() -> Evento {
    Evento::ClipGuardado { archivo: r"C:\Videos\clip.mp4".into(), segundos: 30, juego: None }
}

fn sesion() -> Sesion {
    Sesion { consola: Consola::Ps5, nombre: "Sala".into(), juego: Some("GTA VI".into()) }
}

/// El ejemplo de la guía, instalado desde su carpeta: cuenta, avisa, guarda y lee sus ajustes,
/// muestra los clips en el HUD y vuelve a contar desde cero con su comando del menú.
#[test]
fn el_ejemplo_de_la_guia_corre() {
    let base = carpeta("ejemplo");
    let p = paquete::analizar_bytes(&paquete::empaquetar(&ejemplo()).unwrap()).unwrap();
    assert!(p.codigo.is_some());
    instalar::instalar_en(&base, &p, Origen::Archivo).unwrap();
    let id = "contador-de-clips";
    let c = arrancar();
    let carga = carga(&base, id);
    assert_eq!(carga.version, VersionMundo::V0_2);
    c.orden(Orden::Cargar(vec![carga]));
    esperar_estado(&c.salidas, id, |e| matches!(e, Estado::Corriendo));
    // Sin sesión: el comando en gris y el widget escondido.
    let p = esperar_panel(&c.salidas, id, |p| !p.comando("reiniciar").activo);
    assert!(p.widgets.is_empty());

    // Cada 5 clips, un aviso (el ajuste de entrada).
    c.evento(Evento::SesionIniciada(sesion()));
    for _ in 0..5 {
        c.evento(clip());
    }
    let avisos = esperar_avisos(&c.salidas, 1);
    let [Aviso::DeExtension(a)] = avisos.as_slice() else {
        panic!("{avisos:?}");
    };
    assert_eq!((a.id.as_str(), a.titulo.as_str()), (id, "5 clips"));
    assert!(a.texto.contains("5 clips en esta sesión (5 en total)"), "{}", a.texto);
    // En el HUD, 5; en el menú, «5 clips» y el comando se puede usar.
    let p = esperar_panel(&c.salidas, id, |p| p.widgets.get("clips") == Some(&ValorWidget::Numero(5.0)));
    assert_eq!(p.comando("reiniciar"), EstadoComando { valor: "5 clips".into(), activo: true });
    // El comando del menú: vuelve a 0 (y no avisa).
    c.orden(Orden::Comando { id: id.into(), comando: "reiniciar".into() });
    let p = esperar_panel(&c.salidas, id, |p| p.widgets.get("clips") == Some(&ValorWidget::Numero(0.0)));
    assert_eq!(p.comando("reiniciar"), EstadoComando { valor: "0 clips".into(), activo: false });
    // Y vuelve a contar (4: sin aviso).
    for _ in 0..4 {
        c.evento(clip());
    }
    esperar_panel(&c.salidas, id, |p| p.widgets.get("clips") == Some(&ValorWidget::Numero(4.0)));

    // Un ajuste que no vale se ignora; uno que vale llega a la extensión.
    c.orden(Orden::Ajuste { id: id.into(), clave: "idioma".into(), valor: "fr".into() });
    c.orden(Orden::Ajuste { id: id.into(), clave: "idioma".into(), valor: "en".into() });
    c.evento(Evento::SesionTerminada { sesion: sesion(), segundos: 3700 });
    let avisos = esperar_avisos(&c.salidas, 1);
    let [Aviso::DeExtension(a)] = avisos.as_slice() else {
        panic!("{avisos:?}");
    };
    assert_eq!(a.titulo, "Session over");
    assert_eq!(a.texto, "You played 1 h 01 min and saved 4 clips.");
    // Al terminar, el widget se esconde y el comando queda como de entrada pero en gris.
    let p = esperar_panel(&c.salidas, id, |p| p.widgets.is_empty());
    assert_eq!(p.comando("reiniciar"), EstadoComando { valor: String::new(), activo: false });

    // Lo que guardó quedó en su almacén.
    c.parar();
    std::thread::sleep(Duration::from_millis(300));
    let a = Almacen::abrir(&instalar::datos_en(&base, id));
    assert_eq!(a.claves(), ["clips.total", "segundos.total"]);
    assert_eq!(a.leer("clips.total"), Some(9u64.to_le_bytes().to_vec()));
    assert_eq!(a.leer("segundos.total"), Some(3700u64.to_le_bytes().to_vec()));
    // Y su código compilado, en la caché.
    assert!(std::fs::read_dir(instalar::cache_en(&base))
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with(&format!("{id}."))));
    // Al pararse el motor, no queda nada suyo en el stream.
    assert_eq!(c.salidas.panel(id), None);
    borrar(&base);
}

/// Una extensión hecha para el mundo 0.1 (el ejemplo como era en la fase 2) sigue corriendo con
/// la versión 0.1, y no puede usar el menú ni el HUD aunque los pida.
#[test]
fn una_extension_de_la_0_1_sigue_corriendo() {
    let base = carpeta("de-la-0-1");
    let p = paquete::analizar_bytes(&paquete::empaquetar(&ejemplo_0_1()).unwrap()).unwrap();
    assert_eq!(p.manifiesto.version.to_string(), "1.0.0");
    assert_eq!(p.manifiesto.version_mundo(), Some(VersionMundo::V0_1));
    instalar::instalar_en(&base, &p, Origen::Archivo).unwrap();
    let id = "contador-de-clips";
    let c = arrancar();
    let carga = carga(&base, id);
    assert_eq!(carga.version, VersionMundo::V0_1);
    c.orden(Orden::Cargar(vec![carga]));
    esperar_estado(&c.salidas, id, |e| matches!(e, Estado::Corriendo));
    c.evento(Evento::SesionIniciada(sesion()));
    for _ in 0..5 {
        c.evento(clip());
    }
    let avisos = esperar_avisos(&c.salidas, 1);
    assert!(matches!(avisos.as_slice(), [Aviso::DeExtension(a)] if a.titulo == "5 clips"), "{avisos:?}");
    // Un comando para ella no hace nada (la 0.1 no tiene `al-comando`).
    c.orden(Orden::Comando { id: id.into(), comando: "reiniciar".into() });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(c.salidas.estado(id), Some(Estado::Corriendo));
    assert_eq!(c.salidas.panel(id), None);
    // El enlazador de la 0.1 no tiene el menú ni el HUD, ni aunque se pidan.
    let engine = Engine::new(&motor::configuracion()).unwrap();
    let comp = wasmtime::component::Component::new(&engine, wat_02("", "", "")).unwrap();
    let linker = motor::enlazador(&engine, VersionMundo::V0_1, &[Capacidad::MenuStream, Capacidad::Hud]).unwrap();
    let datos = Datos::new("x".into(), "x".into(), None, Default::default(), Arc::new(Salidas::default()));
    let mut store = Store::new(&engine, datos);
    store.set_epoch_deadline(1_000);
    assert!(Instancia::instanciar(&mut store, &comp, &linker, VersionMundo::V0_2).is_err());
    c.parar();
    borrar(&base);
}

/// El menú y el HUD de una extensión de la 0.2: solo cambia lo que declaró y del tipo que es, los
/// números quedan en su rango, los textos cortados y sin caracteres raros, y un comando en gris
/// o que no declaró no le llega.
#[test]
fn el_menu_y_el_hud_solo_muestran_lo_declarado() {
    let base = carpeta("menu-hud");
    let iniciar = format!("{}\n{}", numero(dato::N, "1"), texto(dato::T, dato::HOLA));
    let comando = [
        // Cuenta las veces y pone el número en `n`.
        "(global.set $veces (i32.add (global.get $veces) (i32.const 1)))".to_owned(),
        "(call $poner-numero (i32.const 32) (i32.const 1) (f64.convert_i32_u (global.get $veces)))".to_owned(),
        // Lo que se ignora: un widget que no declaró, NaN, un texto en un número, un número en
        // un texto, un comando que no declaró.
        numero(dato::OTRO, "5"),
        numero(dato::N, "nan"),
        texto(dato::N, dato::HOLA),
        numero(dato::T, "1"),
        "(call $activar (i32.const 80) (i32.const 4) (i32.const 0))".to_owned(),
        // La barra se acota a 10; el texto pierde el carácter que lo da vuelta.
        numero(dato::B, "99"),
        texto(dato::T, dato::AL_REVES),
        // El valor del comando y en gris.
        "(call $poner-valor (i32.const 16) (i32.const 6) (i32.const 64) (i32.const 4))".to_owned(),
        "(call $activar (i32.const 16) (i32.const 6) (i32.const 0))".to_owned(),
    ]
    .join("\n");
    let carga = instalar_wasm_de(&base, "menu-hud", "0.2.0", "\"menu.stream\", \"hud\"", MENU_Y_HUD, &wat_02(&iniciar, "", &comando));
    let c = arrancar();
    c.orden(Orden::Cargar(vec![carga]));
    esperar_estado(&c.salidas, "menu-hud", |e| matches!(e, Estado::Corriendo));
    let p = esperar_panel(&c.salidas, "menu-hud", |p| !p.widgets.is_empty());
    assert_eq!(p.widgets["n"], ValorWidget::Numero(1.0));
    assert_eq!(p.widgets["t"], ValorWidget::Texto("hola".into()));
    assert!(p.comandos.is_empty());

    // Un comando que no declaró no llega.
    c.orden(Orden::Comando { id: "menu-hud".into(), comando: "otro".into() });
    c.orden(Orden::Comando { id: "menu-hud".into(), comando: "marcar".into() });
    let p = esperar_panel(&c.salidas, "menu-hud", |p| !p.comandos.is_empty());
    assert_eq!(p.widgets["n"], ValorWidget::Numero(1.0), "solo una vez");
    assert_eq!(p.widgets["b"], ValorWidget::Numero(10.0));
    assert_eq!(p.widgets["t"], ValorWidget::Texto("x".into()));
    assert_eq!(p.comando("marcar"), EstadoComando { valor: "hola".into(), activo: false });
    assert_eq!(p.widgets.len(), 3);
    // En gris: no le llega (`n` sigue en 1).
    c.orden(Orden::Comando { id: "menu-hud".into(), comando: "marcar".into() });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(c.salidas.panel("menu-hud").unwrap().widgets["n"], ValorWidget::Numero(1.0));
    assert_eq!(c.salidas.estado("menu-hud"), Some(Estado::Corriendo));
    c.parar();
    borrar(&base);
}

/// Un comando que no termina se corta al segundo, sin que la app espere: lo que cambió en esa
/// llamada no se publica, lo de antes queda, y a los 3 cortes se detiene y su HUD desaparece.
#[test]
fn un_comando_que_no_termina_se_corta() {
    let base = carpeta("comando-lento");
    let comando = format!("{}\n(loop $l (br $l))", numero(dato::N, "5"));
    let carga = instalar_wasm_de(
        &base,
        "lento",
        "0.2.0",
        "\"menu.stream\", \"hud\"",
        MENU_Y_HUD,
        &wat_02(&numero(dato::N, "1"), "", &comando),
    );
    let c = arrancar();
    c.orden(Orden::Cargar(vec![carga]));
    esperar_estado(&c.salidas, "lento", |e| matches!(e, Estado::Corriendo));
    esperar_panel(&c.salidas, "lento", |p| p.widgets.get("n") == Some(&ValorWidget::Numero(1.0)));
    let desde = Instant::now();
    for _ in 0..3 {
        c.orden(Orden::Comando { id: "lento".into(), comando: "marcar".into() });
    }
    // Pedirlo no espera, y los clics de más mientras espera no se juntan.
    assert!(desde.elapsed() < Duration::from_millis(50));
    assert!(c.ordenes_pendientes() <= 1, "{}", c.ordenes_pendientes());
    // Después del primer corte sigue (con lo de antes: el 5 no llegó).
    let hasta = Instant::now() + Duration::from_secs(30);
    while desde.elapsed() < Duration::from_millis(1100) && Instant::now() < hasta {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(c.salidas.panel("lento").unwrap().widgets["n"], ValorWidget::Numero(1.0));
    // Al tercer corte se detiene.
    while c.salidas.estado("lento") == Some(Estado::Corriendo) && Instant::now() < hasta {
        if c.ordenes_pendientes() == 0 {
            c.orden(Orden::Comando { id: "lento".into(), comando: "marcar".into() });
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(c.salidas.estado("lento"), Some(Estado::Detenida(Motivo::Lenta)));
    assert_eq!(c.salidas.panel("lento"), None);
    c.parar();
    borrar(&base);
}

/// Un HUD que cambia sin parar: la interfaz recibe un cambio por llamada (no uno por cada
/// `poner-numero`), con el último valor.
#[test]
fn un_hud_que_cambia_sin_parar() {
    let base = carpeta("spam");
    // 2 000 numbers in one event: well inside the 100 ms deadline even in a debug build on a
    // slow CI machine (20 000 went over it on Arch).
    let evento = "(local $i i32)
      (loop $l
        (call $poner-numero (i32.const 32) (i32.const 1) (f64.convert_i32_u (local.get $i)))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br_if $l (i32.lt_u (local.get $i) (i32.const 2000))))";
    let carga = instalar_wasm_de(
        &base,
        "spam",
        "0.2.0",
        "\"eventos.grabacion\", \"menu.stream\", \"hud\"",
        MENU_Y_HUD,
        &wat_02("", evento, ""),
    );
    let c = arrancar();
    c.orden(Orden::Cargar(vec![carga]));
    esperar_estado(&c.salidas, "spam", |e| matches!(e, Estado::Corriendo));
    let antes = c.salidas.cambios_panel.load(std::sync::atomic::Ordering::Relaxed);
    c.evento(Evento::GrabacionIniciada);
    let p = esperar_panel(&c.salidas, "spam", |p| !p.widgets.is_empty());
    assert_eq!(p.widgets["n"], ValorWidget::Numero(1_999.0));
    assert_eq!(c.salidas.cambios_panel.load(std::sync::atomic::Ordering::Relaxed), antes + 1);
    assert_eq!(c.salidas.estado("spam"), Some(Estado::Corriendo));
    c.parar();
    borrar(&base);
}

/// Un bucle sin fin se corta a los 100 ms; a los 3 cortes queda desactivada (también para la
/// próxima vez) y se avisa. La app nunca espera.
#[test]
fn un_bucle_sin_fin_se_corta() {
    let base = carpeta("bucle");
    let carga = instalar_wasm(&base, "bucle", "\"eventos.grabacion\"", &wat("", "(loop $l (br $l))", "", "", ""));
    let c = arrancar();
    c.orden(Orden::Cargar(vec![carga]));
    esperar_estado(&c.salidas, "bucle", |e| matches!(e, Estado::Corriendo));
    let desde = Instant::now();
    for _ in 0..3 {
        c.evento(Evento::GrabacionIniciada);
    }
    // Dejar los eventos no espera.
    assert!(desde.elapsed() < Duration::from_millis(50));
    let e = esperar_estado(&c.salidas, "bucle", |e| matches!(e, Estado::Detenida(_)));
    assert_eq!(e, Estado::Detenida(Motivo::Lenta));
    // Tres cortes de ~100 ms (más lo que tarda rehacer la instancia).
    assert!(desde.elapsed() >= Duration::from_millis(250), "{:?}", desde.elapsed());
    let avisos = esperar_avisos(&c.salidas, 1);
    assert!(matches!(avisos.as_slice(), [Aviso::Detenida(d)] if d.id == "bucle" && d.motivo == Motivo::Lenta));
    let cargadas = registro::cargar_de(&base, false);
    assert!(matches!(cargadas.extensiones[0].estado, registro::Estado::Desactivada));
    c.parar();
    borrar(&base);
}

/// Un trap, pasarse de memoria o de pila: se desactiva enseguida, y las demás siguen.
#[test]
fn un_fallo_desactiva_solo_esa() {
    let base = carpeta("fallos");
    let casos = [
        ("trap", "", "unreachable"),
        // Pide memoria de a 1 MiB hasta que no le den más (32 MiB): trap.
        ("memoria", "(loop $l (br_if $l (i32.ne (memory.grow (i32.const 16)) (i32.const -1))))", ""),
        ("pila", "", "(call $recursiva)"),
    ];
    let mut cargas: Vec<_> = casos
        .iter()
        .map(|(id, iniciar, evento)| instalar_wasm(&base, id, "\"eventos.grabacion\"", &wat(iniciar, evento, "", "", "")))
        .collect();
    let p = paquete::analizar_bytes(&paquete::empaquetar(&ejemplo()).unwrap()).unwrap();
    instalar::instalar_en(&base, &p, Origen::Archivo).unwrap();
    cargas.push(carga(&base, "contador-de-clips"));
    let c = arrancar();
    c.orden(Orden::Cargar(cargas));
    // La de memoria falla al iniciar.
    let e = esperar_estado(&c.salidas, "memoria", |e| matches!(e, Estado::Detenida(_)));
    assert!(matches!(e, Estado::Detenida(Motivo::Fallo(_))), "{e:?}");
    esperar_estado(&c.salidas, "contador-de-clips", |e| matches!(e, Estado::Corriendo));
    for _ in 0..5 {
        c.evento(clip());
    }
    for id in ["trap", "pila"] {
        let e = esperar_estado(&c.salidas, id, |e| matches!(e, Estado::Detenida(_)));
        assert!(matches!(e, Estado::Detenida(Motivo::Fallo(_))), "{id}: {e:?}");
    }
    // El ejemplo siguió y avisó a los 5 clips.
    let avisos = esperar_avisos(&c.salidas, 4);
    assert!(avisos.iter().any(|a| matches!(a, Aviso::DeExtension(x) if x.titulo == "5 clips")), "{avisos:?}");
    assert_eq!(avisos.iter().filter(|a| matches!(a, Aviso::Detenida(_))).count(), 3);
    assert_eq!(c.salidas.estado("contador-de-clips"), Some(Estado::Corriendo));
    c.parar();
    borrar(&base);
}

/// Lo que la app no da no se puede importar: ni WASI ni una interfaz cuya capacidad no se pidió
/// (aunque el validador se saltara, el enlazador no la tiene).
#[test]
fn el_enlazador_solo_tiene_lo_aceptado() {
    let engine = Engine::new(&motor::configuracion()).unwrap();
    let con_import = |nombre: &str| {
        wat(
            "(call $f)",
            "",
            &format!(
                r#"(import "{nombre}" (instance $imp (export "f" (func))))
  (core func $f (canon lower (func $imp "f")))
  (core instance $imps (export "f" (func $f)))"#
            ),
            r#"(import "imp" "f" (func $f))"#,
            r#"(with "imp" (instance $imps))"#,
        )
    };
    let instanciar_de = |version: VersionMundo, wasm: &[u8], caps: &[Capacidad]| {
        let comp = wasmtime::component::Component::new(&engine, wasm).unwrap();
        let linker = motor::enlazador(&engine, version, caps).unwrap();
        let datos = Datos::new("x".into(), "x".into(), None, Default::default(), Arc::new(Salidas::default()));
        let mut store = Store::new(&engine, datos);
        store.set_epoch_deadline(1_000);
        Instancia::instanciar(&mut store, &comp, &linker, version).map(|_| ())
    };
    let instanciar = |wasm: &[u8], caps: &[Capacidad]| instanciar_de(VersionMundo::V0_1, wasm, caps);
    // Sin importar nada, sí.
    instanciar(&wat("", "", "", "", ""), &[]).unwrap();
    // El menú y el HUD, solo con las dos capacidades.
    let con_todo = wat_02("", "", "");
    for caps in [&[][..], &[Capacidad::MenuStream], &[Capacidad::Hud]] {
        assert!(instanciar_de(VersionMundo::V0_2, &con_todo, caps).is_err(), "{caps:?}");
    }
    instanciar_de(VersionMundo::V0_2, &con_todo, &[Capacidad::MenuStream, Capacidad::Hud]).unwrap();
    // Un componente de la 0.1 no se instancia como uno de la 0.2 (importa los tipos de la 0.1).
    assert!(instanciar_de(VersionMundo::V0_2, &wat("", "", "", "", ""), &[]).is_err());
    for nombre in [
        "wasi:cli/environment@0.2.0".to_owned(),
        "wasi:filesystem/preopens@0.2.0".to_owned(),
        format!("{P}/red@0.1.0"),
        format!("{P}/avisos@0.1.0"),
        format!("{P}/almacen@0.1.0"),
        format!("{P}/menu@0.1.0"),
        format!("{P}/hud@0.2.0"),
    ] {
        assert!(instanciar(&con_import(&nombre), &[]).is_err(), "{nombre}");
    }
    // Y el validador lo rechaza antes, al instalar.
    let base = carpeta("enlazador");
    let dir = carpeta("enlazador-paquete");
    std::fs::write(
        dir.join("extension.toml"),
        format!("formato = 1\nid = \"wasi\"\nnombre = \"W\"\nversion = \"1.0.0\"\nautor = \"A\"\nlicencia = \"MIT\"\nmundo = \"{P}@0.1.0\"\ncapacidades = []\n"),
    )
    .unwrap();
    std::fs::write(dir.join("extension.wasm"), con_import("wasi:cli/environment@0.2.0")).unwrap();
    assert!(paquete::analizar_bytes(&paquete::empaquetar(&dir).unwrap()).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
    borrar(&base);
}

/// La caché solo se usa si la escribió esta app con su clave; cualquier cambio la descarta.
#[test]
fn la_cache_no_acepta_lo_que_no_hizo() {
    let engine = Engine::new(&motor::configuracion()).unwrap();
    let dir = carpeta("cache").join(".cache");
    let clave = cache::clave(&dir).expect("el sistema da azar");
    assert_eq!(cache::clave(&dir), Some(clave), "la clave queda guardada");
    let clave = Some(&clave);
    let wasm = wat("", "", "", "", "");
    let (_, o) = cache::componente(&engine, &dir, clave, "ext", &wasm).unwrap();
    assert_eq!(o, cache::Origen::Compilado);
    let (_, o) = cache::componente(&engine, &dir, clave, "ext", &wasm).unwrap();
    assert_eq!(o, cache::Origen::Cache);
    // Sin clave, nunca de la caché.
    let (_, o) = cache::componente(&engine, &dir, None, "ext", &wasm).unwrap();
    assert_eq!(o, cache::Origen::Compilado);
    let sha: [u8; 32] = sha2::Digest::finalize(<sha2::Sha256 as sha2::Digest>::new_with_prefix(&wasm)).into();
    let archivo = cache::ruta(&dir, "ext", &sha);
    let bueno = std::fs::read(&archivo).unwrap();
    // Un byte cambiado en el código compilado.
    let mut malo = bueno.clone();
    let i = malo.len() - 100;
    malo[i] ^= 0x55;
    std::fs::write(&archivo, &malo).unwrap();
    let (_, o) = cache::componente(&engine, &dir, clave, "ext", &wasm).unwrap();
    assert_eq!(o, cache::Origen::Compilado);
    // Hecho con otra clave (otro equipo): no.
    let otra = [7u8; 32];
    let (_, o) = cache::componente(&engine, &dir, Some(&otra), "ext", &wasm).unwrap();
    assert_eq!(o, cache::Origen::Compilado);
    // El de otra extensión, con el nombre de esta: no.
    let (_, _) = cache::componente(&engine, &dir, clave, "otra", &wasm).unwrap();
    let de_otra = std::fs::read(cache::ruta(&dir, "otra", &sha)).unwrap();
    std::fs::write(&archivo, &de_otra).unwrap();
    let (_, o) = cache::componente(&engine, &dir, clave, "ext", &wasm).unwrap();
    assert_eq!(o, cache::Origen::Compilado);
    // Un archivo cualquiera con su nombre.
    std::fs::write(&archivo, b"\x7fELF esto no es de la app").unwrap();
    let (_, o) = cache::componente(&engine, &dir, clave, "ext", &wasm).unwrap();
    assert_eq!(o, cache::Origen::Compilado);
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// En modo seguro no se carga ningún código.
#[test]
fn modo_seguro_sin_codigo() {
    let base = carpeta("seguro");
    instalar_wasm(&base, "seguro", "", &wat("", "", "", "", ""));
    let c = registro::cargar_de(&base, true);
    assert!(c.modo_seguro);
    assert!(crate::cargas_de(&c, &base).is_empty());
    assert_eq!(crate::cargas_de(&registro::cargar_de(&base, false), &base).len(), 1);
    borrar(&base);
}

/// La cola de eventos tiene un tope: se descartan los más viejos y se cuentan.
#[test]
fn la_cola_tiene_tope() {
    let c = Compartido::default();
    for i in 0..(motor::MAX_COLA as u32 + 36) {
        c.evento(Evento::GrabacionDetenida { segundos: i });
    }
    assert_eq!(c.salidas.descartados.load(std::sync::atomic::Ordering::Relaxed), 36);
    assert_eq!(c.pendientes(), motor::MAX_COLA);
}

/// En reposo el motor no gasta CPU: el reloj solo corre durante las llamadas.
#[test]
fn en_reposo_no_corre_el_reloj() {
    let base = carpeta("reposo");
    let carga = instalar_wasm(&base, "reposo", "\"eventos.grabacion\"", &wat("", "", "", "", ""));
    let c = arrancar();
    c.orden(Orden::Cargar(vec![carga]));
    esperar_estado(&c.salidas, "reposo", |e| matches!(e, Estado::Corriendo));
    // El último tick de una llamada puede llegar hasta un TICK después.
    std::thread::sleep(Duration::from_millis(50));
    let ticks = || c.salidas.ticks.load(std::sync::atomic::Ordering::Relaxed);
    let antes = ticks();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(ticks(), antes, "el reloj sumó ticks sin ninguna llamada");
    c.parar();
    borrar(&base);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Eventos con cualquier texto, de verdad hasta la extensión (de las dos versiones), y
    /// comandos con cualquier nombre: nunca falla la llamada.
    #[test]
    fn eventos_y_comandos_al_azar_llegan(nombre in any::<String>(), juego in proptest::option::of(any::<String>()), archivo in any::<String>(), segundos in any::<u32>(), comando in any::<String>()) {
        let engine = Engine::new(&motor::configuracion()).unwrap();
        let todas = [Capacidad::MenuStream, Capacidad::Hud];
        for (version, wasm, caps) in [
            (VersionMundo::V0_1, wat("", "", "", "", ""), &[][..]),
            (VersionMundo::V0_2, wat_02("", "", ""), &todas[..]),
        ] {
            let comp = wasmtime::component::Component::new(&engine, wasm).unwrap();
            let linker = motor::enlazador(&engine, version, caps).unwrap();
            let datos = Datos::new("x".into(), "x".into(), None, Default::default(), Arc::new(Salidas::default()));
            let mut store = Store::new(&engine, datos);
            store.set_epoch_deadline(1_000_000);
            let b = Instancia::instanciar(&mut store, &comp, &linker, version).unwrap();
            let s = Sesion { consola: Consola::Otra, nombre: nombre.clone(), juego: juego.clone() };
            for e in [
                Evento::SesionIniciada(s.clone()),
                Evento::SesionTerminada { sesion: s, segundos },
                Evento::Consola { consola: Consola::Ps4, nombre: nombre.clone(), estado: crate::EstadoConsola::Apagada },
                Evento::ClipGuardado { archivo: archivo.clone(), segundos, juego: juego.clone() },
                Evento::GrabacionDetenida { segundos },
            ] {
                prop_assert!(b.al_evento(&mut store, &e.limpio()).is_ok());
            }
            prop_assert!(b.al_comando(&mut store, &comando).is_ok());
        }
    }
}

/// Borra la carpeta de una prueba. Un hilo del motor puede seguir escribiendo un instante después
/// de `parar` (pasó en la CI de Arch: «Directory not empty»): se reintenta un rato y, si no se
/// puede, se deja (es una carpeta temporal).
fn borrar(base: &std::path::Path) {
    for _ in 0..40 {
        if std::fs::remove_dir_all(base).is_ok() || !base.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
