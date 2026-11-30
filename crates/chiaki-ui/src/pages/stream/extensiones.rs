// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: las extensiones en el stream (fase 3): sus comandos en el menú rápido (`menu.rs`) y sus
//! widgets en el HUD (`hud.rs`).
//!
//! * Lo que se ve lo dibuja la app con lo que declaró el manifiesto (el nombre, el ícono de la
//!   lista de la app, el tipo de widget); de la extensión solo llegan los valores
//!   ([`chiaki_extensiones_codigo::panel`]), ya cortados y acotados por el motor.
//! * Solo las extensiones activas con código del mundo 0.2 que pidieron `menu.stream` o `hud`. En
//!   modo seguro no se carga ninguna: no sale nada.
//! * Los comandos van en un grupo por extensión, con su nombre en el título («Extensión ·
//!   Nombre»): no se pueden hacer pasar por los de la app. Si la extensión no corre, salen en
//!   gris con el motivo.
//! * Entre todas: hasta [`MAX_COMANDOS_MENU`] filas en el menú y [`MAX_WIDGETS_HUD`] widgets en
//!   el HUD. Los widgets se vuelven a leer solo si algo cambió y como mucho cada
//!   [`REFRESCO_HUD`].

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

use chiaki_extensiones::codigo::VersionMundo;
use chiaki_extensiones::manifiesto::TipoWidget;
use chiaki_extensiones::textos::Textos;
use chiaki_extensiones::{Capacidad, Cargadas, Manifiesto};
use chiaki_extensiones_codigo::panel::{
    formatear, fraccion, MAX_COMANDOS_MENU, MAX_WIDGETS_HUD, REFRESCO_HUD,
};
use chiaki_extensiones_codigo::{self as codigo, Estado, Panel, ValorWidget};
use chiaki_i18n::t;

use crate::icons::paths;

/// Un comando de una extensión, listo para su fila del menú.
#[derive(Clone, Debug, PartialEq)]
pub struct ComandoExt {
    /// Identifica la fila (la extensión y el comando) aunque cambie la lista.
    pub clave: u64,
    /// Identifica el grupo (la extensión).
    pub grupo: u64,
    pub ext: String,
    pub comando: String,
    /// El nombre de la extensión (en el título del grupo).
    pub nombre_ext: String,
    pub texto: String,
    /// Ruta del ícono ([`crate::icons::paths`]).
    pub icono: &'static str,
    pub valor: String,
    /// Se puede usar ahora (la extensión corre y no lo puso en gris).
    pub disponible: bool,
}

/// Un widget de una extensión, listo para el HUD.
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetExt {
    pub clave: u64,
    pub nombre: String,
    pub icono: Option<&'static str>,
    /// El valor como se muestra (`3 clips`, `12.5 %`, un texto).
    pub valor: String,
    /// En una barra, cuánto está llena (de 0 a 1).
    pub barra: Option<f32>,
}

/// El ícono de la app para un nombre de [`chiaki_extensiones::manifiesto::ICONOS`].
pub fn icono(nombre: &str) -> &'static str {
    match nombre {
        "estrella" => paths::STAR,
        "reloj" => paths::CLOCK,
        "idea" => paths::LIGHTBULB,
        "pulso" => paths::PULSE,
        "grafica" => paths::CHART,
        "marcador" => paths::MAP_PIN,
        "clip" => paths::SCISSORS,
        "pelicula" => paths::FILM,
        "grabar" => paths::RECORD,
        "mando" => paths::GAMEPAD,
        "recargar" => paths::REFRESH,
        "destellos" => paths::SPARKLES,
        "sol" => paths::SUN,
        "luna" => paths::MOON,
        "mas" => paths::PLUS,
        "listo" => paths::CHECK,
        "info" => paths::INFO,
        "editar" => paths::EDIT,
        "usuarios" => paths::USERS,
        // "comando" y cualquier otro.
        _ => paths::PLAY,
    }
}

fn clave(partes: &[&str]) -> u64 {
    let mut h = DefaultHasher::new();
    partes.hash(&mut h);
    h.finish()
}

/// Una extensión que puede mostrar algo en el stream, con cómo está ahora.
pub struct Fuente<'a> {
    pub id: &'a str,
    pub nombre: String,
    pub manifiesto: &'a Manifiesto,
    pub textos: &'a Textos,
    /// Cómo está su código (`None`: el motor todavía no la conoce).
    pub estado: Option<Estado>,
    pub panel: Panel,
}

/// Las extensiones activas con código del mundo 0.2 o más nuevo que pidieron `cap`, con su
/// estado y lo que muestran.
fn fuentes<'a>(c: &'a Cargadas, idioma: &str, cap: Capacidad) -> Vec<Fuente<'a>> {
    c.con_codigo()
        .filter_map(|e| {
            let m = e.manifiesto.as_ref()?;
            if !m.capacidades.contains(&cap) || m.version_mundo().is_none_or(|v| v < VersionMundo::V0_2) {
                return None;
            }
            Some(Fuente {
                id: &e.id,
                nombre: e.nombre(idioma).to_owned(),
                manifiesto: m,
                textos: &e.textos,
                estado: codigo::estado(&e.id),
                panel: codigo::panel(&e.id).unwrap_or_default(),
            })
        })
        .collect()
}

/// Las filas de los comandos de `fuentes` (hasta [`MAX_COMANDOS_MENU`] entre todas).
pub fn comandos_de(fuentes: &[Fuente], idioma: &str) -> Vec<ComandoExt> {
    let mut v = Vec::new();
    for f in fuentes {
        if f.manifiesto.comandos.is_empty() || !f.manifiesto.capacidades.contains(&Capacidad::MenuStream) {
            continue;
        }
        let grupo = clave(&[f.id]);
        for c in &f.manifiesto.comandos {
            if v.len() >= MAX_COMANDOS_MENU {
                return v;
            }
            let estado = f.panel.comando(&c.id);
            let (valor, disponible) = match &f.estado {
                Some(Estado::Corriendo) => (estado.valor, estado.activo),
                Some(Estado::Cargando) | None => (t!("stream.menu.ext_loading").to_owned(), false),
                Some(Estado::NoCargada(_) | Estado::Detenida(_)) => {
                    (t!("stream.menu.ext_stopped").to_owned(), false)
                }
            };
            v.push(ComandoExt {
                clave: clave(&[f.id, &c.id]),
                grupo,
                ext: f.id.to_owned(),
                comando: c.id.clone(),
                nombre_ext: f.nombre.clone(),
                texto: f.textos.comando(&c.id, idioma).unwrap_or(&c.nombre).to_owned(),
                icono: icono(c.icono),
                valor,
                disponible,
            });
        }
    }
    v
}

/// Los widgets visibles de `fuentes` (los de las que corren y ya tienen valor; hasta
/// [`MAX_WIDGETS_HUD`] entre todas).
pub fn widgets_de(fuentes: &[Fuente], idioma: &str) -> Vec<WidgetExt> {
    let mut v = Vec::new();
    for f in fuentes {
        if f.estado != Some(Estado::Corriendo) || !f.manifiesto.capacidades.contains(&Capacidad::Hud) {
            continue;
        }
        for w in &f.manifiesto.widgets {
            let Some(valor) = f.panel.widgets.get(&w.id) else {
                continue;
            };
            if v.len() >= MAX_WIDGETS_HUD {
                return v;
            }
            let unidad = |de_manifiesto: &str| {
                f.textos
                    .widget(&format!("{}.unidad", w.id), idioma)
                    .unwrap_or(de_manifiesto)
                    .to_owned()
            };
            let (texto, barra) = match (&w.tipo, valor) {
                (TipoWidget::Texto, ValorWidget::Texto(t)) => (t.clone(), None),
                (TipoWidget::Numero { decimales, unidad: u }, ValorWidget::Numero(n)) => {
                    (formatear(*n, *decimales, &unidad(u)), None)
                }
                (TipoWidget::Barra { min, max, decimales, unidad: u }, ValorWidget::Numero(n)) => {
                    (formatear(*n, *decimales, &unidad(u)), Some(fraccion(*n, *min, *max)))
                }
                // El motor no deja guardar un valor de otro tipo; por si acaso, no se muestra.
                _ => continue,
            };
            v.push(WidgetExt {
                clave: clave(&[f.id, &w.id]),
                nombre: f.textos.widget(&w.id, idioma).unwrap_or(&w.nombre).to_owned(),
                icono: w.icono.map(icono),
                valor: texto,
                barra,
            });
        }
    }
    v
}

/// Los comandos de las extensiones para el menú del stream, ahora. Sin extensiones con código
/// (lo normal), no lee nada más.
pub fn comandos() -> Vec<ComandoExt> {
    let c = chiaki_extensiones::cargadas();
    if c.con_codigo().next().is_none() {
        return Vec::new();
    }
    let idioma = crate::extensiones::idioma();
    comandos_de(&fuentes(&c, idioma, Capacidad::MenuStream), idioma)
}

/// El usuario eligió la fila `clave` del menú: el comando le llega a su extensión (sin
/// esperarla), si todavía está y se puede usar.
pub fn usar(clave: u64) {
    if let Some(c) = comandos().into_iter().find(|c| c.clave == clave && c.disponible) {
        codigo::comando(&c.ext, &c.comando);
    }
}

/// Los widgets del HUD, que se vuelven a leer solo cuando cambia algo y como mucho cada
/// [`REFRESCO_HUD`] (vive en el estado del stream; el snapshot de cada cuadro solo copia el
/// `Arc`).
#[derive(Debug, Default)]
pub struct HudExt {
    pub widgets: Arc<Vec<WidgetExt>>,
    visto: u64,
    leido: Option<Instant>,
}

impl HudExt {
    /// 1×/cuadro: vuelve a leer los widgets si hace falta.
    pub fn actualizar(&mut self, ahora: Instant) {
        self.actualizar_con(codigo::cambios_panel(), ahora, || {
            let c = chiaki_extensiones::cargadas();
            let idioma = crate::extensiones::idioma();
            widgets_de(&fuentes(&c, idioma, Capacidad::Hud), idioma)
        });
    }

    /// Con `cambios` (el contador de [`codigo::cambios_panel`]): lee con `leer` si cambió y ya
    /// pasó [`REFRESCO_HUD`] desde la última vez. Dice si leyó.
    pub fn actualizar_con(&mut self, cambios: u64, ahora: Instant, leer: impl FnOnce() -> Vec<WidgetExt>) -> bool {
        if cambios == self.visto || self.leido.is_some_and(|t| ahora.duration_since(t) < REFRESCO_HUD) {
            return false;
        }
        self.visto = cambios;
        self.leido = Some(ahora);
        let nuevos = leer();
        if *self.widgets != nuevos {
            self.widgets = Arc::new(nuevos);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chiaki_extensiones::manifiesto::{self, ICONOS};
    use chiaki_extensiones_codigo::{EstadoComando, Motivo};
    use std::time::Duration;

    const MANIFIESTO: &str = r#"
formato = 1
id = "marcas"
nombre = "Marcas"
version = "1.0.0"
autor = "Alguien"
licencia = "MIT"
mundo = "axolot:extension@0.2.0"
capacidades = ["menu.stream", "hud"]

[[comandos]]
id = "marcar"
nombre = "Marcar"
icono = "marcador"

[[comandos]]
id = "borrar"
nombre = "Borrar"

[[widgets]]
id = "n"
tipo = "numero"
nombre = "Marcas"
unidad = "x"

[[widgets]]
id = "meta"
tipo = "barra"
nombre = "Meta"
max = 4
icono = "estrella"

[[widgets]]
id = "ultima"
tipo = "texto"
nombre = "Última"
"#;

    fn fuente<'a>(m: &'a Manifiesto, t: &'a Textos, estado: Option<Estado>, panel: Panel) -> Fuente<'a> {
        Fuente { id: "marcas", nombre: "Marcas".into(), manifiesto: m, textos: t, estado, panel }
    }

    #[test]
    fn cada_icono_tiene_el_suyo() {
        let mut vistos = std::collections::HashSet::new();
        for n in ICONOS {
            let p = icono(n);
            assert!(vistos.insert(p), "{n} repite ícono");
            assert_eq!(p == paths::PLAY, n == manifiesto::ICONO_COMANDO, "{n}");
            assert!(crate::icons::ICONS.iter().any(|(q, _)| *q == p), "{n}: ícono sin registrar");
        }
        assert_eq!(icono("https://example.com/x.png"), paths::PLAY);
    }

    #[test]
    fn comandos_segun_el_estado() {
        let m = manifiesto::leer(MANIFIESTO).unwrap();
        let t = Textos::default();
        let mut panel = Panel::default();
        panel.comandos.insert("marcar".into(), EstadoComando { valor: "3".into(), activo: true });
        panel.comandos.insert("borrar".into(), EstadoComando { valor: String::new(), activo: false });
        let v = comandos_de(&[fuente(&m, &t, Some(Estado::Corriendo), panel.clone())], "es-419");
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].texto.as_str(), v[0].valor.as_str(), v[0].disponible), ("Marcar", "3", true));
        assert_eq!(v[0].icono, paths::MAP_PIN);
        assert_eq!((v[1].texto.as_str(), v[1].disponible), ("Borrar", false));
        assert_eq!(v[1].icono, paths::PLAY);
        assert_eq!(v[0].grupo, v[1].grupo);
        assert_ne!(v[0].clave, v[1].clave);
        // Detenida o todavía cargando: todo en gris, con el motivo.
        for e in [Some(Estado::Detenida(Motivo::Lenta)), Some(Estado::Cargando), None] {
            let v = comandos_de(&[fuente(&m, &t, e.clone(), panel.clone())], "es-419");
            assert!(v.iter().all(|c| !c.disponible && !c.valor.is_empty()), "{e:?}");
        }
        // Sin la capacidad (no debería pasar: el manifiesto no lo deja), nada.
        let mut sin = m.clone();
        sin.capacidades.retain(|c| *c != Capacidad::MenuStream);
        assert!(comandos_de(&[fuente(&sin, &t, Some(Estado::Corriendo), panel)], "es-419").is_empty());
    }

    #[test]
    fn el_menu_tiene_tope() {
        let m = manifiesto::leer(MANIFIESTO).unwrap();
        let t = Textos::default();
        let fuentes: Vec<_> = (0..20).map(|_| fuente(&m, &t, Some(Estado::Corriendo), Panel::default())).collect();
        assert_eq!(comandos_de(&fuentes, "es-419").len(), MAX_COMANDOS_MENU);
    }

    #[test]
    fn widgets_con_su_formato() {
        let m = manifiesto::leer(MANIFIESTO).unwrap();
        let t = Textos { idiomas: [("en".to_owned(), chiaki_extensiones::textos::leer("[widgets]\nn = \"Marks\"\n\"n.unidad\" = \"pcs\"\n").unwrap())].into() };
        let mut panel = Panel::default();
        // Sin valor, el widget no sale.
        assert!(widgets_de(&[fuente(&m, &t, Some(Estado::Corriendo), panel.clone())], "en").is_empty());
        panel.widgets.insert("n".into(), ValorWidget::Numero(3.0));
        panel.widgets.insert("meta".into(), ValorWidget::Numero(1.0));
        panel.widgets.insert("ultima".into(), ValorWidget::Texto("hola".into()));
        let v = widgets_de(&[fuente(&m, &t, Some(Estado::Corriendo), panel.clone())], "en");
        assert_eq!(v.len(), 3);
        assert_eq!((v[0].nombre.as_str(), v[0].valor.as_str(), v[0].barra), ("Marks", "3 pcs", None));
        assert_eq!((v[1].nombre.as_str(), v[1].valor.as_str(), v[1].barra), ("Meta", "1", Some(0.25)));
        assert_eq!(v[1].icono, Some(paths::STAR));
        assert_eq!((v[2].valor.as_str(), v[2].icono), ("hola", None));
        // En español no hay traducción: el nombre y la unidad del manifiesto.
        let v = widgets_de(&[fuente(&m, &t, Some(Estado::Corriendo), panel.clone())], "es-419");
        assert_eq!(v[0].valor, "3 pcs", "la de inglés, que es la de reserva");
        // Un valor de otro tipo no se muestra.
        panel.widgets.insert("ultima".into(), ValorWidget::Numero(1.0));
        assert_eq!(widgets_de(&[fuente(&m, &t, Some(Estado::Corriendo), panel.clone())], "en").len(), 2);
        // Si no corre, no hay widgets.
        assert!(widgets_de(&[fuente(&m, &t, Some(Estado::Detenida(Motivo::Lenta)), panel.clone())], "en").is_empty());
        // Tope entre todas.
        let muchas: Vec<_> = (0..5).map(|_| fuente(&m, &t, Some(Estado::Corriendo), panel.clone())).collect();
        assert_eq!(widgets_de(&muchas, "en").len(), MAX_WIDGETS_HUD);
    }

    /// El ejemplo de la guía, instalado: sale en el menú y en el HUD; en modo seguro, nada.
    #[test]
    fn en_modo_seguro_no_sale_nada() {
        use chiaki_extensiones::{instalar, paquete, registro};
        let base = std::env::temp_dir().join(format!(
            "axolot-ui-ext-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/extensiones/ejemplo-codigo/paquete");
        let p = paquete::analizar_bytes(&paquete::empaquetar(&dir).unwrap()).unwrap();
        instalar::instalar_en(&base, &p, chiaki_extensiones::Origen::Archivo).unwrap();
        let normal = registro::cargar_de(&base, false);
        let f = fuentes(&normal, "es-419", Capacidad::MenuStream);
        assert_eq!(f.len(), 1);
        // El motor no corre en las pruebas: el comando sale, pero en gris.
        let c = comandos_de(&f, "es-419");
        assert_eq!((c.len(), c[0].disponible), (1, false));
        assert_eq!(fuentes(&normal, "es-419", Capacidad::Hud).len(), 1);
        let seguro = registro::cargar_de(&base, true);
        assert!(fuentes(&seguro, "es-419", Capacidad::MenuStream).is_empty());
        assert!(fuentes(&seguro, "es-419", Capacidad::Hud).is_empty());
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Solo se vuelve a leer si cambió algo, y como mucho cada 250 ms.
    #[test]
    fn el_hud_se_lee_poco() {
        let mut h = HudExt::default();
        let t0 = Instant::now();
        let uno = || vec![WidgetExt { clave: 1, nombre: "a".into(), icono: None, valor: "1".into(), barra: None }];
        assert!(!h.actualizar_con(0, t0, || unreachable!()), "sin cambios, no lee");
        assert!(h.actualizar_con(1, t0, uno));
        assert_eq!(h.widgets.len(), 1);
        assert!(!h.actualizar_con(2, t0 + Duration::from_millis(100), || unreachable!()), "muy pronto");
        let antes = h.widgets.clone();
        assert!(h.actualizar_con(2, t0 + REFRESCO_HUD, uno));
        assert!(Arc::ptr_eq(&antes, &h.widgets), "lo mismo: el mismo Arc");
        assert!(h.actualizar_con(3, t0 + REFRESCO_HUD * 2, Vec::new));
        assert!(h.widgets.is_empty());
    }
}
