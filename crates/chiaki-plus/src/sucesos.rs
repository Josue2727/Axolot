//! Lo que pasa en la grabación (empezó, terminó, se guardó un clip), para quien quiera
//! enterarse: la app lo pasa a las extensiones con código. Un solo oyente; si no hay, no hace
//! nada.

use std::sync::OnceLock;

/// Algo que pasó en la grabación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suceso {
    GrabacionIniciada,
    GrabacionDetenida { segundos: u32 },
    /// `archivo` es solo el nombre, sin la carpeta.
    ClipGuardado { archivo: String, segundos: u32, juego: Option<String> },
}

type Oyente = Box<dyn Fn(Suceso) + Send + Sync>;

static OYENTE: OnceLock<Oyente> = OnceLock::new();

/// Pone el oyente (solo el primero vale). Se llama desde el hilo de la grabación: tiene que
/// volver enseguida.
pub fn escuchar(f: impl Fn(Suceso) + Send + Sync + 'static) {
    if OYENTE.set(Box::new(f)).is_err() {
        tracing::debug!("plus: the recording listener was already set");
    }
}

pub(crate) fn emitir(s: Suceso) {
    if let Some(f) = OYENTE.get() {
        f(s);
    }
}
