//! Extra: los perfiles («¿Quién juega?»): quién juega, con qué color de ajolote, y cambiar de
//! uno a otro sin reiniciar.
//!
//! Cada perfil es su propio `profiles/<nombre>.ini` (consolas, cuentas y ajustes); el
//! principal es `settings.ini` (nombre vacío). Lo que se muestra de cada uno (nombre visible,
//! color y si es el invitado) va en `plus/perfiles` de la INI base, que comparten todos, como
//! una lista de [`crate::lista_ini`]: `nombre + visible + color + sal + hash + tipo`. La sal y
//! el hash son los del PIN opcional; el PIN nunca se guarda.

use std::sync::Mutex;

use chiaki_i18n::t;
use gpui::{AsyncApp, Context, WeakEntity};

use crate::app::{AppShell, Route};
use crate::components::{ToastData, ToastKind};
use crate::lista_ini;
use crate::mascota::{self, Pelaje};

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
}

/// Un perfil para mostrar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Perfil {
    pub nombre: String,
    pub visible: String,
    pub color: &'static str,
    pub con_pin: bool,
    pub invitado: bool,
}

impl Perfil {
    pub fn pelaje(&self) -> &'static Pelaje {
        mascota::buscar(self.color)
    }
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
            })
        })
        .collect()
}

#[cfg(test)]
pub fn escribir_meta(lista: &[Meta]) -> String {
    lista_ini::escribir(lista.iter().map(|m| {
        [
            m.nombre.as_str(),
            m.visible.as_str(),
            m.color.as_str(),
            m.sal.as_str(),
            m.hash.as_str(),
            m.tipo.as_str(),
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
            Perfil {
                con_pin: m.is_some_and(|m| !m.hash.is_empty()),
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

/// Cambia al perfil `nombre` sin reiniciar: abre sus ajustes en segundo plano (y le aplica los
/// recomendados de este PC si es nuevo), los pone en lugar de los actuales y vuelve a aplicar
/// tema, ajolote, fondo y la cuenta de PSN. Durante un stream no se puede.
pub fn cambiar_a(shell: &mut AppShell, nombre: &str, cx: &mut Context<AppShell>) {
    if matches!(shell.route, Route::Stream(_)) {
        shell.push_toast(
            ToastData::new(ToastKind::Warn, t!("perfiles.no_ahora"))
                .message(t!("perfiles.no_ahora_desc")),
            cx,
        );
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
                    return;
                }
                *shell
                    .backend
                    .settings()
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = nuevo;
                fijar_actual(&nombre);
                aplicar(shell, cx);
            }
            Err(e) => {
                tracing::warn!("profiles: could not open the profile: {e}");
                shell.push_toast(
                    ToastData::new(ToastKind::Danger, t!("perfiles.no_se_abrio"))
                        .message(e.to_string()),
                    cx,
                );
            }
        });
    })
    .detach();
}

/// «Administrar perfiles»: por ahora, los perfiles de Ajustes › Sistema.
pub fn administrar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    crate::pages::settings::abrir_categoria(shell, "System", cx);
}

/// Lo que depende del perfil y se leyó antes: se vuelve a leer.
fn aplicar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let (tema, ajolote, fondo, visible) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        (
            s.plus_tema(),
            s.plus_ajolote(),
            s.plus_fondo(),
            perfil_actual(&s).visible,
        )
    };
    crate::theme::usar(&tema);
    mascota::usar(&ajolote);
    crate::fondos::usar(&fondo);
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
    shell.push_toast(
        ToastData::new(ToastKind::Success, t!("perfiles.hola", nombre = visible)),
        cx,
    );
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
}
