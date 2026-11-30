//! El hilo de las extensiones: compila, instancia y llama a cada extensión con código, fuera del
//! hilo de la interfaz y de los de vídeo y audio.
//!
//! - La app deja los eventos en una cola acotada ([`MAX_COLA`]); si se llena, se descartan los
//!   más viejos y se cuentan. Nunca espera a una extensión.
//! - Cada llamada tiene su plazo con *epoch interruption*: un reloj suma un tick cada
//!   [`TICK`] solo mientras hay una llamada en curso (en reposo no gasta CPU).
//! - Si una extensión se pasa del plazo, la llamada se corta y la instancia se rehace; con
//!   [`MAX_CORTES`] cortes en [`VENTANA_CORTES`] se desactiva. Cualquier otro fallo (un trap, un
//!   pánico, pasarse de memoria) la desactiva enseguida. Las demás siguen.
//! - Los comandos del menú del stream llegan como órdenes ([`Orden::Comando`]), con el plazo
//!   largo; lo que cambian en el menú y el HUD se publica al terminar cada llamada que salió
//!   bien (una llamada cortada no deja nada a medias). Si la extensión se detiene, sus widgets
//!   desaparecen y sus comandos quedan en gris.

use std::collections::{BTreeMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use chiaki_extensiones::codigo::VersionMundo;
use chiaki_extensiones::manifiesto::{AjusteDeclarado, ComandoDeclarado, WidgetDeclarado};
use chiaki_extensiones::registro::CodigoInstalado;
use chiaki_extensiones::{codigo, Capacidad};
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store, Trap};

use crate::almacen::Almacen;
use crate::bindings::{v01, v02};
use crate::eventos::Evento;
use crate::host::Datos;
use crate::{cache, Aviso, Detenida, Estado, Motivo, Salidas};

/// Cuántos eventos esperan como mucho.
pub const MAX_COLA: usize = 64;
/// Cada cuánto suma un tick el reloj.
pub const TICK: Duration = Duration::from_millis(10);
/// Plazo de un evento (en ticks): 100 ms.
pub const PLAZO_EVENTO: u64 = 10;
/// Plazo de `iniciar`, de un cambio de ajuste y de un comando: 1 s.
pub const PLAZO_LARGO: u64 = 100;
/// Cortes por tiempo antes de desactivarla.
pub const MAX_CORTES: usize = 3;
pub const VENTANA_CORTES: Duration = Duration::from_secs(10 * 60);
/// La pila de WebAssembly de cada llamada (la del hilo es más grande, ver [`PILA_HILO`]).
pub const MAX_PILA: usize = 512 * 1024;
const PILA_HILO: usize = 8 * 1024 * 1024;

/// Lo que hace falta para cargar una extensión.
#[derive(Debug, Clone, PartialEq)]
pub struct Carga {
    pub id: String,
    pub nombre: String,
    pub codigo: CodigoInstalado,
    /// La versión del mundo de su código (la de su manifiesto).
    pub version: VersionMundo,
    /// Las capacidades del manifiesto (ya aceptadas al instalar).
    pub capacidades: Vec<Capacidad>,
    pub ajustes: Vec<AjusteDeclarado>,
    /// Los valores guardados de sus ajustes (se completan con los de entrada).
    pub valores: BTreeMap<String, String>,
    /// Sus comandos del menú del stream y sus widgets del HUD (los del manifiesto).
    pub comandos: Vec<ComandoDeclarado>,
    pub widgets: Vec<WidgetDeclarado>,
    /// La carpeta de extensiones (para sus datos, la caché y el estado).
    pub base: PathBuf,
}

impl Carga {
    fn pide(&self, c: Capacidad) -> bool {
        self.capacidades.contains(&c)
    }

    /// ¿Es la misma extensión, con lo mismo? (si no, se vuelve a cargar).
    fn igual_que(&self, otra: &Carga) -> bool {
        self.codigo == otra.codigo
            && self.version == otra.version
            && self.capacidades == otra.capacidades
            && self.comandos == otra.comandos
            && self.widgets == otra.widgets
    }
}

pub(crate) enum Orden {
    Cargar(Vec<Carga>),
    Ajuste { id: String, clave: String, valor: String },
    /// El usuario eligió un comando suyo en el menú del stream.
    Comando { id: String, comando: String },
}

#[derive(Default)]
pub(crate) struct Colas {
    eventos: VecDeque<Evento>,
    ordenes: VecDeque<Orden>,
    parar: bool,
}

/// Lo que comparten la app y el hilo.
#[derive(Default)]
pub(crate) struct Compartido {
    colas: Mutex<Colas>,
    hay: Condvar,
    pub(crate) salidas: Arc<Salidas>,
}

impl Compartido {
    pub(crate) fn evento(&self, e: Evento) {
        let mut c = self.colas.lock().unwrap_or_else(PoisonError::into_inner);
        if c.eventos.len() >= MAX_COLA {
            c.eventos.pop_front();
            let n = self.salidas.descartado();
            if n == 1 || n.is_multiple_of(100) {
                tracing::warn!("extensions: event queue full; dropped {n} so far");
            }
        }
        c.eventos.push_back(e);
        drop(c);
        self.hay.notify_one();
    }

    pub(crate) fn orden(&self, o: Orden) {
        let mut c = self.colas.lock().unwrap_or_else(PoisonError::into_inner);
        // Vale la última: un deslizador o un texto mandan un cambio por cada paso o tecla, y una
        // lista nueva reemplaza a la que no se llegó a cargar.
        match &o {
            Orden::Cargar(_) => c.ordenes.retain(|p| !matches!(p, Orden::Cargar(_))),
            Orden::Ajuste { id, clave, .. } => c.ordenes.retain(
                |p| !matches!(p, Orden::Ajuste { id: i, clave: k, .. } if i == id && k == clave),
            ),
            // Un comando que ya espera no se pide otra vez (un clic de más mientras la extensión
            // está ocupada): así la cola nunca tiene más que los comandos declarados.
            Orden::Comando { id, comando } => {
                if c.ordenes.iter().any(
                    |p| matches!(p, Orden::Comando { id: i, comando: k } if i == id && k == comando),
                ) {
                    return;
                }
            }
        }
        c.ordenes.push_back(o);
        drop(c);
        self.hay.notify_one();
    }

    pub(crate) fn parar(&self) {
        self.colas.lock().unwrap_or_else(PoisonError::into_inner).parar = true;
        self.hay.notify_one();
    }

    #[cfg(test)]
    pub(crate) fn pendientes(&self) -> usize {
        self.colas.lock().unwrap_or_else(PoisonError::into_inner).eventos.len()
    }

    #[cfg(test)]
    pub(crate) fn ordenes_pendientes(&self) -> usize {
        self.colas.lock().unwrap_or_else(PoisonError::into_inner).ordenes.len()
    }

    /// Lo siguiente que hacer (las órdenes antes que los eventos); `None` para terminar.
    fn siguiente(&self) -> Option<Result<Orden, Evento>> {
        let mut c = self.colas.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if c.parar {
                return None;
            }
            if let Some(o) = c.ordenes.pop_front() {
                return Some(Ok(o));
            }
            if let Some(e) = c.eventos.pop_front() {
                return Some(Err(e));
            }
            c = self.hay.wait(c).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// El reloj de las llamadas: suma ticks al motor solo mientras hay una en curso.
struct Reloj {
    activo: AtomicBool,
    espera: Mutex<bool>,
    despertar: Condvar,
}

impl Reloj {
    fn arrancar(engine: Engine, salidas: Arc<Salidas>) -> Arc<Reloj> {
        let reloj = Arc::new(Reloj {
            activo: AtomicBool::new(false),
            espera: Mutex::new(false),
            despertar: Condvar::new(),
        });
        let r = reloj.clone();
        let hilo = std::thread::Builder::new()
            .name("extensions-clock".into())
            .spawn(move || loop {
                {
                    let mut en_curso = r.espera.lock().unwrap_or_else(PoisonError::into_inner);
                    while !*en_curso {
                        en_curso = r.despertar.wait(en_curso).unwrap_or_else(PoisonError::into_inner);
                    }
                }
                while r.activo.load(Ordering::Acquire) {
                    std::thread::sleep(TICK);
                    if !r.activo.load(Ordering::Acquire) {
                        break;
                    }
                    engine.increment_epoch();
                    salidas.ticks.fetch_add(1, Ordering::Relaxed);
                }
            });
        if let Err(e) = hilo {
            // Sin reloj ninguna llamada se corta por tiempo: mejor no correr ninguna.
            tracing::error!("extensions: could not start the clock thread: {e}");
        }
        reloj
    }

    fn empezar(&self) {
        self.activo.store(true, Ordering::Release);
        *self.espera.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.despertar.notify_one();
    }

    fn terminar(&self) {
        self.activo.store(false, Ordering::Release);
        *self.espera.lock().unwrap_or_else(PoisonError::into_inner) = false;
    }
}

/// La configuración del motor: la del modelo de componentes, sin nada de lo que el validador de
/// `chiaki_extensiones::codigo` rechaza, con interrupción por epoch y la pila acotada. Los hilos
/// de WebAssembly, el GC y las referencias a funciones ni siquiera están compilados (sin las
/// features `threads` ni `gc` de wasmtime).
pub fn configuracion() -> Config {
    let mut c = Config::new();
    c.wasm_component_model(true)
        .epoch_interruption(true)
        .max_wasm_stack(MAX_PILA)
        .wasm_memory64(false)
        .wasm_custom_page_sizes(false)
        .wasm_wide_arithmetic(false)
        .cranelift_opt_level(wasmtime::OptLevel::Speed);
    c
}

/// Agrega al enlazador `$l` las interfaces de la versión `$v` que tienen las dos versiones, según
/// las capacidades `$caps`.
macro_rules! enlazar_comunes {
    ($v:ident, $l:expr, $caps:expr) => {{
        use $v::mundo as m;
        m::tipos::add_to_linker::<Datos, HasSelf<Datos>>($l, |d| d)?;
        m::registro::add_to_linker::<Datos, HasSelf<Datos>>($l, |d| d)?;
        if $caps.contains(&Capacidad::Notificar) {
            m::avisos::add_to_linker::<Datos, HasSelf<Datos>>($l, |d| d)?;
        }
        if $caps.contains(&Capacidad::Almacen) {
            m::almacen::add_to_linker::<Datos, HasSelf<Datos>>($l, |d| d)?;
        }
        if $caps.contains(&Capacidad::Ajustes) {
            m::ajustes::add_to_linker::<Datos, HasSelf<Datos>>($l, |d| d)?;
        }
    }};
}

/// El enlazador de una extensión de la versión `version` del mundo: solo las interfaces de lo que
/// pidió (`registro` y los tipos, siempre) y de esa versión. Lo que no está aquí no se puede
/// importar: instanciar falla.
pub fn enlazador(
    engine: &Engine,
    version: VersionMundo,
    capacidades: &[Capacidad],
) -> wasmtime::Result<Linker<Datos>> {
    let mut l = Linker::<Datos>::new(engine);
    match version {
        VersionMundo::V0_1 => enlazar_comunes!(v01, &mut l, capacidades),
        VersionMundo::V0_2 => {
            enlazar_comunes!(v02, &mut l, capacidades);
            if capacidades.contains(&Capacidad::MenuStream) {
                v02::mundo::menu::add_to_linker::<Datos, HasSelf<Datos>>(&mut l, |d| d)?;
            }
            if capacidades.contains(&Capacidad::Hud) {
                v02::mundo::hud::add_to_linker::<Datos, HasSelf<Datos>>(&mut l, |d| d)?;
            }
        }
    }
    Ok(l)
}

/// Una instancia viva, de la versión del mundo de su extensión.
pub enum Instancia {
    V01(v01::Extension),
    V02(v02::Extension),
}

impl Instancia {
    /// Instancia `componente` con los tipos de `version`.
    pub fn instanciar(
        store: &mut Store<Datos>,
        componente: &Component,
        linker: &Linker<Datos>,
        version: VersionMundo,
    ) -> wasmtime::Result<Instancia> {
        Ok(match version {
            VersionMundo::V0_1 => Instancia::V01(v01::Extension::instantiate(store, componente, linker)?),
            VersionMundo::V0_2 => Instancia::V02(v02::Extension::instantiate(store, componente, linker)?),
        })
    }

    pub fn iniciar(&self, s: &mut Store<Datos>) -> wasmtime::Result<()> {
        match self {
            Instancia::V01(b) => b.call_iniciar(s),
            Instancia::V02(b) => b.call_iniciar(s),
        }
    }

    pub fn al_evento(&self, s: &mut Store<Datos>, e: &Evento) -> wasmtime::Result<()> {
        match self {
            Instancia::V01(b) => b.call_al_evento(s, &a_wit_v01(e)),
            Instancia::V02(b) => b.call_al_evento(s, &a_wit_v02(e)),
        }
    }

    pub fn al_cambiar_ajuste(&self, s: &mut Store<Datos>, clave: &str, valor: &str) -> wasmtime::Result<()> {
        match self {
            Instancia::V01(b) => b.call_al_cambiar_ajuste(s, clave, valor),
            Instancia::V02(b) => b.call_al_cambiar_ajuste(s, clave, valor),
        }
    }

    /// Un comando del menú del stream. La 0.1 no tiene: no hace nada.
    pub fn al_comando(&self, s: &mut Store<Datos>, comando: &str) -> wasmtime::Result<()> {
        match self {
            Instancia::V01(_) => Ok(()),
            Instancia::V02(b) => b.call_al_comando(s, comando),
        }
    }
}

/// Cómo salió una llamada.
#[derive(Debug)]
pub(crate) enum Fallo {
    /// Se pasó del plazo.
    Tiempo,
    /// Un trap u otro error de wasmtime.
    Trap(String),
    /// Un pánico de la app dentro de la llamada.
    Panico,
}

/// Una extensión cargada.
struct Cargada {
    carga: Carga,
    componente: Component,
    linker: Linker<Datos>,
    /// La instancia viva (se rehace después de un corte por tiempo).
    viva: Option<(Store<Datos>, Instancia)>,
    cortes: VecDeque<Instant>,
}

struct Hilo {
    engine: Engine,
    reloj: Arc<Reloj>,
    compartido: Arc<Compartido>,
    cargadas: Vec<Cargada>,
}

/// Arranca el hilo de las extensiones.
pub(crate) fn arrancar(compartido: Arc<Compartido>) -> std::io::Result<()> {
    let engine = match Engine::new(&configuracion()) {
        Ok(e) => e,
        Err(e) => {
            tracing::error!("extensions: could not create the WebAssembly engine: {e}");
            return Err(std::io::Error::other(e.to_string()));
        }
    };
    let reloj = Reloj::arrancar(engine.clone(), compartido.salidas.clone());
    std::thread::Builder::new()
        .name("extensions".into())
        .stack_size(PILA_HILO)
        .spawn(move || {
            prioridad_baja();
            let mut h = Hilo { engine, reloj, compartido, cargadas: Vec::new() };
            while let Some(trabajo) = h.compartido.siguiente() {
                match trabajo {
                    Ok(Orden::Cargar(lista)) => h.cargar(lista),
                    Ok(Orden::Ajuste { id, clave, valor }) => h.ajuste(&id, &clave, &valor),
                    Ok(Orden::Comando { id, comando }) => h.comando(&id, &comando),
                    Err(e) => h.evento(&e),
                }
            }
            for c in &mut h.cargadas {
                if let Some((store, _)) = &mut c.viva {
                    store.data_mut().escribir_almacen();
                }
                h.compartido.salidas.quitar_panel(&c.carga.id);
            }
            tracing::info!("extensions: stopped");
        })?;
    Ok(())
}

#[cfg(windows)]
fn prioridad_baja() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    // SAFETY: `GetCurrentThread` devuelve un pseudo-handle del hilo actual, siempre válido, y
    // `SetThreadPriority` solo cambia su prioridad.
    if let Err(e) = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) } {
        tracing::warn!("extensions: could not lower the thread priority: {e}");
    }
}

#[cfg(not(windows))]
fn prioridad_baja() {}

impl Hilo {
    fn estado(&self, id: &str, e: Estado) {
        self.compartido.salidas.fijar_estado(id, e);
    }

    /// Deja cargadas justo las de `lista`: las que no cambiaron siguen como estaban.
    fn cargar(&mut self, lista: Vec<Carga>) {
        let antes = std::mem::take(&mut self.cargadas);
        let mut quedan = Vec::new();
        for mut c in antes {
            if let Some(nueva) = lista.iter().find(|n| n.id == c.carga.id) {
                if nueva.igual_que(&c.carga) {
                    c.carga = nueva.clone();
                    quedan.push(c);
                    continue;
                }
            }
            if let Some((store, _)) = &mut c.viva {
                store.data_mut().escribir_almacen();
            }
            self.compartido.salidas.quitar_estado(&c.carga.id);
            self.compartido.salidas.quitar_panel(&c.carga.id);
            tracing::info!("extensions: {} unloaded", c.carga.id);
        }
        self.cargadas = quedan;
        for carga in lista {
            if self.cargadas.iter().any(|c| c.carga.id == carga.id) {
                continue;
            }
            self.estado(&carga.id, Estado::Cargando);
            match self.preparar(&carga) {
                Ok(c) => {
                    self.cargadas.push(c);
                    let i = self.cargadas.len() - 1;
                    self.instanciar(i);
                    // Si `iniciar` se pasó del plazo una vez, sigue cargada (se rehace en la
                    // próxima llamada); si falló, ya quedó detenida.
                    if self.cargadas.iter().any(|c| c.carga.id == carga.id) {
                        self.estado(&carga.id, Estado::Corriendo);
                    }
                }
                Err(motivo) => {
                    tracing::warn!("extensions: {} not loaded: {motivo:?}", carga.id);
                    self.estado(&carga.id, Estado::NoCargada(motivo));
                }
            }
        }
    }

    /// Lee, comprueba y compila (o saca de la caché) el código.
    fn preparar(&self, carga: &Carga) -> Result<Cargada, Motivo> {
        let wasm = chiaki_extensiones::registro::leer_codigo(&carga.codigo)
            .map_err(|_| Motivo::Modificada)?;
        let info = codigo::revisar(&wasm).map_err(|e| Motivo::Invalida(e.to_string()))?;
        codigo::para_mundo(&info, carga.version).map_err(|e| Motivo::Invalida(e.to_string()))?;
        codigo::con_capacidades(&info, &carga.capacidades)
            .map_err(|e| Motivo::Invalida(e.to_string()))?;
        let dir = chiaki_extensiones::instalar::cache_en(&carga.base);
        let clave = cache::clave(&dir);
        let desde = Instant::now();
        let (componente, origen) = cache::componente(&self.engine, &dir, clave.as_ref(), &carga.id, &wasm)
            .map_err(|e| Motivo::Invalida(e.to_string()))?;
        tracing::info!(
            "extensions: {} ready in {} ms ({})",
            carga.id,
            desde.elapsed().as_millis(),
            match origen {
                cache::Origen::Cache => "cached",
                cache::Origen::Compilado => "compiled",
            }
        );
        let linker = enlazador(&self.engine, carga.version, &carga.capacidades)
            .map_err(|e| Motivo::Invalida(e.to_string()))?;
        Ok(Cargada { carga: carga.clone(), componente, linker, viva: None, cortes: VecDeque::new() })
    }

    /// Instancia la extensión `i` y llama a `iniciar`. `false` si no quedó viva.
    fn instanciar(&mut self, i: usize) -> bool {
        let c = &mut self.cargadas[i];
        let mut valores = BTreeMap::new();
        for a in &c.carga.ajustes {
            let v = c.carga.valores.get(&a.clave).and_then(|v| a.normalizar(v)).unwrap_or_else(|| a.defecto());
            valores.insert(a.clave.clone(), v);
        }
        let almacen = c.carga.pide(Capacidad::Almacen).then(|| {
            Almacen::abrir(&chiaki_extensiones::instalar::datos_en(&c.carga.base, &c.carga.id))
        });
        // Sus comandos y widgets solo si pidió su capacidad; lo que mostraba antes (si se rehace
        // después de un corte), tal cual.
        let comandos = if c.carga.pide(Capacidad::MenuStream) { c.carga.comandos.clone() } else { Vec::new() };
        let widgets = if c.carga.pide(Capacidad::Hud) { c.carga.widgets.clone() } else { Vec::new() };
        let panel = self.compartido.salidas.panel(&c.carga.id).unwrap_or_default();
        let datos = Datos::new(
            c.carga.id.clone(),
            c.carga.nombre.clone(),
            almacen,
            valores,
            self.compartido.salidas.clone(),
        )
        .con_panel(comandos, widgets, panel);
        let mut store = Store::new(&self.engine, datos);
        store.limiter(|d| &mut d.limites);
        store.epoch_deadline_trap();
        store.set_epoch_deadline(PLAZO_LARGO);
        let version = c.carga.version;
        let r = llamar(&self.reloj, &mut store, |s| Instancia::instanciar(s, &c.componente, &c.linker, version));
        let bindings = match r {
            Ok(b) => b,
            Err(f) => {
                self.fallo(i, f);
                return false;
            }
        };
        c.viva = Some((store, bindings));
        self.llamar_en(i, PLAZO_LARGO, |s, b| b.iniciar(s))
    }

    /// Llama a la extensión `i` con su instancia viva (la rehace si hace falta).
    fn llamar_en(
        &mut self,
        i: usize,
        plazo: u64,
        f: impl FnOnce(&mut Store<Datos>, &Instancia) -> wasmtime::Result<()>,
    ) -> bool {
        if self.cargadas[i].viva.is_none() && !self.instanciar(i) {
            return false;
        }
        let Some(c) = self.cargadas.get_mut(i) else {
            return false;
        };
        let Some((store, b)) = &mut c.viva else {
            return false;
        };
        store.set_epoch_deadline(plazo);
        let r = llamar(&self.reloj, store, |s| f(s, b));
        store.data_mut().escribir_almacen();
        match r {
            Ok(()) => {
                // Lo que cambió en el menú y el HUD, de una vez (solo si la llamada terminó bien).
                let d = store.data_mut();
                if std::mem::take(&mut d.panel_cambio) {
                    self.compartido.salidas.fijar_panel(&c.carga.id, d.panel.clone());
                }
                true
            }
            Err(fallo) => {
                self.fallo(i, fallo);
                false
            }
        }
    }

    /// Una llamada falló: por tiempo, se cuenta (y se rehace la instancia); por lo demás, se
    /// desactiva.
    fn fallo(&mut self, i: usize, fallo: Fallo) {
        let c = &mut self.cargadas[i];
        if let Some((store, _)) = &mut c.viva {
            store.data_mut().escribir_almacen();
        }
        c.viva = None;
        let id = c.carga.id.clone();
        let motivo = match fallo {
            Fallo::Tiempo => {
                let ahora = Instant::now();
                c.cortes.retain(|t| ahora.duration_since(*t) < VENTANA_CORTES);
                c.cortes.push_back(ahora);
                tracing::warn!(
                    "extensions: {id} took too long and was cut ({} in the last 10 min)",
                    c.cortes.len()
                );
                if c.cortes.len() < MAX_CORTES {
                    return;
                }
                Motivo::Lenta
            }
            Fallo::Trap(t) => {
                tracing::warn!("extensions: {id} failed: {t}");
                Motivo::Fallo(t)
            }
            Fallo::Panico => {
                tracing::error!("extensions: {id}: the app panicked while calling it");
                Motivo::Fallo("panic".into())
            }
        };
        let c = self.cargadas.remove(i);
        self.compartido.salidas.quitar_panel(&id);
        // Queda desactivada también para la próxima vez (el usuario la puede volver a activar).
        if let Err(e) = chiaki_extensiones::instalar::fijar_activa_en(&c.carga.base, &id, false) {
            tracing::warn!("extensions: could not turn {id} off: {e}");
        }
        self.estado(&id, Estado::Detenida(motivo.clone()));
        self.compartido
            .salidas
            .aviso(Aviso::Detenida(Detenida { id, nombre: c.carga.nombre, motivo }));
    }

    fn evento(&mut self, e: &Evento) {
        let cap = e.capacidad();
        let mut i = 0;
        while i < self.cargadas.len() {
            let antes = self.cargadas.len();
            if self.cargadas[i].carga.pide(cap) {
                self.llamar_en(i, PLAZO_EVENTO, |s, b| b.al_evento(s, e));
            }
            // Si se desactivó, la siguiente quedó en su lugar.
            if self.cargadas.len() == antes {
                i += 1;
            }
        }
    }

    fn ajuste(&mut self, id: &str, clave: &str, valor: &str) {
        let Some(i) = self.cargadas.iter().position(|c| c.carga.id == id) else {
            return;
        };
        let c = &mut self.cargadas[i];
        let Some(a) = c.carga.ajustes.iter().find(|a| a.clave == clave) else {
            return;
        };
        let Some(valor) = a.normalizar(valor) else {
            return;
        };
        c.carga.valores.insert(clave.to_owned(), valor.clone());
        if let Some((store, _)) = &mut c.viva {
            store.data_mut().ajustes.insert(clave.to_owned(), valor.clone());
        }
        if c.carga.pide(Capacidad::Ajustes) {
            let clave = clave.to_owned();
            self.llamar_en(i, PLAZO_LARGO, move |s, b| b.al_cambiar_ajuste(s, &clave, &valor));
        }
    }

    /// Un comando del menú del stream: solo si la extensión corre, pidió `menu.stream`, lo
    /// declaró y no lo desactivó.
    fn comando(&mut self, id: &str, comando: &str) {
        let Some(i) = self.cargadas.iter().position(|c| c.carga.id == id) else {
            return;
        };
        let c = &self.cargadas[i];
        let declarado = c.carga.pide(Capacidad::MenuStream) && c.carga.comandos.iter().any(|k| k.id == comando);
        let activo = self.compartido.salidas.panel(id).unwrap_or_default().comando(comando).activo;
        if !declarado || !activo {
            tracing::info!("extensions: {id}: command `{comando}` ignored (not declared or disabled)");
            return;
        }
        self.llamar_en(i, PLAZO_LARGO, |s, b| b.al_comando(s, comando));
    }
}

/// Hace una llamada con el reloj en marcha y la convierte en [`Fallo`].
fn llamar<R>(
    reloj: &Reloj,
    store: &mut Store<Datos>,
    f: impl FnOnce(&mut Store<Datos>) -> wasmtime::Result<R>,
) -> Result<R, Fallo> {
    reloj.empezar();
    let r = catch_unwind(AssertUnwindSafe(|| f(store)));
    reloj.terminar();
    match r {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => match e.downcast_ref::<Trap>() {
            Some(Trap::Interrupt) => Err(Fallo::Tiempo),
            _ => Err(Fallo::Trap(format!("{e:#}"))),
        },
        Err(_) => Err(Fallo::Panico),
    }
}

/// El evento como lo pide el WIT de la versión `$v` (los tipos son iguales en las dos, pero
/// cada una tiene los suyos generados).
macro_rules! a_wit {
    ($nombre:ident, $v:ident) => {
        pub(crate) fn $nombre(e: &Evento) -> $v::mundo::tipos::Evento {
            use $v::mundo::tipos as t;
            a_wit!(@cuerpo e, t)
        }
    };
    (@cuerpo $e:ident, $t:ident) => {{
    use crate::eventos::{Consola as C, EstadoConsola as E};
    use $t as t;
    let e = $e;
    let consola = |c: C| match c {
        C::Ps5 => t::Consola::Ps5,
        C::Ps4 => t::Consola::Ps4,
        C::Xbox => t::Consola::Xbox,
        C::Capturadora => t::Consola::Capturadora,
        C::Otra => t::Consola::Otra,
    };
    let sesion = |s: &crate::eventos::Sesion| t::Sesion {
        consola: consola(s.consola),
        nombre: s.nombre.clone(),
        juego: s.juego.clone(),
    };
    match e {
        Evento::SesionIniciada(s) => t::Evento::SesionIniciada(sesion(s)),
        Evento::SesionTerminada { sesion: s, segundos } => {
            t::Evento::SesionTerminada(t::SesionTerminada { sesion: sesion(s), segundos: *segundos })
        }
        Evento::Consola { consola: c, nombre, estado } => t::Evento::Consola(t::CambioDeConsola {
            consola: consola(*c),
            nombre: nombre.clone(),
            estado: match estado {
                E::Encendida => t::Estado::Encendida,
                E::Reposo => t::Estado::Reposo,
                E::Apagada => t::Estado::Apagada,
                E::Desconocido => t::Estado::Desconocido,
            },
        }),
        Evento::ClipGuardado { archivo, segundos, juego } => t::Evento::ClipGuardado(t::Clip {
            archivo: archivo.clone(),
            segundos: *segundos,
            juego: juego.clone(),
        }),
        Evento::GrabacionIniciada => t::Evento::GrabacionIniciada,
        Evento::GrabacionDetenida { segundos } => t::Evento::GrabacionDetenida(*segundos),
    }
    }};
}

a_wit!(a_wit_v01, v01);
a_wit!(a_wit_v02, v02);
