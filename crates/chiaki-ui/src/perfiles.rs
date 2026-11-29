//! Extra: los perfiles («¿Quién juega?»): quién juega, con qué color de ajolote, y cambiar de
//! uno a otro sin reiniciar.
//!
//! Cada perfil es su propio `profiles/<nombre>.ini` (consolas, cuentas y ajustes); el
//! principal es `settings.ini` (nombre vacío). Lo que se muestra de cada uno (nombre visible,
//! color y si es el invitado) va en `plus/perfiles` de la INI base, que comparten todos, como
//! una lista de [`crate::lista_ini`]: `nombre + visible + color + "" + "" + tipo + icono`. Las
//! dos columnas vacías eran las de un PIN que ya no existe: siguen ahí para que lo guardado antes
//! se lea igual (y lo que tengan se ignora). El ícono es una pose del ajolote o el nombre de la
//! copia de una imagen propia (ver [`crate::avatares`]). La pantalla está en
//! `pages::quien_juega`.

use std::sync::Mutex;

use chiaki_i18n::t;
use gpui::{AsyncApp, Context, WeakEntity};

use crate::app::{AppShell, Route};
use crate::components::{ToastData, ToastKind};
use crate::consola::TipoConsola;
use crate::lista_ini;
use crate::mascota::{self, Pelaje, Pose};
use crate::recientes;

/// Largo máximo del nombre visible de un perfil (en letras).
pub const LARGO_NOMBRE: usize = 24;

/// Lo guardado de un perfil.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    /// `""` = el principal.
    pub nombre: String,
    /// Cómo se muestra (vacío = el nombre, o «Principal»).
    pub visible: String,
    /// Id de [`mascota::PELAJES`] (vacío = uno según el nombre).
    pub color: String,
    /// `"invitado"` para el perfil de invitado.
    pub tipo: String,
    /// El ícono (ver [`Icono::leer`]; vacío = el ajolote con gorrito).
    pub icono: String,
}

/// Un perfil para mostrar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Perfil {
    pub nombre: String,
    pub visible: String,
    pub color: &'static str,
    pub invitado: bool,
    pub icono: Icono,
}

impl Perfil {
    pub fn pelaje(&self) -> &'static Pelaje {
        mascota::buscar(self.color)
    }
}

/// El ícono de un perfil.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Icono {
    /// El ajolote, del color del perfil, en una de las [`Icono::AJOLOTES`].
    Ajolote(Pose),
    /// Su imagen: el nombre de la copia en `avatares/` (ver [`crate::avatares`]). Si falta, se
    /// ve el ajolote con gorrito.
    Imagen(String),
}

impl Default for Icono {
    fn default() -> Self {
        Icono::Ajolote(Pose::Cabeza)
    }
}

/// Cómo empieza el valor guardado de una imagen propia (`imagen:avatar-<n>.png`).
const ICONO_IMAGEN: &str = "imagen:";

impl Icono {
    /// Los ajolotes para elegir (con gorrito, sin gorrito y entero con el mando).
    pub const AJOLOTES: [Pose; 3] = [Pose::Cabeza, Pose::SinGorro, Pose::Cuerpo];

    /// Lo guardado en `plus/perfiles`; vacío, desconocido o una imagen con un nombre que no es
    /// de una copia = el ajolote con gorrito.
    pub fn leer(v: &str) -> Icono {
        let v = v.trim();
        if let Some(nombre) = v.strip_prefix(ICONO_IMAGEN) {
            return if crate::avatares::es_nombre_valido(nombre) {
                Icono::Imagen(nombre.to_owned())
            } else {
                Icono::default()
            };
        }
        Self::AJOLOTES
            .into_iter()
            .find(|p| *p != Pose::Cabeza && p.id() == v)
            .map_or_else(Icono::default, Icono::Ajolote)
    }

    /// Lo que se guarda (el de siempre, vacío).
    pub fn valor(&self) -> String {
        match self {
            Icono::Ajolote(Pose::Cabeza) => String::new(),
            Icono::Ajolote(p) => p.id().to_owned(),
            Icono::Imagen(n) => format!("{ICONO_IMAGEN}{n}"),
        }
    }

    /// El nombre de la copia, si es una imagen propia.
    pub fn imagen(&self) -> Option<&str> {
        match self {
            Icono::Imagen(n) => Some(n),
            Icono::Ajolote(_) => None,
        }
    }

    /// El nombre de una pose para elegirla.
    pub fn nombre_de(pose: Pose) -> &'static str {
        match pose {
            Pose::Cabeza => t!("perfiles.icono_gorro"),
            Pose::SinGorro => t!("perfiles.icono_sin_gorro"),
            Pose::Cuerpo => t!("perfiles.icono_mando"),
        }
    }
}

/// Borra las copias de imágenes que ya no usa ningún perfil (después de guardar, de borrar un
/// perfil y al cancelar el formulario).
pub fn limpiar_avatares(s: &chiaki_settings::Settings) {
    let metas = leer_meta(&s.plus_perfiles());
    let en_uso: Vec<String> = metas
        .iter()
        .filter_map(|m| Icono::leer(&m.icono).imagen().map(str::to_owned))
        .collect();
    let en_uso: Vec<&str> = en_uso.iter().map(String::as_str).collect();
    crate::avatares::limpiar(&en_uso);
}

pub const TIPO_INVITADO: &str = "invitado";

pub fn leer_meta(texto: &str) -> Vec<Meta> {
    lista_ini::leer(texto)
        .into_iter()
        .filter_map(|c| {
            let mut c = c.into_iter();
            Some(Meta {
                nombre: c.next()?,
                visible: c.next().unwrap_or_default(),
                color: c.next().unwrap_or_default(),
                // Las dos del PIN de antes, que no se usan.
                tipo: c.nth(2).unwrap_or_default(),
                icono: c.next().unwrap_or_default(),
            })
        })
        .collect()
}

pub fn escribir_meta(lista: &[Meta]) -> String {
    lista_ini::escribir(lista.iter().map(|m| {
        [
            m.nombre.as_str(),
            m.visible.as_str(),
            m.color.as_str(),
            "",
            "",
            m.tipo.as_str(),
            m.icono.as_str(),
        ]
    }))
}

/// Un color de ajolote para quien todavía no eligió: siempre el mismo para el mismo nombre.
pub fn color_por_nombre(nombre: &str) -> &'static str {
    if nombre.is_empty() {
        return mascota::PELAJES[0].id;
    }
    let suma = nombre
        .bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    mascota::PELAJES[suma as usize % mascota::PELAJES.len()].id
}

/// Todos los perfiles: el principal primero y después los de `profiles`, en su orden.
pub fn lista_de(profiles: &[String], meta: &[Meta]) -> Vec<Perfil> {
    std::iter::once(String::new())
        .chain(profiles.iter().filter(|p| !p.is_empty()).cloned())
        .map(|nombre| {
            let m = meta.iter().find(|m| m.nombre == nombre);
            let invitado = m.is_some_and(|m| m.tipo == TIPO_INVITADO);
            let visible = m
                .map(|m| m.visible.trim().to_owned())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| {
                    if nombre.is_empty() {
                        t!("perfiles.principal").to_owned()
                    } else {
                        nombre.clone()
                    }
                });
            let color = m
                .map(|m| m.color.as_str())
                .filter(|c| mascota::PELAJES.iter().any(|p| p.id == *c))
                .map(|c| mascota::buscar(c).id)
                .unwrap_or_else(|| color_por_nombre(&nombre));
            let icono = m.map(|m| Icono::leer(&m.icono)).unwrap_or_default();
            Perfil {
                icono,
                nombre,
                visible,
                color,
                invitado,
            }
        })
        .collect()
}

/// Los perfiles según los ajustes.
pub fn lista(s: &chiaki_settings::Settings) -> Vec<Perfil> {
    lista_de(s.profiles(), &leer_meta(&s.plus_perfiles()))
}

/// Cambia lo guardado de `nombre` (lo crea si no estaba). Hay que guardar los ajustes después.
fn cambiar_meta(s: &mut chiaki_settings::Settings, nombre: &str, f: impl FnOnce(&mut Meta)) {
    let mut lista = leer_meta(&s.plus_perfiles());
    let i = match lista.iter().position(|m| m.nombre == nombre) {
        Some(i) => i,
        None => {
            lista.push(Meta {
                nombre: nombre.to_owned(),
                ..Meta::default()
            });
            lista.len() - 1
        }
    };
    f(&mut lista[i]);
    s.set_plus_perfiles(escribir_meta(&lista));
}

/// ¿El perfil abierto es el invitado?
pub fn es_invitado(s: &chiaki_settings::Settings) -> bool {
    perfil_actual(s).invitado
}

// ---------------------------------------------------------------------------
// Crear, editar y borrar
// ---------------------------------------------------------------------------

/// Lo que se está escribiendo en «Nuevo perfil» o «Editar perfil».
#[derive(Clone, Debug, Default)]
pub struct Borrador {
    /// `None` = perfil nuevo; `Some(nombre)` = editar ese (`""` = el principal).
    pub editando: Option<String>,
    /// El nombre visible.
    pub nombre: String,
    pub color: &'static str,
    /// Empezar con los ajustes del perfil abierto (si no, de cero).
    pub copiar: bool,
    pub invitado: bool,
    pub icono: Icono,
}

/// El nombre, limpio, si se puede usar: no vacío, no muy largo y sin chocar con otro perfil
/// (ni por el nombre visible ni por el archivo, que cambia lo que no es letra o número por
/// `_`). Al editar, el propio perfil no cuenta.
pub fn validar_nombre(
    nombre: &str,
    editando: Option<&str>,
    lista: &[Perfil],
) -> Result<String, &'static str> {
    let nombre = nombre.trim();
    if nombre.is_empty() {
        return Err(t!("perfiles.falta_nombre"));
    }
    if nombre.chars().count() > LARGO_NOMBRE {
        return Err(t!("perfiles.nombre_largo"));
    }
    let archivo =
        |n: &str| chiaki_settings::app_paths::settings_file_in(std::path::Path::new(""), n);
    let choca = lista
        .iter()
        .filter(|p| Some(p.nombre.as_str()) != editando)
        .any(|p| {
            p.visible.to_lowercase() == nombre.to_lowercase()
                || (editando.is_none()
                    && !p.nombre.is_empty()
                    && archivo(&p.nombre) == archivo(nombre))
        });
    if choca {
        return Err(t!("perfiles.nombre_usado"));
    }
    Ok(nombre.to_owned())
}

/// Crea el perfil `nombre` (sin abrirlo): su INI (con los ajustes del abierto o de cero) y lo
/// que se muestra de él.
pub fn crear(shell: &mut AppShell, nombre: &str, b: &Borrador) -> Result<(), String> {
    let mut s = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    s.plus_crear_perfil(nombre, b.copiar && !b.invitado)
        .map_err(|e| e.to_string())?;
    cambiar_meta(&mut s, nombre, |m| {
        m.visible = nombre.to_owned();
        m.color = b.color.to_owned();
        m.icono = b.icono.valor();
        m.tipo = if b.invitado {
            TIPO_INVITADO.to_owned()
        } else {
            String::new()
        };
    });
    s.save().map_err(|e| e.to_string())?;
    limpiar_avatares(&s);
    Ok(())
}

/// Guarda lo editado de `editando`: nombre visible, color e ícono (el archivo no cambia de
/// nombre).
pub fn editar(
    shell: &mut AppShell,
    editando: &str,
    nombre: &str,
    b: &Borrador,
) -> Result<(), String> {
    let mut s = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    cambiar_meta(&mut s, editando, |m| {
        m.visible = nombre.to_owned();
        m.color = b.color.to_owned();
        m.icono = b.icono.valor();
    });
    s.save().map_err(|e| e.to_string())?;
    limpiar_avatares(&s);
    Ok(())
}

/// Borra el perfil `nombre` (ni el principal ni el abierto): sus consolas y su cuenta salen de
/// su INI, deja la lista y se olvida lo que se mostraba de él.
pub fn borrar(shell: &mut AppShell, nombre: &str, cx: &mut Context<AppShell>) {
    if nombre.is_empty() || nombre == actual() {
        return;
    }
    let r = {
        let mut s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        s.delete_profile(nombre).and_then(|()| {
            let lista: Vec<Meta> = leer_meta(&s.plus_perfiles())
                .into_iter()
                .filter(|m| m.nombre != nombre)
                .collect();
            s.set_plus_perfiles(escribir_meta(&lista));
            if s.plus_perfil_activo().as_deref() == Some(nombre) {
                s.set_plus_perfil_activo(String::new());
            }
            // Era el de «Al abrir»: se vuelve a preguntar.
            if AlAbrir::de(&s) == AlAbrir::Siempre(nombre.to_owned()) {
                AlAbrir::Preguntar.poner(&mut s);
            }
            let r = s.save();
            if r.is_ok() {
                limpiar_avatares(&s);
            }
            r
        })
    };
    match r {
        Ok(()) => {
            // Su cuenta de Xbox se va con él.
            let ruta = crate::backend::xbox::ruta_cuenta_de(nombre);
            if let Err(e) = chiaki_xbox::guardado::borrar(&ruta) {
                tracing::warn!("profiles: could not delete the profile's Xbox account: {e}");
            }
            tracing::info!("profiles: profile deleted");
            shell.push_toast(
                ToastData::new(ToastKind::Success, t!("perfiles.borrado")),
                cx,
            );
        }
        Err(e) => {
            tracing::warn!("profiles: could not delete the profile: {e}");
            shell.push_toast(
                ToastData::new(ToastKind::Danger, t!("perfiles.no_se_borro"))
                    .message(e.to_string()),
                cx,
            );
        }
    }
    cx.notify();
}

/// Una consola de un perfil, para su tarjeta: solo el tipo y el nombre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsolaDePerfil {
    pub tipo: TipoConsola,
    pub nombre: String,
}

/// Lo que tiene un perfil, para las etiquetas de «¿Quién juega?».
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resumen {
    /// Tiene cuenta de PlayStation o alguna PlayStation vinculada.
    pub playstation: bool,
    /// Sus consolas (ver [`consolas_de_perfil`]).
    pub consolas: Vec<ConsolaDePerfil>,
}

/// De lo que hay en un perfil, lo que sale en su tarjeta: solo las PlayStation vinculadas a él.
/// La capturadora es del equipo (también la PS3, que llega por ella) y la cuenta de Xbox es una
/// para todos: saldrían en todos los perfiles. Sin nombre, el del modelo.
pub fn consolas_de_perfil(
    cosas: impl IntoIterator<Item = (recientes::Clase, String)>,
) -> Vec<ConsolaDePerfil> {
    cosas
        .into_iter()
        .filter_map(|(clase, nombre)| {
            let tipo = match clase {
                recientes::Clase::Ps5 => TipoConsola::Ps5,
                recientes::Clase::Ps4 => TipoConsola::Ps4,
                recientes::Clase::Xbox | recientes::Clase::Captura | recientes::Clase::Ps3 => {
                    return None
                }
            };
            let nombre = nombre.trim();
            Some(ConsolaDePerfil {
                tipo,
                nombre: if nombre.is_empty() {
                    tipo.nombre().to_owned()
                } else {
                    nombre.to_owned()
                },
            })
        })
        .collect()
}

/// El resumen de un perfil. De sus consolas solo se lee el tipo y el nombre (nada de claves),
/// y no salen las que ocultó en Inicio.
pub fn resumen(s: &chiaki_settings::Settings) -> Resumen {
    let consolas = consolas_de_perfil(
        s.registered_hosts()
            .into_iter()
            .filter(|h| !s.hidden_host_hidden(h.server_mac))
            .map(|h| {
                let clase = if h.target.is_ps5() {
                    recientes::Clase::Ps5
                } else {
                    recientes::Clase::Ps4
                };
                (clase, h.server_nickname.clone())
            }),
    );
    Resumen {
        playstation: !s.psn_account_id().is_empty() || !s.registered_hosts().is_empty(),
        consolas,
    }
}

/// El resumen de cada perfil (lee su INI; uno que no se puede leer, vacío).
pub fn resumenes(lista: &[Perfil]) -> Vec<(String, Resumen)> {
    lista
        .iter()
        .map(|p| {
            let r = chiaki_settings::Settings::open(
                (!p.nombre.is_empty()).then_some(p.nombre.as_str()),
            )
            .map(|s| resumen(&s))
            .unwrap_or_default();
            (p.nombre.clone(), r)
        })
        .collect()
}

/// El perfil abierto ahora (`""` = el principal).
static ACTUAL: Mutex<String> = Mutex::new(String::new());

pub fn actual() -> String {
    ACTUAL.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

pub fn fijar_actual(nombre: &str) {
    *ACTUAL.lock().unwrap_or_else(|p| p.into_inner()) = nombre.to_owned();
}

/// El perfil abierto ahora, para mostrar.
pub fn perfil_actual(s: &chiaki_settings::Settings) -> Perfil {
    let actual = actual();
    lista(s)
        .into_iter()
        .find(|p| p.nombre == actual)
        .unwrap_or_else(|| Perfil {
            visible: if actual.is_empty() {
                t!("perfiles.principal").to_owned()
            } else {
                actual.clone()
            },
            color: color_por_nombre(&actual),
            nombre: actual,
            invitado: false,
            icono: Icono::default(),
        })
}

/// Con qué perfil abrir (`None` = el principal): el pedido con `--profile`; si no, el elegido
/// en «Al abrir» (si todavía existe y no se pregunta); si no, el último que se usó (si todavía
/// existe). Al preguntar, «¿Quién juega?» sale encima del último que se usó.
pub fn al_abrir(pedido: Option<&str>, base: &chiaki_settings::Settings) -> Option<String> {
    if let Some(p) = pedido {
        PEDIDO.store(true, std::sync::atomic::Ordering::Relaxed);
        return Some(p.to_owned()).filter(|p| !p.is_empty());
    }
    let existe = |p: &String| p.is_empty() || base.profiles().iter().any(|x| x == p);
    if let AlAbrir::Siempre(p) = AlAbrir::de(base) {
        if existe(&p) {
            return Some(p).filter(|p| !p.is_empty());
        }
    }
    base.plus_perfil_activo()
        .filter(|p| !p.is_empty() && existe(p))
}

/// Se abrió con `--profile`: entonces no se pregunta quién juega.
static PEDIDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// ¿Se abrió con `--profile`? (ver [`al_abrir`]).
pub fn pedido() -> bool {
    PEDIDO.load(std::sync::atomic::Ordering::Relaxed)
}

/// «Al abrir»: qué pasa cuando se abre la app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlAbrir {
    /// «¿Quién juega?» si hay más de un perfil (lo de siempre).
    Preguntar,
    /// Directo al último perfil que se usó.
    Ultimo,
    /// Directo a este perfil (`""` = el principal).
    Siempre(String),
}

impl AlAbrir {
    pub fn de(s: &chiaki_settings::Settings) -> Self {
        if s.plus_preguntar_perfil() {
            return Self::Preguntar;
        }
        match s.plus_perfil_predeterminado() {
            Some(p) => Self::Siempre(p),
            None => Self::Ultimo,
        }
    }

    /// Lo guarda en `s` (hay que guardar los ajustes después).
    pub fn poner(&self, s: &mut chiaki_settings::Settings) {
        s.set_plus_preguntar_perfil(*self == Self::Preguntar);
        s.set_plus_perfil_predeterminado(match self {
            Self::Siempre(p) => Some(p.clone()),
            _ => None,
        });
    }

    /// El valor para un selector (los perfiles con «=» delante: así no se confunden con las
    /// otras dos opciones).
    pub fn valor(&self) -> String {
        match self {
            Self::Preguntar => "preguntar".to_owned(),
            Self::Ultimo => "ultimo".to_owned(),
            Self::Siempre(p) => format!("={p}"),
        }
    }

    pub fn de_valor(v: &str) -> Option<Self> {
        match v {
            "preguntar" => Some(Self::Preguntar),
            "ultimo" => Some(Self::Ultimo),
            _ => v.strip_prefix('=').map(|p| Self::Siempre(p.to_owned())),
        }
    }

    /// Las opciones del selector «Al abrir»: preguntar, el último y cada perfil.
    pub fn opciones(s: &chiaki_settings::Settings) -> Vec<crate::components::SelectOption> {
        let mut v = vec![
            crate::components::SelectOption::new(Self::Preguntar.valor(), t!("perfiles.al_abrir_preguntar")),
            crate::components::SelectOption::new(Self::Ultimo.valor(), t!("perfiles.al_abrir_ultimo")),
        ];
        for p in lista(s) {
            v.push(crate::components::SelectOption::new(
                Self::Siempre(p.nombre.clone()).valor(),
                t!("perfiles.al_abrir_siempre", nombre = p.visible),
            ));
        }
        v
    }
}

/// Guarda lo elegido en «Al abrir» (el valor de [`AlAbrir::opciones`]).
pub fn fijar_al_abrir(s: &mut chiaki_settings::Settings, valor: &str) {
    if let Some(a) = AlAbrir::de_valor(valor) {
        a.poner(s);
    }
}

/// Qué hacer al terminar de cambiar de perfil.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Despues {
    /// Saludar («Hola, X» en «¿Quién juega?», o un aviso si no está abierto).
    Hola,
    /// Abrir «Agregar consola» (un perfil recién creado).
    Vincular,
}

/// Cambia al perfil `nombre` sin reiniciar: abre sus ajustes en segundo plano (y le aplica los
/// recomendados de este PC si es nuevo), los pone en lugar de los actuales y vuelve a aplicar
/// tema, ajolote, fondo y la cuenta de PSN. Durante un stream no se puede.
pub fn cambiar_a(shell: &mut AppShell, nombre: &str, despues: Despues, cx: &mut Context<AppShell>) {
    if matches!(shell.route, Route::Stream(_)) {
        shell.push_toast(
            ToastData::new(ToastKind::Warn, t!("perfiles.no_ahora"))
                .message(t!("perfiles.no_ahora_desc")),
            cx,
        );
        crate::pages::quien_juega::no_se_abrio(shell, cx);
        return;
    }
    if nombre == actual() {
        return;
    }
    let existe = nombre.is_empty() || {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        s.profiles().iter().any(|p| p == nombre)
    };
    if !existe {
        tracing::warn!("profiles: the profile to switch to does not exist anymore");
        crate::pages::quien_juega::no_se_abrio(shell, cx);
        return;
    }
    let nombre = nombre.to_owned();
    tracing::info!("profiles: switching profile");
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let abierto = cx
            .background_executor()
            .spawn({
                let nombre = nombre.clone();
                async move {
                    let mut s = chiaki_settings::Settings::open(
                        (!nombre.is_empty()).then_some(nombre.as_str()),
                    )?;
                    crate::plus::ajustes_gpu_recomendados(&mut s);
                    crate::plus::ajustes_del_equipo(&mut s);
                    s.set_plus_perfil_activo(nombre.clone());
                    s.set_current_profile(nombre);
                    s.save()?;
                    Ok::<_, chiaki_settings::Error>(s)
                }
            })
            .await;
        let _ = this.update(cx, |shell, cx| match abierto {
            Ok(nuevo) => {
                if matches!(shell.route, Route::Stream(_)) {
                    // Empezó un stream mientras tanto: no se cambia nada.
                    crate::pages::quien_juega::no_se_abrio(shell, cx);
                    return;
                }
                *shell
                    .backend
                    .settings()
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = nuevo;
                fijar_actual(&nombre);
                aplicar(shell, &nombre, despues, cx);
            }
            Err(e) => {
                tracing::warn!("profiles: could not open the profile: {e}");
                shell.push_toast(
                    ToastData::new(ToastKind::Danger, t!("perfiles.no_se_abrio"))
                        .message(e.to_string()),
                    cx,
                );
                crate::pages::quien_juega::no_se_abrio(shell, cx);
            }
        });
    })
    .detach();
}

/// «Administrar perfiles» (en «¿Quién juega?»).
pub fn administrar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    crate::pages::quien_juega::abrir(shell, crate::pages::quien_juega::Vista::Administrar, cx);
}

/// Lo que depende del perfil y se leyó antes: se vuelve a leer.
fn aplicar(shell: &mut AppShell, nombre: &str, despues: Despues, cx: &mut Context<AppShell>) {
    let (tema, ajolote, visible) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        (s.plus_tema(), s.plus_ajolote(), perfil_actual(&s).visible)
    };
    crate::theme::usar(&tema);
    mascota::usar(&ajolote);
    {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        crate::fondos::desde_ajustes(&s);
        mascota::en_pantallas_fijar(s.plus_inicio_ajolote());
    }
    // Cada perfil tiene su idioma.
    {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        chiaki_i18n::usar(&s.plus_idioma());
    }
    // La cuenta de Xbox también es del perfil.
    crate::pages::settings::xbox::al_cambiar_de_perfil();
    // La cuenta de PSN es del perfil: fuera las consolas de la anterior.
    shell.backend.psn().apply_devices(Vec::new());
    shell.backend.psn().refresh_tokens_if_needed(
        shell.backend.settings().clone(),
        shell.backend.event_sender(),
    );
    crate::clips_recientes::olvidar();
    shell.home_search.clear();
    shell.inicio_sel = None;
    shell.show_regist_wizard = false;
    shell.menu_perfil = false;
    shell.navigate(Route::Home, cx);
    match despues {
        // Con «¿Quién juega?» abierto, saluda ahí; si no, con un aviso.
        Despues::Hola => {
            if !crate::pages::quien_juega::abierto(shell, nombre) {
                shell.push_toast(
                    ToastData::new(ToastKind::Success, t!("perfiles.hola", nombre = visible)),
                    cx,
                );
            }
        }
        Despues::Vincular => {
            shell.quien_juega = None;
            crate::pages::regist_wizard::open(shell, cx);
        }
    }
    cx.notify();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_ida_y_vuelta() {
        let lista = vec![
            Meta {
                nombre: String::new(),
                visible: "Ana".into(),
                color: "jade".into(),
                ..Default::default()
            },
            Meta {
                nombre: "Leo y Sam".into(),
                color: "azul".into(),
                ..Default::default()
            },
            Meta {
                nombre: "Invitado".into(),
                tipo: TIPO_INVITADO.into(),
                ..Default::default()
            },
        ];
        assert_eq!(leer_meta(&escribir_meta(&lista)), lista);
    }

    #[test]
    fn lo_del_pin_de_antes_se_ignora() {
        // Guardado cuando había PIN (sal y hash en las columnas 4 y 5): lo demás se lee igual.
        let antes =
            lista_ini::escribir([["Leo", "", "azul", "00ff", "1$abcd", TIPO_INVITADO, "cuerpo"]]);
        let m = leer_meta(&antes);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].nombre, "Leo");
        assert_eq!(m[0].color, "azul");
        assert_eq!(m[0].tipo, TIPO_INVITADO);
        assert_eq!(m[0].icono, "cuerpo");
        // Al guardar otra vez, esas columnas quedan vacías.
        let despues = escribir_meta(&m);
        assert!(!despues.contains("00ff") && !despues.contains("abcd"));
        assert_eq!(leer_meta(&despues), m);
    }

    #[test]
    fn la_lista_empieza_por_el_principal() {
        let profiles = vec!["Leo".to_owned(), "Invitado".to_owned()];
        let meta = vec![
            Meta {
                nombre: String::new(),
                visible: "Ana".into(),
                color: "jade".into(),
                ..Default::default()
            },
            Meta {
                nombre: "Leo".into(),
                color: "no-existe".into(),
                ..Default::default()
            },
            Meta {
                nombre: "Invitado".into(),
                tipo: TIPO_INVITADO.into(),
                ..Default::default()
            },
        ];
        let l = lista_de(&profiles, &meta);
        let visibles: Vec<&str> = l.iter().map(|p| p.visible.as_str()).collect();
        assert_eq!(visibles, ["Ana", "Leo", "Invitado"]);
        assert_eq!(l[0].color, "jade");
        // Un color que no existe: el de su nombre.
        assert_eq!(l[1].color, color_por_nombre("Leo"));
        assert!(l[2].invitado);
    }

    #[test]
    fn sin_datos_el_principal_se_llama_principal() {
        let l = lista_de(&[], &[]);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].visible, t!("perfiles.principal"));
        assert_eq!(l[0].nombre, "");
    }

    #[test]
    fn el_color_por_nombre_no_cambia() {
        assert_eq!(color_por_nombre("Leo"), color_por_nombre("Leo"));
        assert!(mascota::PELAJES
            .iter()
            .any(|p| p.id == color_por_nombre("Sam")));
    }

    #[test]
    fn los_nombres_no_chocan() {
        let lista = lista_de(&["Leo".to_owned(), "José".to_owned()], &[]);
        assert_eq!(validar_nombre("  Sam ", None, &lista), Ok("Sam".to_owned()));
        assert!(validar_nombre("   ", None, &lista).is_err());
        assert!(validar_nombre(&"a".repeat(LARGO_NOMBRE + 1), None, &lista).is_err());
        assert!(validar_nombre("leo", None, &lista).is_err());
        // Mismo archivo: «José» y «Josó» terminan los dos en profiles/Jos_.ini.
        assert!(validar_nombre("Josó", None, &lista).is_err());
        // El principal se llama «Principal»: ese nombre está tomado.
        assert!(validar_nombre(t!("perfiles.principal"), None, &lista).is_err());
        // Al editar, el propio nombre sí vale.
        assert_eq!(
            validar_nombre("Leo", Some("Leo"), &lista),
            Ok("Leo".to_owned())
        );
    }

    #[test]
    fn el_icono_se_guarda_y_se_lee() {
        for icono in [
            Icono::Ajolote(Pose::Cabeza),
            Icono::Ajolote(Pose::SinGorro),
            Icono::Ajolote(Pose::Cuerpo),
            Icono::Imagen("avatar-1795808891730.png".into()),
        ] {
            assert_eq!(Icono::leer(&icono.valor()), icono, "{icono:?}");
        }
        // El de siempre no ocupa nada en la INI.
        assert_eq!(Icono::default().valor(), "");
        // Lo raro, al ajolote con gorrito (sin error): vacío, desconocido, o una «imagen» que
        // no es una copia de `avatares/` (no puede apuntar a otro archivo).
        for raro in [
            "",
            "dragon",
            "imagen:",
            "imagen:../settings.ini",
            "imagen:C:\\fotos\\yo.png",
            "imagen:avatar-12.jpg",
        ] {
            assert_eq!(Icono::leer(raro), Icono::default(), "{raro}");
        }
        // Va en la lista con lo demás, y un perfil viejo (sin columna de ícono) tiene el de
        // siempre.
        let meta = vec![Meta {
            nombre: "Leo".into(),
            icono: Icono::Ajolote(Pose::Cuerpo).valor(),
            ..Default::default()
        }];
        let l = lista_de(&["Leo".to_owned()], &meta);
        assert_eq!(l[1].icono, Icono::Ajolote(Pose::Cuerpo));
        assert_eq!(l[0].icono, Icono::default());
        let vieja = lista_ini::escribir([["Sam", "Sam", "azul", "", "", ""]]);
        assert_eq!(leer_meta(&vieja)[0].icono, "");
        for p in Icono::AJOLOTES {
            assert!(!Icono::nombre_de(p).starts_with("perfiles."), "{p:?}");
        }
    }

    #[test]
    fn la_tarjeta_solo_muestra_las_playstation_del_perfil() {
        let cosas = vec![
            (recientes::Clase::Ps5, "Sala".to_owned()),
            (recientes::Clase::Captura, "Capturadora USB".to_owned()),
            (recientes::Clase::Ps4, "  ".to_owned()),
            (recientes::Clase::Xbox, "Cuarto".to_owned()),
        ];
        let consolas = consolas_de_perfil(cosas);
        assert_eq!(
            consolas,
            [
                ConsolaDePerfil {
                    tipo: TipoConsola::Ps5,
                    nombre: "Sala".into()
                },
                // Sin nombre, el del modelo.
                ConsolaDePerfil {
                    tipo: TipoConsola::Ps4,
                    nombre: "PS4".into()
                },
            ]
        );
        // Ni la capturadora (ni la PS3 que llega por ella) ni las Xbox, aunque sea lo único.
        assert!(consolas_de_perfil([
            (recientes::Clase::Captura, "Capturadora".to_owned()),
            (recientes::Clase::Ps3, "PS3".to_owned()),
            (recientes::Clase::Xbox, "Xbox".to_owned()),
        ])
        .is_empty());
    }

    #[test]
    fn el_resumen_lee_las_consolas_del_perfil_sin_las_ocultas() {
        use chiaki_settings::hosts::{HiddenHost, HostMac, RegisteredHost};
        let base = std::env::temp_dir().join(format!("axolot-resumen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let mut s = chiaki_settings::Settings::open_at(chiaki_settings::settings::SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.default.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base: base.clone(),
        })
        .unwrap();
        s.add_registered_host(RegisteredHost {
            server_nickname: "Sala".into(),
            server_mac: HostMac::new([1, 2, 3, 4, 5, 6]),
            target: chiaki_settings::hosts::Target::Ps5One,
            ..Default::default()
        });
        s.add_registered_host(RegisteredHost {
            server_nickname: "Cuarto".into(),
            server_mac: HostMac::new([6, 5, 4, 3, 2, 1]),
            target: chiaki_settings::hosts::Target::Ps4Ten,
            ..Default::default()
        });
        let r = resumen(&s);
        assert!(r.playstation);
        let mut nombres: Vec<(TipoConsola, &str)> = r
            .consolas
            .iter()
            .map(|c| (c.tipo, c.nombre.as_str()))
            .collect();
        nombres.sort_by_key(|(_, n)| *n);
        assert_eq!(
            nombres,
            [(TipoConsola::Ps4, "Cuarto"), (TipoConsola::Ps5, "Sala")]
        );
        // La que ocultó en Inicio no sale.
        s.add_hidden_host(HiddenHost::new(
            HostMac::new([6, 5, 4, 3, 2, 1]),
            "Cuarto".into(),
        ));
        let r = resumen(&s);
        assert_eq!(r.consolas.len(), 1);
        assert_eq!(r.consolas[0].nombre, "Sala");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn al_abrir_pregunta_por_defecto_y_respeta_lo_elegido() {
        let base = std::env::temp_dir().join(format!("axolot-al-abrir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let paths = || chiaki_settings::settings::SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.default.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base: base.clone(),
        };
        let mut s = chiaki_settings::Settings::open_at(paths()).unwrap();
        s.set_current_profile("Ana".into());
        s.set_current_profile(String::new());
        // Sin elegir nada: se pregunta, y detrás se abre el principal (nunca se usó otro).
        assert_eq!(AlAbrir::de(&s), AlAbrir::Preguntar);
        assert_eq!(al_abrir(None, &s), None);
        s.set_plus_perfil_activo("Ana".into());
        assert_eq!(al_abrir(None, &s).as_deref(), Some("Ana"));

        // Siempre el principal, aunque el último fuera Ana.
        AlAbrir::Siempre(String::new()).poner(&mut s);
        assert_eq!(AlAbrir::de(&s), AlAbrir::Siempre(String::new()));
        assert_eq!(al_abrir(None, &s), None);
        // Uno que ya no existe: el último que se usó.
        AlAbrir::Siempre("Borrado".into()).poner(&mut s);
        assert_eq!(al_abrir(None, &s).as_deref(), Some("Ana"));
        // El último.
        AlAbrir::Ultimo.poner(&mut s);
        assert_eq!(AlAbrir::de(&s), AlAbrir::Ultimo);
        assert_eq!(al_abrir(None, &s).as_deref(), Some("Ana"));

        // Se guarda y se vuelve a leer igual.
        AlAbrir::Siempre("Ana".into()).poner(&mut s);
        s.save().unwrap();
        let s2 = chiaki_settings::Settings::open_at(paths()).unwrap();
        assert_eq!(AlAbrir::de(&s2), AlAbrir::Siempre("Ana".into()));
        AlAbrir::Preguntar.poner(&mut s);
        s.save().unwrap();
        let s2 = chiaki_settings::Settings::open_at(paths()).unwrap();
        assert_eq!(AlAbrir::de(&s2), AlAbrir::Preguntar);
        assert_eq!(s2.plus_perfil_predeterminado(), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn los_valores_de_al_abrir_no_se_confunden_con_un_perfil() {
        for a in [
            AlAbrir::Preguntar,
            AlAbrir::Ultimo,
            AlAbrir::Siempre(String::new()),
            AlAbrir::Siempre("preguntar".into()),
            AlAbrir::Siempre("ultimo".into()),
            AlAbrir::Siempre("=Ana".into()),
        ] {
            assert_eq!(AlAbrir::de_valor(&a.valor()), Some(a.clone()), "{a:?}");
        }
        assert_eq!(AlAbrir::de_valor("otra cosa"), None);
    }
}
