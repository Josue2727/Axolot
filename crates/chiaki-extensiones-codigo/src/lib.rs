//! Extensiones con código (fase 2): componentes de WebAssembly hechos para el mundo WIT de la app
//! (`crates/extension-sdk/wit/extension.wit`), con wasmtime, en su propio hilo.
//!
//! - La app avisa lo que pasa con [`enviar`], [`sesion_iniciada`] y [`sesion_terminada`]. Si no
//!   hay ninguna extensión con código activa, no hacen nada (ni se crea el motor).
//! - [`recargar`] deja cargadas las activas (en modo seguro, ninguna).
//! - [`tomar_avisos`] da lo que la interfaz tiene que mostrar (los avisos de las extensiones y las
//!   que se detuvieron), y [`estado`] cómo está cada una.
//! - Fase 3: [`comando`] pasa a una extensión el comando que el usuario eligió en el menú del
//!   stream, y [`panel`] dice cómo están sus comandos y qué valores tienen sus widgets del HUD
//!   (ver [`panel`](mod@panel)). Ninguna de las dos espera a la extensión.
//!
//! La app da dos versiones del mundo: la 0.1 (la de la fase 2, sin menú ni HUD) y la 0.2. Cada
//! extensión corre con la de su manifiesto ([`chiaki_extensiones::codigo::VersionMundo`]).
//!
//! Lo que una extensión puede usar está en el WIT y nada más: no hay WASI (ni archivos, ni red, ni
//! procesos, ni reloj), ni nada de los ajustes de la app o sus secretos.

pub mod almacen;
pub mod cache;
pub mod eventos;
pub mod host;
pub mod motor;
pub mod panel;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

pub use eventos::{Consola, EstadoConsola, Evento, Sesion};
pub use host::AvisoDeExtension;
pub use motor::Carga;
pub use panel::{EstadoComando, Panel, ValorWidget};

/// El código generado de cada versión del mundo WIT. La marca solo aparece en el nombre del
/// paquete del WIT; el resto del crate usa `mundo`.
pub(crate) mod bindings {
    /// La 0.1 (congelada: `wit/v0.1/extension.wit`).
    pub(crate) mod v01 {
        wasmtime::component::bindgen!({
            path: "../extension-sdk/wit/v0.1",
            world: "extension",
        });
        pub(crate) use self::axolot::extension as mundo;
    }

    /// La 0.2 (la de ahora: `wit/extension.wit`).
    pub(crate) mod v02 {
        wasmtime::component::bindgen!({
            path: "../extension-sdk/wit",
            world: "extension",
        });
        pub(crate) use self::axolot::extension as mundo;
    }
}

/// Por qué una extensión no corre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Motivo {
    /// Su código cambió desde que se instaló.
    Modificada,
    /// Su código no vale o no se pudo compilar (el detalle, en inglés, para el registro).
    Invalida(String),
    /// Se pasó del tiempo demasiadas veces.
    Lenta,
    /// Falló (un trap, se pasó de memoria…); el detalle, en inglés.
    Fallo(String),
    /// No se pudo crear el motor.
    SinMotor,
}

/// Cómo está una extensión con código.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Estado {
    Cargando,
    Corriendo,
    /// No se pudo cargar.
    NoCargada(Motivo),
    /// Se detuvo por un fallo (y quedó desactivada).
    Detenida(Motivo),
}

/// Una extensión que se detuvo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detenida {
    pub id: String,
    pub nombre: String,
    pub motivo: Motivo,
}

/// Lo que la interfaz tiene que mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aviso {
    DeExtension(AvisoDeExtension),
    Detenida(Detenida),
}

/// Cuántos avisos esperan a la interfaz como mucho.
const MAX_AVISOS: usize = 32;

/// Lo que el hilo de las extensiones deja para la app.
#[derive(Default)]
pub struct Salidas {
    avisos: Mutex<Vec<Aviso>>,
    estados: Mutex<HashMap<String, Estado>>,
    descartados: AtomicU64,
    /// Los ticks del reloj de las llamadas (para comprobar que en reposo no corre).
    pub(crate) ticks: AtomicU64,
    /// Sube con cada aviso o cambio de estado (la interfaz solo redibuja si cambió).
    cambios: AtomicU64,
    /// Lo que muestra cada extensión en el stream (sus comandos y sus widgets).
    paneles: Mutex<HashMap<String, Panel>>,
    /// Sube cada vez que cambia un panel.
    cambios_panel: AtomicU64,
}

impl Salidas {
    pub(crate) fn aviso(&self, a: Aviso) {
        let mut v = self.avisos.lock().unwrap_or_else(PoisonError::into_inner);
        if v.len() >= MAX_AVISOS {
            v.remove(0);
        }
        v.push(a);
        self.cambio();
    }

    fn cambio(&self) {
        self.cambios.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn tomar(&self) -> Vec<Aviso> {
        std::mem::take(&mut *self.avisos.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) fn fijar_estado(&self, id: &str, e: Estado) {
        self.estados
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.to_owned(), e);
        self.cambio();
    }

    pub(crate) fn quitar_estado(&self, id: &str) {
        self.estados.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
        self.cambio();
    }

    pub(crate) fn estado(&self, id: &str) -> Option<Estado> {
        self.estados.lock().unwrap_or_else(PoisonError::into_inner).get(id).cloned()
    }

    /// Cuenta un evento descartado y dice cuántos van.
    pub(crate) fn descartado(&self) -> u64 {
        self.descartados.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub(crate) fn fijar_panel(&self, id: &str, p: Panel) {
        let mut paneles = self.paneles.lock().unwrap_or_else(PoisonError::into_inner);
        if paneles.get(id) != Some(&p) {
            paneles.insert(id.to_owned(), p);
            self.cambios_panel.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn quitar_panel(&self, id: &str) {
        if self.paneles.lock().unwrap_or_else(PoisonError::into_inner).remove(id).is_some() {
            self.cambios_panel.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn panel(&self, id: &str) -> Option<Panel> {
        self.paneles.lock().unwrap_or_else(PoisonError::into_inner).get(id).cloned()
    }
}

/// El motor, si se creó (solo cuando hay alguna extensión con código activa).
static MOTOR: OnceLock<Arc<motor::Compartido>> = OnceLock::new();
/// La sesión en curso, para la duración de `sesion-terminada`.
static SESION: Mutex<Option<(Sesion, Instant)>> = Mutex::new(None);

/// Las extensiones con código que hay que cargar de `cargadas` (las activas, fuera del modo
/// seguro), con los valores guardados de sus ajustes.
pub fn cargas_de(cargadas: &chiaki_extensiones::Cargadas, base: &std::path::Path) -> Vec<Carga> {
    if cargadas.modo_seguro || chiaki_extensiones::modo_seguro() {
        return Vec::new();
    }
    let idioma_neutro = "";
    cargadas
        .con_codigo()
        .filter_map(|e| {
            let m = e.manifiesto.as_ref()?;
            let codigo = e.codigo.clone()?;
            Some(Carga {
                id: e.id.clone(),
                nombre: e.nombre(idioma_neutro).to_owned(),
                codigo,
                version: m.version_mundo()?,
                capacidades: m.capacidades.clone(),
                ajustes: m.ajustes.clone(),
                valores: chiaki_extensiones::ajustes::valores_en(base, &e.id, m),
                comandos: m.comandos.clone(),
                widgets: m.widgets.clone(),
                base: base.to_path_buf(),
            })
        })
        .collect()
}

/// Deja cargadas justo las extensiones de `cargas` (ver [`cargas_de`]). Crea el motor la primera
/// vez que hace falta; si no hay ninguna y no se creó, no hace nada.
pub fn recargar(cargas: Vec<Carga>) {
    if chiaki_extensiones::modo_seguro() {
        return;
    }
    let m = match MOTOR.get() {
        Some(m) => m,
        None if cargas.is_empty() => return,
        None => {
            let compartido = Arc::new(motor::Compartido::default());
            if let Err(e) = motor::arrancar(compartido.clone()) {
                tracing::error!("extensions: code extensions not available: {e}");
                for c in &cargas {
                    compartido.salidas.fijar_estado(&c.id, Estado::NoCargada(Motivo::SinMotor));
                }
            }
            MOTOR.get_or_init(|| compartido)
        }
    };
    m.orden(motor::Orden::Cargar(cargas));
}

/// Un evento para las extensiones que lo pueden recibir. Nunca espera.
pub fn enviar(e: Evento) {
    if let Some(m) = MOTOR.get() {
        m.evento(e.limpio());
    }
}

/// Empezó una sesión.
pub fn sesion_iniciada(s: Sesion) {
    *SESION.lock().unwrap_or_else(PoisonError::into_inner) = Some((s.clone(), Instant::now()));
    enviar(Evento::SesionIniciada(s));
}

/// Terminó la sesión en curso (si había).
pub fn sesion_terminada() {
    let Some((sesion, desde)) = SESION.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        return;
    };
    let segundos = u32::try_from(desde.elapsed().as_secs()).unwrap_or(u32::MAX);
    enviar(Evento::SesionTerminada { sesion, segundos });
}

/// El usuario cambió un ajuste de la extensión `id` (ya guardado).
pub fn cambiar_ajuste(id: &str, clave: &str, valor: &str) {
    if let Some(m) = MOTOR.get() {
        m.orden(motor::Orden::Ajuste { id: id.to_owned(), clave: clave.to_owned(), valor: valor.to_owned() });
    }
}

/// El usuario eligió el comando `comando` de la extensión `id` en el menú del stream. Nunca
/// espera: la extensión lo recibe en su hilo (si corre, si lo declaró y si está activo). Un
/// comando que ya estaba esperando no se pide dos veces.
pub fn comando(id: &str, comando: &str) {
    if let Some(m) = MOTOR.get() {
        m.orden(motor::Orden::Comando { id: id.to_owned(), comando: comando.to_owned() });
    }
}

/// Cómo están los comandos y qué muestran los widgets de la extensión `id` (`None`: no corre o
/// todavía no cambió nada).
pub fn panel(id: &str) -> Option<Panel> {
    MOTOR.get()?.salidas.panel(id)
}

/// Un número que cambia cada vez que cambia algún [`panel`] (para no leerlos cada cuadro).
pub fn cambios_panel() -> u64 {
    MOTOR.get().map_or(0, |m| m.salidas.cambios_panel.load(Ordering::Relaxed))
}

/// Lo que la interfaz tiene que mostrar desde la última vez.
pub fn tomar_avisos() -> Vec<Aviso> {
    MOTOR.get().map(|m| m.salidas.tomar()).unwrap_or_default()
}

/// Cómo está la extensión `id` (`None`: no se cargó en esta sesión).
pub fn estado(id: &str) -> Option<Estado> {
    MOTOR.get()?.salidas.estado(id)
}

/// Un número que cambia cada vez que hay algo nuevo para [`tomar_avisos`] o [`estado`] (para no
/// mirar cada cuadro).
pub fn cambios() -> u64 {
    MOTOR.get().map_or(0, |m| m.salidas.cambios.load(Ordering::Relaxed))
}

/// Cuántos eventos se descartaron porque la cola estaba llena.
pub fn descartados() -> u64 {
    MOTOR.get().map_or(0, |m| m.salidas.descartados.load(Ordering::Relaxed))
}

/// Al cerrar la app: el hilo guarda lo que falte y termina. Los eventos que no llegó a pasar se
/// descartan (cerrar la app nunca espera a una extensión).
pub fn parar() {
    if let Some(m) = MOTOR.get() {
        m.parar();
    }
}

#[cfg(test)]
mod pruebas;
