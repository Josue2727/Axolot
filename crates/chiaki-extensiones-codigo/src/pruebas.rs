//! Pruebas del motor con componentes de verdad: el ejemplo de la guía (hecho con el SDK) y
//! componentes escritos a mano en WAT que se portan mal (bucles sin fin, traps, memoria y pila
//! sin límite, importaciones que la app no da).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chiaki_extensiones::instalar::{self, Origen};
use chiaki_extensiones::{paquete, registro, Capacidad};
use proptest::prelude::*;
use wasmtime::{Engine, Store};

use crate::almacen::Almacen;
use crate::bindings::Extension;
use crate::eventos::{Consola, Evento, Sesion};
use crate::host::Datos;
use crate::motor::{self, Compartido, Orden};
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

/// Los tipos del mundo, importados como lo hace un componente del SDK.
fn tipos() -> String {
    format!(
        r#"
  (import "{P}/tipos@0.1.0" (instance $tipos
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

/// Un componente del mundo con estos cuerpos (WAT) para `iniciar` y `al-evento`. `importes` y
/// `usos` agregan importaciones al componente y al módulo; `con` se agrega al `instantiate`.
fn wat(iniciar: &str, evento: &str, importes: &str, usos: &str, con: &str) -> Vec<u8> {
    let tipos = tipos();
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

/// Instala un componente como extensión `id` en `base` y devuelve su carga.
fn instalar_wasm(base: &Path, id: &str, capacidades: &str, wasm: &[u8]) -> motor::Carga {
    let dir = carpeta(&format!("paquete-{id}"));
    std::fs::write(
        dir.join("extension.toml"),
        format!(
            "formato = 1\nid = \"{id}\"\nnombre = \"{id}\"\nversion = \"1.0.0\"\nautor = \"Alguien\"\n\
             licencia = \"MIT\"\nmundo = \"{P}@0.1.0\"\ncapacidades = [{capacidades}]\n"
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

/// El ejemplo de la guía, instalado desde su carpeta: cuenta, avisa, guarda y lee sus ajustes.
#[test]
fn el_ejemplo_de_la_guia_corre() {
    let base = carpeta("ejemplo");
    let p = paquete::analizar_bytes(&paquete::empaquetar(&ejemplo()).unwrap()).unwrap();
    assert!(p.codigo.is_some());
    instalar::instalar_en(&base, &p, Origen::Archivo).unwrap();
    let id = "contador-de-clips";
    let c = arrancar();
    c.orden(Orden::Cargar(vec![carga(&base, id)]));
    esperar_estado(&c.salidas, id, |e| matches!(e, Estado::Corriendo));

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

    // Un ajuste que no vale se ignora; uno que vale llega a la extensión.
    c.orden(Orden::Ajuste { id: id.into(), clave: "idioma".into(), valor: "fr".into() });
    c.orden(Orden::Ajuste { id: id.into(), clave: "idioma".into(), valor: "en".into() });
    c.evento(Evento::SesionTerminada { sesion: sesion(), segundos: 3700 });
    let avisos = esperar_avisos(&c.salidas, 1);
    let [Aviso::DeExtension(a)] = avisos.as_slice() else {
        panic!("{avisos:?}");
    };
    assert_eq!(a.titulo, "Session over");
    assert_eq!(a.texto, "You played 1 h 01 min and saved 5 clips.");

    // Lo que guardó quedó en su almacén.
    c.parar();
    std::thread::sleep(Duration::from_millis(300));
    let a = Almacen::abrir(&instalar::datos_en(&base, id));
    assert_eq!(a.claves(), ["clips.total", "segundos.total"]);
    assert_eq!(a.leer("clips.total"), Some(5u64.to_le_bytes().to_vec()));
    assert_eq!(a.leer("segundos.total"), Some(3700u64.to_le_bytes().to_vec()));
    // Y su código compilado, en la caché.
    assert!(std::fs::read_dir(instalar::cache_en(&base))
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with(&format!("{id}."))));
    std::fs::remove_dir_all(&base).unwrap();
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
    std::fs::remove_dir_all(&base).unwrap();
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
    std::fs::remove_dir_all(&base).unwrap();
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
    let instanciar = |wasm: &[u8], caps: &[Capacidad]| {
        let comp = wasmtime::component::Component::new(&engine, wasm).unwrap();
        let linker = motor::enlazador(&engine, caps).unwrap();
        let datos = Datos::new("x".into(), "x".into(), None, Default::default(), Arc::new(Salidas::default()));
        let mut store = Store::new(&engine, datos);
        store.set_epoch_deadline(1_000);
        Extension::instantiate(&mut store, &comp, &linker).map(|_| ())
    };
    // Sin importar nada, sí.
    instanciar(&wat("", "", "", "", ""), &[]).unwrap();
    for nombre in [
        "wasi:cli/environment@0.2.0".to_owned(),
        "wasi:filesystem/preopens@0.2.0".to_owned(),
        format!("{P}/red@0.1.0"),
        format!("{P}/avisos@0.1.0"),
        format!("{P}/almacen@0.1.0"),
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
    std::fs::remove_dir_all(&base).unwrap();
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
    std::fs::remove_dir_all(&base).unwrap();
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
    std::fs::remove_dir_all(&base).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Eventos con cualquier texto, de verdad hasta la extensión: nunca falla la llamada.
    #[test]
    fn eventos_al_azar_llegan(nombre in any::<String>(), juego in proptest::option::of(any::<String>()), archivo in any::<String>(), segundos in any::<u32>()) {
        let engine = Engine::new(&motor::configuracion()).unwrap();
        let comp = wasmtime::component::Component::new(&engine, wat("", "", "", "", "")).unwrap();
        let linker = motor::enlazador(&engine, &[]).unwrap();
        let datos = Datos::new("x".into(), "x".into(), None, Default::default(), Arc::new(Salidas::default()));
        let mut store = Store::new(&engine, datos);
        store.set_epoch_deadline(1_000_000);
        let b = Extension::instantiate(&mut store, &comp, &linker).unwrap();
        let s = Sesion { consola: Consola::Otra, nombre: nombre.clone(), juego: juego.clone() };
        for e in [
            Evento::SesionIniciada(s.clone()),
            Evento::SesionTerminada { sesion: s, segundos },
            Evento::Consola { consola: Consola::Ps4, nombre, estado: crate::EstadoConsola::Apagada },
            Evento::ClipGuardado { archivo, segundos, juego },
            Evento::GrabacionDetenida { segundos },
        ] {
            let w = motor::a_wit(&e.limpio());
            prop_assert!(b.call_al_evento(&mut store, &w).is_ok());
        }
    }
}
