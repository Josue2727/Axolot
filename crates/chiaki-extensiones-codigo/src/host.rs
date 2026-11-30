//! Lo que la app le da a una extensión (las funciones que importa el mundo WIT) y los datos de su
//! `Store`: sus límites de memoria, su almacén, sus ajustes, sus comandos y widgets, y cuántos
//! avisos y líneas lleva.
//!
//! Ninguna función de aquí devuelve un error a la extensión por pasarse de un límite: lo que
//! sobra se corta o se descarta, y se apunta en el registro de la app.
//!
//! Las funciones son las mismas en las dos versiones del mundo (0.1 y 0.2): cada versión tiene
//! sus propios tipos generados, así que [`enlazar_version!`] escribe para cada una lo que llama a
//! las de aquí.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chiaki_extensiones::manifiesto::{ComandoDeclarado, TipoWidget, WidgetDeclarado};
use wasmtime::{StoreLimits, StoreLimitsBuilder};

use crate::almacen::{self, Almacen};
use crate::eventos::cortar;
use crate::panel::{EstadoComando, Panel, ValorWidget, MAX_TEXTO_WIDGET, MAX_VALOR_COMANDO};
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

/// Los fallos del almacén, sin los tipos de una versión del mundo.
pub use almacen::Fallo as FalloAlmacen;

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
    /// Sus comandos y widgets declarados (vacíos sin las capacidades `menu.stream` y `hud`).
    pub comandos: Vec<ComandoDeclarado>,
    pub widgets: Vec<WidgetDeclarado>,
    /// Lo que muestra en el stream ahora, y si cambió desde que se publicó.
    pub panel: Panel,
    pub panel_cambio: bool,
    /// Llamadas al menú o al HUD que se ignoraron (para no llenar el registro).
    pub ignoradas: u64,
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
            comandos: Vec::new(),
            widgets: Vec::new(),
            panel: Panel::default(),
            panel_cambio: false,
            ignoradas: 0,
        }
    }

    /// Con sus comandos y widgets declarados, y lo que mostraba antes (si se rehace la
    /// instancia).
    pub fn con_panel(
        mut self,
        comandos: Vec<ComandoDeclarado>,
        widgets: Vec<WidgetDeclarado>,
        panel: Panel,
    ) -> Self {
        self.comandos = comandos;
        self.widgets = widgets;
        self.panel = panel;
        self
    }

    /// Escribe el almacén si cambió (después de cada llamada).
    pub fn escribir_almacen(&mut self) {
        if let Some(a) = &mut self.almacen {
            if let Err(e) = a.escribir() {
                tracing::warn!("extensions: {}: could not write its store: {e}", self.id);
            }
        }
    }

    /// Una llamada al menú o al HUD que no hace nada (un id que no declaró, otro tipo…).
    fn ignorar(&mut self, que: &str) {
        self.ignoradas += 1;
        if self.ignoradas == 1 || self.ignoradas.is_multiple_of(100) {
            tracing::warn!(
                "extensions: {}: {que} ignored ({} so far)",
                self.id,
                self.ignoradas
            );
        }
    }

    // -- avisos ----------------------------------------------------------------------------

    pub fn notificar(&mut self, titulo: String, texto: String) {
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

    // -- almacen ---------------------------------------------------------------------------

    pub fn guardar(&mut self, clave: String, valor: Vec<u8>) -> Result<(), FalloAlmacen> {
        let Some(a) = &mut self.almacen else {
            return Err(FalloAlmacen::NoSePudo);
        };
        a.guardar(&clave, valor)
    }

    pub fn leer(&mut self, clave: String) -> Option<Vec<u8>> {
        self.almacen.as_ref()?.leer(&clave)
    }

    pub fn borrar(&mut self, clave: String) {
        if let Some(a) = &mut self.almacen {
            a.borrar(&clave);
        }
    }

    pub fn claves(&mut self) -> Vec<String> {
        self.almacen.as_ref().map(Almacen::claves).unwrap_or_default()
    }

    // -- ajustes y registro ----------------------------------------------------------------

    pub fn valor(&mut self, clave: String) -> Option<String> {
        self.ajustes.get(&clave).cloned()
    }

    pub fn escribir(&mut self, texto: String) {
        if !self.lineas.permitir(Instant::now()) {
            return;
        }
        tracing::info!("extension {}: {}", self.id, cortar(&texto, MAX_LINEA));
    }

    // -- menu (0.2) ------------------------------------------------------------------------

    /// El comando `comando`, si lo declaró.
    fn declarado(&self, comando: &str) -> bool {
        self.comandos.iter().any(|c| c.id == comando)
    }

    /// Cómo está el comando `comando` (lo crea como de entrada si no estaba).
    fn estado_comando(&mut self, comando: String) -> &mut EstadoComando {
        self.panel.comandos.entry(comando).or_default()
    }

    pub fn poner_valor(&mut self, comando: String, valor: String) {
        if !self.declarado(&comando) {
            return self.ignorar("a menu value for an undeclared command");
        }
        let valor = cortar(&valor, MAX_VALOR_COMANDO);
        let e = self.estado_comando(comando);
        if e.valor != valor {
            e.valor = valor;
            self.panel_cambio = true;
        }
        self.panel.sin_lo_de_entrada();
    }

    pub fn activar(&mut self, comando: String, activo: bool) {
        if !self.declarado(&comando) {
            return self.ignorar("enabling an undeclared command");
        }
        let e = self.estado_comando(comando);
        if e.activo != activo {
            e.activo = activo;
            self.panel_cambio = true;
        }
        self.panel.sin_lo_de_entrada();
    }

    // -- hud (0.2) -------------------------------------------------------------------------

    fn widget(&self, id: &str) -> Option<&WidgetDeclarado> {
        self.widgets.iter().find(|w| w.id == id)
    }

    fn poner_widget(&mut self, widget: String, valor: ValorWidget) {
        if self.panel.widgets.get(&widget) != Some(&valor) {
            self.panel.widgets.insert(widget, valor);
            self.panel_cambio = true;
        }
    }

    pub fn poner_texto(&mut self, widget: String, texto: String) {
        if !matches!(self.widget(&widget).map(|w| &w.tipo), Some(TipoWidget::Texto)) {
            return self.ignorar("text for a widget that is not a declared `texto`");
        }
        self.poner_widget(widget, ValorWidget::Texto(cortar(&texto, MAX_TEXTO_WIDGET)));
    }

    pub fn poner_numero(&mut self, widget: String, valor: f64) {
        let Some(v) = self.widget(&widget).and_then(|w| w.acotar(valor)) else {
            return self.ignorar("a number for a widget that is not a declared `numero` or `barra` (or not a number)");
        };
        self.poner_widget(widget, ValorWidget::Numero(v));
    }

    pub fn ocultar(&mut self, widget: String) {
        if self.widget(&widget).is_none() {
            return self.ignorar("hiding an undeclared widget");
        }
        if self.panel.widgets.remove(&widget).is_some() {
            self.panel_cambio = true;
        }
    }
}

/// Lo que cada versión del mundo le pide a la app (`$v` es su módulo en `bindings`): las mismas
/// funciones de [`Datos`], con sus tipos.
macro_rules! enlazar_version {
    ($v:ident) => {
        const _: () = {
            use crate::bindings::$v::mundo as m;

            impl m::avisos::Host for Datos {
                fn notificar(&mut self, titulo: String, texto: String) {
                    Datos::notificar(self, titulo, texto)
                }
            }

            impl m::almacen::Host for Datos {
                fn guardar(&mut self, clave: String, valor: Vec<u8>) -> Result<(), m::almacen::Fallo> {
                    Datos::guardar(self, clave, valor).map_err(|f| match f {
                        FalloAlmacen::Lleno => m::almacen::Fallo::Lleno,
                        FalloAlmacen::ClaveInvalida => m::almacen::Fallo::ClaveInvalida,
                        FalloAlmacen::ValorGrande => m::almacen::Fallo::ValorGrande,
                        FalloAlmacen::NoSePudo => m::almacen::Fallo::NoSePudo,
                    })
                }

                fn leer(&mut self, clave: String) -> Option<Vec<u8>> {
                    Datos::leer(self, clave)
                }

                fn borrar(&mut self, clave: String) {
                    Datos::borrar(self, clave)
                }

                fn claves(&mut self) -> Vec<String> {
                    Datos::claves(self)
                }
            }

            impl m::ajustes::Host for Datos {
                fn valor(&mut self, clave: String) -> Option<String> {
                    Datos::valor(self, clave)
                }
            }

            impl m::registro::Host for Datos {
                fn escribir(&mut self, texto: String) {
                    Datos::escribir(self, texto)
                }
            }

            impl m::tipos::Host for Datos {}
        };
    };
}

enlazar_version!(v01);
enlazar_version!(v02);

impl crate::bindings::v02::mundo::menu::Host for Datos {
    fn poner_valor(&mut self, comando: String, valor: String) {
        Datos::poner_valor(self, comando, valor)
    }

    fn activar(&mut self, comando: String, activo: bool) {
        Datos::activar(self, comando, activo)
    }
}

impl crate::bindings::v02::mundo::hud::Host for Datos {
    fn poner_texto(&mut self, widget: String, texto: String) {
        Datos::poner_texto(self, widget, texto)
    }

    fn poner_numero(&mut self, widget: String, valor: f64) {
        Datos::poner_numero(self, widget, valor)
    }

    fn ocultar(&mut self, widget: String) {
        Datos::ocultar(self, widget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chiaki_extensiones::manifiesto::TipoWidget;
    use proptest::prelude::*;

    fn datos(almacen: Option<Almacen>) -> (Datos, Arc<Salidas>) {
        let salidas = Arc::new(Salidas::default());
        let d = Datos::new("prueba".into(), "Prueba".into(), almacen, BTreeMap::new(), salidas.clone());
        (d, salidas)
    }

    /// Con un comando (`marcar`) y tres widgets: `texto`, `numero` y una `barra` de 0 a 10.
    fn con_panel() -> Datos {
        let w = |id: &str, tipo| WidgetDeclarado { id: id.into(), nombre: id.into(), icono: None, tipo };
        datos(None).0.con_panel(
            vec![ComandoDeclarado { id: "marcar".into(), nombre: "Marcar".into(), icono: "marcador" }],
            vec![
                w("texto", TipoWidget::Texto),
                w("numero", TipoWidget::Numero { decimales: 0, unidad: String::new() }),
                w("barra", TipoWidget::Barra { min: 0.0, max: 10.0, decimales: 0, unidad: String::new() }),
            ],
            Panel::default(),
        )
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
        assert_eq!(d.guardar("k".into(), vec![1]), Err(FalloAlmacen::NoSePudo));
        assert_eq!(d.leer("k".into()), None);
        assert!(d.claves().is_empty());
    }

    /// Solo cambia lo declarado y del tipo que es; lo demás se ignora sin fallar.
    #[test]
    fn menu_y_hud_solo_lo_declarado() {
        let mut d = con_panel();
        d.poner_valor("otro".into(), "x".into());
        d.activar("otro".into(), false);
        d.poner_texto("numero".into(), "x".into());
        d.poner_numero("texto".into(), 1.0);
        d.poner_numero("numero".into(), f64::NAN);
        d.poner_numero("barra".into(), f64::INFINITY);
        d.ocultar("otro".into());
        assert_eq!(d.panel, Panel::default());
        assert!(!d.panel_cambio);
        assert_eq!(d.ignoradas, 7);

        d.poner_valor("marcar".into(), " 3 marcas\n".into());
        d.activar("marcar".into(), false);
        d.poner_texto("texto".into(), "hola".into());
        d.poner_numero("numero".into(), 2.5);
        d.poner_numero("barra".into(), 99.0);
        assert!(d.panel_cambio);
        assert_eq!(d.panel.comandos["marcar"], EstadoComando { valor: "3 marcas".into(), activo: false });
        assert_eq!(d.panel.widgets["texto"], ValorWidget::Texto("hola".into()));
        assert_eq!(d.panel.widgets["numero"], ValorWidget::Numero(2.5));
        // La barra, acotada a su máximo.
        assert_eq!(d.panel.widgets["barra"], ValorWidget::Numero(10.0));
        // Volver a lo de entrada no deja nada guardado; ocultar quita el valor.
        d.poner_valor("marcar".into(), String::new());
        d.activar("marcar".into(), true);
        d.ocultar("texto".into());
        assert!(d.panel.comandos.is_empty());
        assert!(!d.panel.widgets.contains_key("texto"));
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
                prop_assert!(!a.titulo.chars().chain(a.texto.chars()).any(chiaki_extensiones::manifiesto::caracter_raro));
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

        /// El menú y el HUD con cualquier id, texto y número: lo guardado son solo los ids
        /// declarados, con los textos cortados y sin caracteres raros, y los números finitos y
        /// dentro de su rango.
        #[test]
        fn menu_y_hud_al_azar(ops in proptest::collection::vec(
            (0u8..5, prop_oneof![Just("marcar".to_owned()), Just("texto".to_owned()), Just("numero".to_owned()), Just("barra".to_owned()), any::<String>()],
             any::<String>(), any::<f64>(), any::<bool>()), 0..80)) {
            let mut d = con_panel();
            for (op, id, texto, n, si) in ops {
                match op {
                    0 => d.poner_valor(id, texto),
                    1 => d.activar(id, si),
                    2 => d.poner_texto(id, texto),
                    3 => d.poner_numero(id, n),
                    _ => d.ocultar(id),
                }
            }
            prop_assert!(d.panel.comandos.keys().all(|k| k == "marcar"));
            for e in d.panel.comandos.values() {
                prop_assert!(e.valor.chars().count() <= MAX_VALOR_COMANDO);
                prop_assert!(!e.valor.chars().any(chiaki_extensiones::manifiesto::caracter_raro));
            }
            prop_assert!(d.panel.widgets.len() <= 3);
            for (k, v) in &d.panel.widgets {
                match (k.as_str(), v) {
                    ("texto", ValorWidget::Texto(t)) => {
                        prop_assert!(t.chars().count() <= MAX_TEXTO_WIDGET);
                        prop_assert!(!t.chars().any(chiaki_extensiones::manifiesto::caracter_raro));
                    }
                    ("numero", ValorWidget::Numero(n)) => prop_assert!(n.is_finite()),
                    ("barra", ValorWidget::Numero(n)) => prop_assert!((0.0..=10.0).contains(n)),
                    otro => prop_assert!(false, "{otro:?}"),
                }
            }
        }
    }
}
