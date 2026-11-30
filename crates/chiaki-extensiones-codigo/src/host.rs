//! Lo que la app le da a una extensión (las funciones que importa el mundo WIT) y los datos de su
//! `Store`: sus límites de memoria, su almacén, sus ajustes y cuántos avisos y líneas lleva.
//!
//! Ninguna función de aquí devuelve un error a la extensión por pasarse de un límite: lo que
//! sobra se corta o se descarta, y se apunta en el registro de la app.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use wasmtime::{StoreLimits, StoreLimitsBuilder};

use crate::almacen::{self, Almacen};
use crate::bindings::mundo;
use crate::eventos::cortar;
use crate::Salidas;

/// Memoria de cada extensión (la lineal; la de la app no cuenta).
pub const MAX_MEMORIA: usize = 32 * 1024 * 1024;
/// Elementos de tabla de cada extensión.
pub const MAX_TABLA: usize = 10_000;
/// Instancias, tablas y memorias por extensión (un componente de Rust tiene unas pocas de cada).
pub const MAX_INSTANCIAS: usize = 16;
pub const MAX_TABLAS: usize = 16;
pub const MAX_MEMORIAS: usize = 4;

/// Avisos: título, texto y cuántos por minuto.
pub const MAX_TITULO: usize = 80;
pub const MAX_TEXTO: usize = 300;
pub const AVISOS_POR_MINUTO: usize = 5;
/// Registro: largo de cada línea y cuántas por minuto.
pub const MAX_LINEA: usize = 500;
pub const LINEAS_POR_MINUTO: usize = 30;

/// Cuántas cosas en un periodo (los avisos, las líneas del registro).
#[derive(Debug)]
pub struct Ventana {
    max: usize,
    periodo: Duration,
    marcas: VecDeque<Instant>,
    /// Cuántas se descartaron desde la última que se dejó pasar.
    pub descartadas: u64,
}

impl Ventana {
    pub fn new(max: usize, periodo: Duration) -> Self {
        Ventana { max, periodo, marcas: VecDeque::new(), descartadas: 0 }
    }

    /// ¿Se puede una más ahora?
    pub fn permitir(&mut self, ahora: Instant) -> bool {
        while self.marcas.front().is_some_and(|m| ahora.duration_since(*m) >= self.periodo) {
            self.marcas.pop_front();
        }
        if self.marcas.len() >= self.max {
            self.descartadas += 1;
            return false;
        }
        self.marcas.push_back(ahora);
        true
    }
}

/// Un aviso de una extensión, ya cortado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvisoDeExtension {
    pub id: String,
    pub nombre: String,
    pub titulo: String,
    pub texto: String,
}

/// Los datos del `Store` de una extensión.
pub struct Datos {
    pub id: String,
    pub nombre: String,
    pub limites: StoreLimits,
    pub avisos: Ventana,
    pub lineas: Ventana,
    pub almacen: Option<Almacen>,
    /// Los valores de sus ajustes (de todos los declarados).
    pub ajustes: BTreeMap<String, String>,
    pub salidas: Arc<Salidas>,
}

impl Datos {
    pub fn new(
        id: String,
        nombre: String,
        almacen: Option<Almacen>,
        ajustes: BTreeMap<String, String>,
        salidas: Arc<Salidas>,
    ) -> Self {
        Datos {
            id,
            nombre,
            limites: StoreLimitsBuilder::new()
                .memory_size(MAX_MEMORIA)
                .table_elements(MAX_TABLA)
                .instances(MAX_INSTANCIAS)
                .tables(MAX_TABLAS)
                .memories(MAX_MEMORIAS)
                .trap_on_grow_failure(true)
                .build(),
            avisos: Ventana::new(AVISOS_POR_MINUTO, Duration::from_secs(60)),
            lineas: Ventana::new(LINEAS_POR_MINUTO, Duration::from_secs(60)),
            almacen,
            ajustes,
            salidas,
        }
    }

    /// Escribe el almacén si cambió (después de cada llamada).
    pub fn escribir_almacen(&mut self) {
        if let Some(a) = &mut self.almacen {
            if let Err(e) = a.escribir() {
                tracing::warn!("extensions: {}: could not write its store: {e}", self.id);
            }
        }
    }
}

impl mundo::avisos::Host for Datos {
    fn notificar(&mut self, titulo: String, texto: String) {
        if !self.avisos.permitir(Instant::now()) {
            if self.avisos.descartadas == 1 || self.avisos.descartadas.is_multiple_of(50) {
                tracing::warn!(
                    "extensions: {}: more than {AVISOS_POR_MINUTO} notices a minute; dropping ({} so far)",
                    self.id,
                    self.avisos.descartadas
                );
            }
            return;
        }
        let aviso = AvisoDeExtension {
            id: self.id.clone(),
            nombre: self.nombre.clone(),
            titulo: cortar(&titulo, MAX_TITULO),
            texto: cortar(&texto, MAX_TEXTO),
        };
        self.salidas.aviso(crate::Aviso::DeExtension(aviso));
    }
}

impl mundo::almacen::Host for Datos {
    fn guardar(&mut self, clave: String, valor: Vec<u8>) -> Result<(), mundo::almacen::Fallo> {
        use mundo::almacen::Fallo as F;
        let Some(a) = &mut self.almacen else {
            return Err(F::NoSePudo);
        };
        a.guardar(&clave, valor).map_err(|f| match f {
            almacen::Fallo::Lleno => F::Lleno,
            almacen::Fallo::ClaveInvalida => F::ClaveInvalida,
            almacen::Fallo::ValorGrande => F::ValorGrande,
            almacen::Fallo::NoSePudo => F::NoSePudo,
        })
    }

    fn leer(&mut self, clave: String) -> Option<Vec<u8>> {
        self.almacen.as_ref()?.leer(&clave)
    }

    fn borrar(&mut self, clave: String) {
        if let Some(a) = &mut self.almacen {
            a.borrar(&clave);
        }
    }

    fn claves(&mut self) -> Vec<String> {
        self.almacen.as_ref().map(Almacen::claves).unwrap_or_default()
    }
}

impl mundo::ajustes::Host for Datos {
    fn valor(&mut self, clave: String) -> Option<String> {
        self.ajustes.get(&clave).cloned()
    }
}

impl mundo::registro::Host for Datos {
    fn escribir(&mut self, texto: String) {
        if !self.lineas.permitir(Instant::now()) {
            return;
        }
        tracing::info!("extension {}: {}", self.id, cortar(&texto, MAX_LINEA));
    }
}

impl mundo::tipos::Host for Datos {}

#[cfg(test)]
mod tests {
    use super::*;
    use mundo::almacen::Host as _;
    use mundo::avisos::Host as _;
    use proptest::prelude::*;

    fn datos(almacen: Option<Almacen>) -> (Datos, Arc<Salidas>) {
        let salidas = Arc::new(Salidas::default());
        let d = Datos::new("prueba".into(), "Prueba".into(), almacen, BTreeMap::new(), salidas.clone());
        (d, salidas)
    }

    #[test]
    fn ventana() {
        let mut v = Ventana::new(2, Duration::from_secs(60));
        let t = Instant::now();
        assert!(v.permitir(t));
        assert!(v.permitir(t));
        assert!(!v.permitir(t + Duration::from_secs(59)));
        assert!(v.permitir(t + Duration::from_secs(60)));
        assert_eq!(v.descartadas, 1);
    }

    #[test]
    fn sin_almacen_no_guarda() {
        let (mut d, _) = datos(None);
        assert_eq!(d.guardar("k".into(), vec![1]), Err(mundo::almacen::Fallo::NoSePudo));
        assert_eq!(d.leer("k".into()), None);
        assert!(d.claves().is_empty());
    }

    proptest! {
        /// Avisos con cualquier texto: llegan cortados, sin controles, y nunca más de 5 por
        /// minuto.
        #[test]
        fn avisos_al_azar(avisos in proptest::collection::vec((any::<String>(), any::<String>()), 0..20)) {
            let (mut d, salidas) = datos(None);
            let n = avisos.len();
            for (t, x) in avisos {
                d.notificar(t, x);
            }
            let llegados = salidas.tomar();
            prop_assert_eq!(llegados.len(), n.min(AVISOS_POR_MINUTO));
            for a in llegados {
                let crate::Aviso::DeExtension(a) = a else { unreachable!() };
                prop_assert!(a.titulo.chars().count() <= MAX_TITULO);
                prop_assert!(a.texto.chars().count() <= MAX_TEXTO);
                prop_assert!(!a.titulo.chars().chain(a.texto.chars()).any(char::is_control));
            }
        }

        /// Las funciones del almacén con cualquier clave y valor: nunca fallan de otra forma
        /// que con sus errores.
        #[test]
        fn almacen_al_azar(ops in proptest::collection::vec((0u8..4, any::<String>(), proptest::collection::vec(any::<u8>(), 0..2048)), 0..60)) {
            let dir = std::env::temp_dir().join(format!("axolot-host-{}-{}", std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
            let (mut d, _) = datos(Some(Almacen::abrir(&dir)));
            for (op, k, v) in ops {
                match op {
                    0 => { let _ = d.guardar(k, v); }
                    1 => { let _ = d.leer(k); }
                    2 => d.borrar(k),
                    _ => { let _ = d.claves(); }
                }
            }
            d.escribir_almacen();
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
