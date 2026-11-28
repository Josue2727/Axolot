//! Extra: los perfiles («¿Quién juega?»): quién juega, con qué color de ajolote, y cambiar de
//! uno a otro sin reiniciar.
//!
//! Cada perfil es su propio `profiles/<nombre>.ini` (consolas, cuentas y ajustes); el
//! principal es `settings.ini` (nombre vacío). Lo que se muestra de cada uno (nombre visible,
//! color y si es el invitado) va en `plus/perfiles` de la INI base, que comparten todos, como
//! una lista de [`crate::lista_ini`]: `nombre + visible + color + sal + hash + tipo + icono`. La sal
//! y el hash son los del PIN opcional; el PIN nunca se guarda. El ícono es una pose del ajolote o
//! el nombre de la copia de una imagen propia (ver [`crate::avatares`]).
//!
//! El PIN es un candado de casa (para que un niño no entre al perfil de otro), no una
//! contraseña: son 4 números. Se guarda como PBKDF2-HMAC-SHA256 con sal aleatoria de 16 bytes
//! y [`VUELTAS`] vueltas (`"<vueltas>$<hash en hexadecimal>"`), con `hmac` y `sha2`, que ya
//! usa el resto de Axolot. La pantalla está en `pages::quien_juega`.

use std::sync::Mutex;

use chiaki_i18n::t;
use gpui::{AsyncApp, Context, WeakEntity};
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::app::{AppShell, Route};
use crate::components::{ToastData, ToastKind};
use crate::consola::TipoConsola;
use crate::lista_ini;
use crate::mascota::{self, Pelaje, Pose};
use crate::recientes;

/// Cuántos números tiene el PIN.
pub const LARGO_PIN: usize = 4;
/// Vueltas de PBKDF2 para los PIN nuevos (las de cada PIN se guardan con su hash).
pub const VUELTAS: u32 = 100_000;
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
    /// Sal y hash del PIN, en hexadecimal (vacíos = sin PIN).
    pub sal: String,
    pub hash: String,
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
    pub con_pin: bool,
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
                sal: c.next().unwrap_or_default(),
                hash: c.next().unwrap_or_default(),
                tipo: c.next().unwrap_or_default(),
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
            m.sal.as_str(),
            m.hash.as_str(),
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
                con_pin: m.is_some_and(|m| !m.hash.is_empty()),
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

/// Lo guardado de `nombre`, si hay algo.
pub fn meta_de(s: &chiaki_settings::Settings, nombre: &str) -> Option<Meta> {
    leer_meta(&s.plus_perfiles())
        .into_iter()
        .find(|m| m.nombre == nombre)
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
// El PIN
// ---------------------------------------------------------------------------

/// PBKDF2-HMAC-SHA256 con una salida de 32 bytes (RFC 8018, un solo bloque).
fn pbkdf2_sha256(clave: &[u8], sal: &[u8], vueltas: u32) -> [u8; 32] {
    let prf = Hmac::<Sha256>::new_from_slice(clave).expect("HMAC acepta claves de cualquier largo");
    let mut mac = prf.clone();
    mac.update(sal);
    mac.update(&1u32.to_be_bytes());
    let mut u = [0u8; 32];
    u.copy_from_slice(&mac.finalize().into_bytes());
    let mut t = u;
    for _ in 1..vueltas {
        let mut mac = prf.clone();
        mac.update(&u);
        u.copy_from_slice(&mac.finalize().into_bytes());
        for (a, b) in t.iter_mut().zip(u.iter()) {
            *a ^= b;
        }
    }
    t
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn de_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn hash_pin(pin: &str, sal: &[u8], vueltas: u32) -> String {
    format!(
        "{vueltas}${}",
        hex(&pbkdf2_sha256(pin.as_bytes(), sal, vueltas))
    )
}

/// Sal (en hexadecimal) y hash de un PIN nuevo.
pub fn nuevo_pin(pin: &str) -> (String, String) {
    let mut sal = [0u8; 16];
    chiaki_core::random::random_bytes(&mut sal);
    (hex(&sal), hash_pin(pin, &sal, VUELTAS))
}

/// ¿`pin` es el de este perfil? (Sin PIN guardado, o guardado mal, nunca.)
pub fn pin_correcto(m: &Meta, pin: &str) -> bool {
    let Some(sal) = de_hex(&m.sal) else {
        return false;
    };
    let Some((vueltas, _)) = m.hash.split_once('$') else {
        return false;
    };
    let Ok(vueltas) = vueltas.parse::<u32>() else {
        return false;
    };
    if vueltas == 0 || sal.is_empty() {
        return false;
    }
    let calculado = hash_pin(pin, &sal, vueltas);
    // Comparación en tiempo constante (mismo largo: mismas vueltas y 64 cifras).
    calculado.len() == m.hash.len()
        && calculado
            .bytes()
            .zip(m.hash.bytes())
            .fold(0u8, |d, (a, b)| d | (a ^ b))
            == 0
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
    /// «Pedir PIN para entrar».
    pub con_pin: bool,
    /// Ya tenía PIN al abrir el formulario.
    pub tenia_pin: bool,
    /// Sal y hash del PIN nuevo (vacíos = no se eligió uno).
    pub sal: String,
    pub hash: String,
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
        if b.con_pin && !b.invitado {
            m.sal = b.sal.clone();
            m.hash = b.hash.clone();
        } else {
            m.sal.clear();
            m.hash.clear();
        }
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

/// Guarda lo editado de `editando`: nombre visible, color y PIN (el archivo no cambia de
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
        if !b.con_pin {
            m.sal.clear();
            m.hash.clear();
        } else if !b.hash.is_empty() {
            m.sal = b.sal.clone();
            m.hash = b.hash.clone();
        }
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
            let r = s.save();
            if r.is_ok() {
                limpiar_avatares(&s);
            }
            r
        })
    };
    match r {
        Ok(()) => {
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
/// La capturadora es del equipo y la cuenta de Xbox es una para todos: saldrían en todos los
/// perfiles. Sin nombre, el del modelo.
pub fn consolas_de_perfil(
    cosas: impl IntoIterator<Item = (recientes::Clase, String)>,
) -> Vec<ConsolaDePerfil> {
    cosas
        .into_iter()
        .filter_map(|(clase, nombre)| {
            let tipo = match clase {
                recientes::Clase::Ps5 => TipoConsola::Ps5,
                recientes::Clase::Ps4 => TipoConsola::Ps4,
                recientes::Clase::Xbox | recientes::Clase::Captura => return None,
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
            con_pin: false,
            invitado: false,
            icono: Icono::default(),
        })
}

/// Con qué perfil abrir: el pedido con `--profile`, si no el último elegido en el selector
/// (si todavía existe), si no el principal.
pub fn al_abrir(pedido: Option<&str>, base: &chiaki_settings::Settings) -> Option<String> {
    if let Some(p) = pedido.filter(|p| !p.is_empty()) {
        return Some(p.to_owned());
    }
    base.plus_perfil_activo()
        .filter(|p| !p.is_empty() && base.profiles().iter().any(|x| x == p))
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
                sal: "00ff".into(),
                hash: "abcd".into(),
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
                hash: "x".into(),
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
        assert!(l[1].con_pin && !l[0].con_pin);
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
    fn pbkdf2_da_los_vectores_conocidos() {
        // PBKDF2-HMAC-SHA256, P = "password", S = "salt", 32 bytes (los mismos valores que da
        // `Rfc2898DeriveBytes.Pbkdf2` de .NET).
        let casos = [
            (
                1,
                "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b",
            ),
            (
                2,
                "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43",
            ),
            (
                4096,
                "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a",
            ),
        ];
        for (vueltas, esperado) in casos {
            assert_eq!(hex(&pbkdf2_sha256(b"password", b"salt", vueltas)), esperado);
        }
    }

    #[test]
    fn el_pin_se_guarda_con_sal_y_sin_el_pin() {
        let (sal, hash) = nuevo_pin("1234");
        assert_eq!(sal.len(), 32);
        assert!(!hash.contains("1234"));
        assert!(hash.starts_with(&format!("{VUELTAS}$")));
        let m = Meta {
            sal: sal.clone(),
            hash: hash.clone(),
            ..Default::default()
        };
        assert!(pin_correcto(&m, "1234"));
        assert!(!pin_correcto(&m, "1243"));
        assert!(!pin_correcto(&m, ""));
        // Mismo PIN, otra sal: otro hash.
        let (sal2, hash2) = nuevo_pin("1234");
        assert_ne!((sal, hash), (sal2, hash2));
    }

    #[test]
    fn un_pin_guardado_mal_nunca_entra() {
        let sin = Meta::default();
        assert!(!pin_correcto(&sin, "1234"));
        let raro = Meta {
            sal: "zz".into(),
            hash: "sin-vueltas".into(),
            ..Default::default()
        };
        assert!(!pin_correcto(&raro, "1234"));
        let cero = Meta {
            sal: "00ff".into(),
            hash: format!("0${}", "0".repeat(64)),
            ..Default::default()
        };
        assert!(!pin_correcto(&cero, "1234"));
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
        // Ni la capturadora ni las Xbox, aunque sea lo único que hay.
        assert!(consolas_de_perfil([
            (recientes::Clase::Captura, "Capturadora".to_owned()),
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
}
