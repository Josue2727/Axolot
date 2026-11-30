//! Extra: las extensiones en la app: temas, fondos y traducciones, y las que llevan código
//! (fase 2). El formato, la instalación y las comprobaciones están en [`chiaki_extensiones`]; el
//! código corre en [`chiaki_extensiones_codigo`]. Aquí: cargarlas al arrancar, el flujo de
//! instalar y de actualizar (elegir el archivo, el diálogo de capacidades), quitarlas,
//! activarlas, sus ajustes, lo que pasa en la app que les llega (sesiones, consolas, grabación),
//! sus avisos y los textos de cada problema. La página es `pages::settings::extensiones`.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Once;
use std::time::Duration;

use chiaki_core::discovery::{DiscoveryHost, DiscoveryHostState};
use chiaki_extensiones::codigo::ErrorCodigo;
use chiaki_extensiones::manifiesto::ErrorManifiesto;
use chiaki_extensiones::zip::{ErrorZip, NoSoportado};
use chiaki_extensiones::{marca, paquete, Capacidad, Incompatible, Instalada, Paquete, Plan, Problema};
use chiaki_extensiones_codigo as codigo;
use chiaki_i18n::t;
use chiaki_settings::hosts::HostMac;
use gpui::{AsyncApp, Context, PathPromptOptions, WeakEntity};

use crate::app::AppShell;
use crate::backend::sessions::ConnectRequest;
use crate::backend::HostId;
use crate::components::{ButtonVariant, Dialog, DialogButton, ToastData, ToastKind};

/// Cuántos nombres de temas o fondos se ponen en el diálogo (el resto se cuenta).
const MAX_EN_LISTA: usize = 5;

thread_local! {
    /// Los valores de los ajustes de cada extensión (se leen una vez; se vacía al recargar).
    static VALORES: RefCell<HashMap<String, BTreeMap<String, String>>> = RefCell::new(HashMap::new());
    /// El último [`codigo::cambios`] que se miró.
    static VISTO: Cell<u64> = const { Cell::new(0) };
}

/// Lee las extensiones instaladas y deja sus temas y fondos listos (al arrancar, antes de leer
/// los temas de la comunidad y de elegir el tema y el fondo guardados), y carga las que llevan
/// código (en su hilo: no espera a que se compilen).
pub fn cargar() {
    let cargadas = chiaki_extensiones::cargar();
    crate::fondos::cargar_de_extensiones();
    VALORES.with(|v| v.borrow_mut().clear());
    escuchar_grabacion();
    codigo::recargar(codigo::cargas_de(&cargadas, &chiaki_extensiones::carpeta()));
}

/// Al cerrar la app: el hilo de las extensiones guarda lo que falte y termina.
pub fn al_salir() {
    codigo::parar();
}

/// La grabación (en `chiaki-plus`) avisa lo que pasa; aquí se pasa a las extensiones.
fn escuchar_grabacion() {
    static UNA_VEZ: Once = Once::new();
    UNA_VEZ.call_once(|| {
        chiaki_plus::sucesos::escuchar(|s| {
            use chiaki_plus::sucesos::Suceso as S;
            codigo::enviar(match s {
                S::GrabacionIniciada => codigo::Evento::GrabacionIniciada,
                S::GrabacionDetenida { segundos } => codigo::Evento::GrabacionDetenida { segundos },
                S::ClipGuardado { archivo, segundos, juego } => {
                    codigo::Evento::ClipGuardado { archivo, segundos, juego }
                }
            });
        });
    });
}

/// Empezó un stream. A las extensiones solo les llega el tipo de consola, su apodo y el juego:
/// nada más del pedido (ni la dirección, ni la MAC, ni las claves).
pub(crate) fn sesion_iniciada(s: &chiaki_settings::Settings, request: Option<&ConnectRequest>) {
    let ps = |r: &ConnectRequest| if r.ps5 { codigo::Consola::Ps5 } else { codigo::Consola::Ps4 };
    let (consola, nombre) = match request {
        None => (codigo::Consola::Otra, String::new()),
        Some(r) => match &r.host_id {
            HostId::Xbox { nombre, .. } => (codigo::Consola::Xbox, nombre.clone()),
            HostId::Registered { mac } => (
                ps(r),
                s.registered_host(HostMac::new(*mac))
                    .map(|h| h.server_nickname.clone())
                    .unwrap_or_default(),
            ),
            _ => (ps(r), String::new()),
        },
    };
    codigo::sesion_iniciada(codigo::Sesion { consola, nombre, juego: chiaki_plus::clips::juego() });
}

/// Terminó el stream.
pub(crate) fn sesion_terminada() {
    codigo::sesion_terminada();
}

/// Una consola de la red cambió de estado (`None`: ya no responde). Desde el hilo del
/// descubrimiento.
pub(crate) fn consola_cambio(host: &DiscoveryHost, estado: Option<DiscoveryHostState>) {
    codigo::enviar(codigo::Evento::Consola {
        consola: if host.is_ps5() { codigo::Consola::Ps5 } else { codigo::Consola::Ps4 },
        nombre: host.host_name.clone().unwrap_or_default(),
        estado: match estado {
            Some(DiscoveryHostState::Ready) => codigo::EstadoConsola::Encendida,
            Some(DiscoveryHostState::Standby) => codigo::EstadoConsola::Reposo,
            Some(DiscoveryHostState::Unknown) => codigo::EstadoConsola::Desconocido,
            None => codigo::EstadoConsola::Apagada,
        },
    });
}

/// 1×/cuadro: los avisos de las extensiones con código y las que se detuvieron. Si no hubo nada
/// nuevo, no hace nada.
pub(crate) fn revisar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let cambios = codigo::cambios();
    if VISTO.with(|v| v.replace(cambios)) == cambios {
        return;
    }
    let cargadas = chiaki_extensiones::cargadas();
    let nombre = |id: &str, de_entrada: &str| {
        cargadas
            .buscar(id)
            .map_or_else(|| de_entrada.to_owned(), |e| e.nombre(idioma()).to_owned())
    };
    let mut detenida = false;
    for a in codigo::tomar_avisos() {
        match a {
            codigo::Aviso::DeExtension(a) => shell.push_toast(
                ToastData::new(
                    ToastKind::Info,
                    t!("extensiones.aviso_de", name = nombre(&a.id, &a.nombre), title = a.titulo),
                )
                .message(a.texto)
                .timeout(Duration::from_secs(8)),
                cx,
            ),
            codigo::Aviso::Detenida(d) => {
                detenida = true;
                shell.push_toast(
                    ToastData::new(
                        ToastKind::Warn,
                        t!("extensiones.detenida", name = nombre(&d.id, &d.nombre)),
                    )
                    .message(format!(
                        "{} {}",
                        motivo_codigo(&d.motivo),
                        t!("extensiones.detenida_desc")
                    ))
                    .timeout(Duration::from_secs(12)),
                    cx,
                );
            }
        }
    }
    if detenida {
        // Quedó desactivada: la lista de Ajustes › Extensiones lo muestra.
        recargar(shell, cx);
    } else {
        cx.notify();
    }
}

/// Por qué una extensión con código no corre, traducido.
pub(crate) fn motivo_codigo(m: &codigo::Motivo) -> String {
    match m {
        codigo::Motivo::Modificada => t!("extensiones.motivo_modificada").to_owned(),
        codigo::Motivo::Invalida(_) => t!("extensiones.motivo_invalida").to_owned(),
        codigo::Motivo::Lenta => t!("extensiones.motivo_lenta").to_owned(),
        codigo::Motivo::Fallo(_) => t!("extensiones.motivo_fallo").to_owned(),
        codigo::Motivo::SinMotor => t!("extensiones.motivo_sin_motor").to_owned(),
    }
}

/// Los valores de los ajustes de `e` (los guardados o los de entrada).
pub(crate) fn valores_de(e: &Instalada) -> BTreeMap<String, String> {
    let Some(m) = e.manifiesto.as_ref() else {
        return BTreeMap::new();
    };
    VALORES.with(|v| {
        v.borrow_mut()
            .entry(e.id.clone())
            .or_insert_with(|| chiaki_extensiones::ajustes::valores(&e.id, m))
            .clone()
    })
}

/// El usuario cambió el ajuste `clave` de `id`: se guarda y, si la extensión corre, se le avisa.
/// Un valor que no vale (un texto demasiado largo) no se guarda.
pub(crate) fn cambiar_ajuste(
    shell: &mut AppShell,
    id: &str,
    clave: &str,
    valor: &str,
    cx: &mut Context<AppShell>,
) {
    let cargadas = chiaki_extensiones::cargadas();
    let Some(m) = cargadas.buscar(id).and_then(|e| e.manifiesto.as_ref()) else {
        return;
    };
    match chiaki_extensiones::ajustes::guardar(id, m, clave, valor) {
        Ok(Some(v)) => {
            VALORES.with(|c| {
                c.borrow_mut()
                    .entry(id.to_owned())
                    .or_insert_with(|| chiaki_extensiones::ajustes::valores(id, m))
                    .insert(clave.to_owned(), v.clone());
            });
            codigo::cambiar_ajuste(id, clave, &v);
            cx.notify();
        }
        Ok(None) => {}
        Err(e) => {
            tracing::warn!("extensions: could not save an option of {id}: {e}");
            shell.push_toast(
                ToastData::new(ToastKind::Danger, t!("extensiones.ajuste_no_guardado"))
                    .message(e.to_string()),
                cx,
            );
        }
    }
}

/// Después de instalar, quitar, activar o desactivar: vuelve a leerlas, rehace las listas de
/// temas y fondos y vuelve a elegir los guardados (si eran de una extensión que ya no está,
/// queda el de entrada; si vuelve, se usa otra vez).
pub fn recargar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    cargar();
    crate::theme::recargar();
    {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::theme::usar(&s.plus_tema());
        crate::fondos::usar(&s.plus_fondo());
    }
    cx.notify();
}

/// El idioma de la app (para los textos de las extensiones).
pub(crate) fn idioma() -> &'static str {
    chiaki_i18n::actual().id
}

/// Abre la carpeta de las extensiones (la crea si falta).
pub fn abrir_carpeta(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let carpeta = chiaki_extensiones::carpeta();
    match std::fs::create_dir_all(&carpeta) {
        Ok(()) => cx.open_with_system(&carpeta),
        Err(e) => {
            tracing::warn!("extensions: could not create {}: {e}", carpeta.display());
            shell.push_toast(
                ToastData::new(ToastKind::Danger, t!("extensiones.carpeta_fallo"))
                    .message(e.to_string()),
                cx,
            );
        }
    }
}

/// «Instalar desde un archivo…»: elegir el paquete, comprobarlo entero (sin escribir nada) y
/// mostrar el diálogo de capacidades.
pub fn elegir_paquete(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(t!("extensiones.elegir_prompt").into()),
    });
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let Ok(Ok(Some(mut rutas))) = rx.await else {
            return;
        };
        let Some(ruta) = rutas.pop() else {
            return;
        };
        let resultado = cx
            .background_executor()
            .spawn(async move {
                let p = chiaki_extensiones::analizar(&ruta)?;
                let plan = chiaki_extensiones::instalar::comprobar(&p)?;
                Ok::<(Paquete, Plan), Problema>((p, plan))
            })
            .await;
        let _ = this.update(cx, |shell, cx| match resultado {
            Ok((p, plan)) => confirmar(shell, p, plan, cx),
            Err(e) => {
                tracing::warn!("extensions: package rejected: {e}");
                avisar_problema(shell, t!("extensiones.no_se_puede"), &e, cx);
            }
        });
    })
    .detach();
}

fn avisar_problema(shell: &mut AppShell, titulo: &str, p: &Problema, cx: &mut Context<AppShell>) {
    shell.push_toast(
        ToastData::new(ToastKind::Danger, titulo.to_owned())
            .message(motivo(p))
            .timeout(Duration::from_secs(12)),
        cx,
    );
}

/// Unos nombres separados por comas, con «y N más» si son muchos.
fn lista(nombres: Vec<String>) -> String {
    let resto = nombres.len().saturating_sub(MAX_EN_LISTA);
    let mut texto = nombres
        .into_iter()
        .take(MAX_EN_LISTA)
        .collect::<Vec<_>>()
        .join(", ");
    if resto > 0 {
        texto.push_str(&t!("extensiones.y_mas", n = resto));
    }
    texto
}

/// Lo que trae el paquete, para el diálogo (con los nombres en el idioma de la app). Lo de
/// `nuevas` (lo que pide una actualización y no se había aceptado) va marcado.
pub(crate) fn lo_que_trae(p: &Paquete, nuevas: &[Capacidad]) -> Vec<String> {
    let idioma = idioma();
    let m = &p.manifiesto;
    let mut items = Vec::new();
    for c in &m.capacidades {
        let antes = items.len();
        match c {
            Capacidad::Temas if !p.temas.is_empty() => {
                let nombres = p
                    .temas
                    .iter()
                    .map(|tm| {
                        p.textos
                            .tema(&tm.id, idioma)
                            .unwrap_or(&tm.nombre)
                            .to_owned()
                    })
                    .collect();
                items.push(t!("extensiones.cap_temas", list = lista(nombres)));
            }
            Capacidad::Fondos if !m.fondos.is_empty() => {
                let nombres = m
                    .fondos
                    .iter()
                    .map(|f| p.textos.fondo(&f.id, idioma).unwrap_or(&f.nombre).to_owned())
                    .collect();
                items.push(t!("extensiones.cap_fondos", list = lista(nombres)));
            }
            Capacidad::EventosSesion => {
                items.push(t!("extensiones.cap_eventos_sesion").to_owned())
            }
            Capacidad::EventosConsola => {
                items.push(t!("extensiones.cap_eventos_consola").to_owned())
            }
            Capacidad::EventosGrabacion => {
                items.push(t!("extensiones.cap_eventos_grabacion").to_owned())
            }
            Capacidad::Notificar => items.push(t!("extensiones.cap_notificar").to_owned()),
            Capacidad::Almacen => items.push(t!(
                "extensiones.cap_almacen",
                n = codigo::almacen::MAX_TOTAL >> 20
            )),
            Capacidad::Ajustes if !m.ajustes.is_empty() => {
                let nombres = m
                    .ajustes
                    .iter()
                    .map(|a| p.textos.ajuste(&a.clave, idioma).unwrap_or(&a.nombre).to_owned())
                    .collect();
                items.push(t!("extensiones.cap_ajustes", list = lista(nombres)));
            }
            // Fase 3: lo que agrega al menú del stream y al HUD, con sus nombres.
            Capacidad::MenuStream if !m.comandos.is_empty() => {
                let nombres = m
                    .comandos
                    .iter()
                    .map(|c| p.textos.comando(&c.id, idioma).unwrap_or(&c.nombre).to_owned())
                    .collect();
                items.push(t!("extensiones.cap_menu", list = lista(nombres)));
            }
            Capacidad::Hud if !m.widgets.is_empty() => {
                let nombres = m
                    .widgets
                    .iter()
                    .map(|w| p.textos.widget(&w.id, idioma).unwrap_or(&w.nombre).to_owned())
                    .collect();
                items.push(t!("extensiones.cap_hud", list = lista(nombres)));
            }
            // Pide la capacidad, pero no trae nada de eso.
            _ => {}
        }
        if nuevas.contains(c) {
            for i in &mut items[antes..] {
                *i = t!("extensiones.nueva", item = i);
            }
        }
    }
    if !p.textos.idiomas.is_empty() {
        let nombres = p
            .idiomas()
            .into_iter()
            .map(|c| {
                chiaki_i18n::idiomas()
                    .iter()
                    .find(|i| i.id.eq_ignore_ascii_case(c))
                    .map_or_else(|| c.to_owned(), |i| i.nombre.clone())
            })
            .collect();
        items.push(t!("extensiones.cap_idiomas", list = lista(nombres)));
    }
    items.push(if p.codigo.is_some() {
        t!("extensiones.con_codigo").to_owned()
    } else {
        t!("extensiones.sin_codigo").to_owned()
    });
    items
}

/// El diálogo de capacidades: qué es, qué trae y el aviso de que no está verificada. Si es una
/// actualización: de qué versión a cuál, lo nuevo que pide marcado y un aviso si cambió el autor.
pub(crate) fn confirmar(shell: &mut AppShell, p: Paquete, plan: Plan, cx: &mut Context<AppShell>) {
    let idioma = idioma();
    let m = &p.manifiesto;
    let nombre = p.textos.nombre(idioma).unwrap_or(&m.nombre).to_owned();
    let (titulo, mut cuerpo, boton, nuevas, aviso) = match &plan {
        Plan::Nueva => (
            t!("extensiones.instalar_titulo", name = nombre),
            t!(
                "extensiones.instalar_cuerpo",
                version = m.version,
                author = m.autor,
                license = m.licencia
            ),
            t!("extensiones.instalar_boton"),
            Vec::new(),
            t!("extensiones.sin_verificar").to_owned(),
        ),
        Plan::Actualizar { version, nuevas, autor } => (
            t!("extensiones.actualizar_titulo", name = nombre),
            t!(
                "extensiones.actualizar_cuerpo",
                old = version,
                version = m.version,
                author = m.autor,
                license = m.licencia
            ),
            t!("extensiones.actualizar_boton"),
            nuevas.clone(),
            if *autor != m.autor {
                format!(
                    "{}\n\n{}",
                    t!("extensiones.otro_autor", old = autor, author = m.autor),
                    t!("extensiones.sin_verificar")
                )
            } else {
                t!("extensiones.sin_verificar").to_owned()
            },
        ),
    };
    let descripcion = p.textos.descripcion(idioma).unwrap_or(&m.descripcion);
    if !descripcion.is_empty() {
        cuerpo = format!("{descripcion}\n\n{cuerpo}");
    }
    let items = lo_que_trae(&p, &nuevas);
    let actualizar = matches!(plan, Plan::Actualizar { .. });
    let weak = cx.entity().downgrade();
    let paquete = Rc::new(RefCell::new(Some(p)));
    let dialogo = Dialog::new("extension-instalar", titulo, cuerpo)
    .items(items)
    .aviso(aviso)
    .button(DialogButton::new(t!("common.cancel"), ButtonVariant::Ghost))
    .button(
        DialogButton::new(boton, ButtonVariant::Primary).action(
            move |_, cx| {
                let Some(p) = paquete.borrow_mut().take() else {
                    return;
                };
                let _ = weak.update(cx, |shell, cx| instalar(shell, p, actualizar, cx));
            },
        ),
    );
    shell.push_dialog(dialogo, cx);
}

/// Instala el paquete ya aceptado (escribe los bytes que se comprobaron, no vuelve a leer el
/// archivo).
fn instalar(_shell: &mut AppShell, p: Paquete, actualizar: bool, cx: &mut Context<AppShell>) {
    let nombre = p
        .textos
        .nombre(idioma())
        .unwrap_or(&p.manifiesto.nombre)
        .to_owned();
    let (titulo, desc) = match (actualizar, p.codigo.is_some()) {
        (true, _) => (
            t!("extensiones.actualizada", name = nombre),
            t!("extensiones.actualizada_desc"),
        ),
        (false, true) => (
            t!("extensiones.instalada", name = nombre),
            t!("extensiones.instalada_desc_codigo"),
        ),
        (false, false) => (
            t!("extensiones.instalada", name = nombre),
            t!("extensiones.instalada_desc"),
        ),
    };
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let resultado = cx
            .background_executor()
            .spawn(async move {
                chiaki_extensiones::instalar(&p, chiaki_extensiones::Origen::Archivo)
            })
            .await;
        let _ = this.update(cx, |shell, cx| match resultado {
            Ok(_) => {
                recargar(shell, cx);
                shell.push_toast(ToastData::new(ToastKind::Success, titulo).message(desc), cx);
            }
            Err(e) => avisar_problema(shell, t!("extensiones.no_se_instalo"), &e, cx),
        });
    })
    .detach();
}

/// Pide confirmar y quita la extensión `id`.
pub fn confirmar_quitar(
    shell: &mut AppShell,
    id: String,
    nombre: String,
    cx: &mut Context<AppShell>,
) {
    let weak = cx.entity().downgrade();
    let dialogo = Dialog::new(
        "extension-quitar",
        t!("extensiones.quitar_titulo", name = nombre),
        t!("extensiones.quitar_desc"),
    )
    .button(DialogButton::new(t!("common.cancel"), ButtonVariant::Ghost))
    .button(
        DialogButton::new(t!("extensiones.quitar"), ButtonVariant::Danger).action(move |_, cx| {
            let id = id.clone();
            let nombre = nombre.clone();
            let _ = weak.update(cx, |_, cx| {
                cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
                    let quitar = id.clone();
                    let r = cx
                        .background_executor()
                        .spawn(async move { chiaki_extensiones::desinstalar(&quitar) })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        recargar(shell, cx);
                        match r {
                            Ok(()) => shell.push_toast(
                                ToastData::new(
                                    ToastKind::Success,
                                    t!("extensiones.quitada", name = nombre),
                                ),
                                cx,
                            ),
                            Err(e) => {
                                tracing::warn!("extensions: could not uninstall {id}: {e}");
                                avisar_problema(shell, t!("extensiones.no_se_quito"), &e, cx);
                            }
                        }
                    });
                })
                .detach();
            });
        }),
    );
    shell.push_dialog(dialogo, cx);
}

/// Activa o desactiva `id` y vuelve a cargarlas.
pub fn activar(shell: &mut AppShell, id: &str, activa: bool, cx: &mut Context<AppShell>) {
    match chiaki_extensiones::fijar_activa(id, activa) {
        Ok(()) => {
            tracing::info!(
                "extensions: {id} {}",
                if activa { "enabled" } else { "disabled" }
            );
            recargar(shell, cx);
        }
        Err(e) => {
            tracing::warn!("extensions: could not change {id}: {e}");
            shell.push_toast(
                ToastData::new(ToastKind::Danger, t!("extensiones.no_se_cambio"))
                    .message(e.to_string()),
                cx,
            );
        }
    }
}

fn manifiesto(e: &ErrorManifiesto) -> String {
    match e {
        ErrorManifiesto::Toml { linea: Some(n), .. } => {
            t!("settings.extras.theme_problem_toml", line = n)
        }
        ErrorManifiesto::Toml { linea: None, .. } => {
            t!("settings.extras.theme_problem_toml_nl").to_owned()
        }
        ErrorManifiesto::Falta(k) => t!("extensiones.m_falta", key = k),
        ErrorManifiesto::Invalido(k) => t!("extensiones.m_invalido", key = k),
        ErrorManifiesto::FondoRepetido(id) => t!("extensiones.m_fondo_repetido", id = id),
        ErrorManifiesto::DemasiadosFondos => t!(
            "extensiones.m_muchos_fondos",
            n = chiaki_extensiones::manifiesto::MAX_FONDOS
        ),
        ErrorManifiesto::SinCodigo(c) => t!("extensiones.m_sin_codigo", name = c.id()),
        ErrorManifiesto::AjusteRepetido(k) => t!("extensiones.m_ajuste_repetido", key = k),
        ErrorManifiesto::DemasiadosAjustes => t!(
            "extensiones.m_muchos_ajustes",
            n = chiaki_extensiones::manifiesto::MAX_AJUSTES
        ),
        ErrorManifiesto::Repetido { clave, id } => {
            t!("extensiones.m_repetido", key = clave, id = id)
        }
        ErrorManifiesto::Demasiados { clave, max } => {
            t!("extensiones.m_demasiados", key = clave, n = max)
        }
        ErrorManifiesto::NecesitaMundo(c) => t!(
            "extensiones.m_necesita_mundo",
            name = c.id(),
            version = c
                .mundo_minimo()
                .unwrap_or(chiaki_extensiones::codigo::VersionMundo::ULTIMA)
                .texto()
        ),
    }
}

/// Por qué el código no vale, traducido.
fn codigo_invalido(e: &ErrorCodigo) -> String {
    match e {
        ErrorCodigo::NoEsComponente => t!("extensiones.c_no_componente").to_owned(),
        ErrorCodigo::Invalido(_) => t!("extensiones.c_invalido").to_owned(),
        ErrorCodigo::ImportaDesconocido(n) => t!("extensiones.c_importa", name = n),
        ErrorCodigo::MundoDistinto(w) => t!("extensiones.c_mundo", world = w),
        ErrorCodigo::FaltaExport(n) => t!("extensiones.c_falta_export", name = n),
        ErrorCodigo::SinCapacidad { interfaz, capacidad } => {
            t!("extensiones.c_sin_capacidad", name = interfaz, cap = capacidad.id())
        }
    }
}

/// Por qué una extensión no se puede usar, traducido (el registro lo guarda en inglés con más
/// detalle).
pub fn incompatible(i: &Incompatible) -> String {
    match i {
        Incompatible::FormatoNuevo(_) => t!("extensiones.i_formato").to_owned(),
        Incompatible::VersionApp(req) => t!(
            "extensiones.i_version",
            req = req,
            version = chiaki_extensiones::manifiesto::VERSION_APP
        ),
        Incompatible::Capacidad(c) => t!("extensiones.i_capacidad", name = c),
        Incompatible::Mundo(w) => t!("extensiones.i_mundo", world = w),
    }
}

/// El problema, traducido.
pub fn motivo(p: &Problema) -> String {
    use chiaki_settings::temas::comunidad::Problema as DeTema;
    let fondo = |f: &chiaki_settings::temas::comunidad::Fondo| {
        crate::temas_comunidad::motivo(&DeTema::Fondo(*f))
    };
    match p {
        Problema::Leer(_) => t!("extensiones.p_leer").to_owned(),
        Problema::PaqueteGrande | Problema::DemasiadoGrande => {
            t!("extensiones.p_grande", n = paquete::MAX_PAQUETE >> 20)
        }
        Problema::Zip(ErrorZip::NoEsZip) => {
            t!("extensiones.p_no_zip", ext = marca::EXTENSION_ARCHIVO)
        }
        Problema::Zip(ErrorZip::NoSoportado(NoSoportado::Cifrado)) => {
            t!("extensiones.p_cifrado").to_owned()
        }
        Problema::Zip(ErrorZip::NoSoportado(NoSoportado::Enlace)) => {
            t!("extensiones.p_enlace").to_owned()
        }
        Problema::Zip(_) => t!("extensiones.p_danado").to_owned(),
        Problema::DemasiadosArchivos => t!("extensiones.p_muchos", n = paquete::MAX_ARCHIVOS),
        Problema::ArchivoGrande(r) => t!("extensiones.p_archivo_grande", file = r),
        Problema::RutaInsegura(r) => t!("extensiones.p_ruta", file = r),
        Problema::RutaRepetida(r) => t!("extensiones.p_repetida", file = r),
        Problema::RutaInesperada(r) => t!("extensiones.p_fuera", file = r),
        Problema::TipoNoPermitido(r) => t!("extensiones.p_tipo", file = r),
        Problema::ContenidoInvalido(r) => t!("extensiones.p_contenido", file = r),
        Problema::SinManifiesto => t!("extensiones.p_sin_manifiesto", file = marca::MANIFIESTO),
        Problema::Manifiesto(e) => format!("{}: {}", marca::MANIFIESTO, manifiesto(e)),
        Problema::Incompatible(i) => incompatible(i),
        Problema::Tema { archivo, problema } => {
            format!("{archivo}: {}", crate::temas_comunidad::motivo(problema))
        }
        Problema::TemaRepetido(id) => t!("extensiones.p_tema_repetido", id = id),
        Problema::DemasiadosTemas => t!("extensiones.p_muchos_temas", n = paquete::MAX_TEMAS),
        Problema::FondoDeTema { archivo, problema } => format!("{archivo}: {}", fondo(problema)),
        Problema::Fondo { id, problema } => {
            t!("extensiones.p_fondo", id = id, reason = fondo(problema))
        }
        Problema::Idioma { archivo, .. } => t!("extensiones.p_idioma", file = archivo),
        Problema::DemasiadosIdiomas => t!(
            "extensiones.p_muchos_idiomas",
            n = chiaki_extensiones::textos::MAX_IDIOMAS
        ),
        Problema::SinDeclarar(_) => t!("extensiones.p_sin_declarar", file = marca::MANIFIESTO),
        Problema::FaltaCodigo => {
            t!("extensiones.p_falta_codigo", file = chiaki_extensiones::codigo::ARCHIVO)
        }
        Problema::CodigoSinMundo => {
            t!("extensiones.p_codigo_sin_mundo", file = chiaki_extensiones::codigo::ARCHIVO)
        }
        Problema::Codigo(e) => {
            format!("{}: {}", chiaki_extensiones::codigo::ARCHIVO, codigo_invalido(e))
        }
        Problema::VersionNoNueva { instalada, nueva } => {
            t!("extensiones.p_version_no_nueva", version = nueva, old = instalada)
        }
        Problema::YaInstalada(id) => t!("extensiones.p_ya", id = id),
        Problema::DemasiadasInstaladas => t!(
            "extensiones.p_demasiadas",
            n = chiaki_extensiones::instalar::MAX_INSTALADAS
        ),
        Problema::Escribir(_) => t!("extensiones.p_escribir").to_owned(),
        Problema::NoInstalada(id) => t!("extensiones.p_no_instalada", id = id),
        Problema::SinRegistro => t!("extensiones.p_sin_registro").to_owned(),
        Problema::Modificada(r) => t!("extensiones.p_modificada", file = r),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cada problema tiene su texto (ninguno se queda en la clave).
    #[test]
    fn cada_problema_tiene_texto() {
        use chiaki_settings::temas::comunidad::Fondo;
        let io = || std::io::Error::other("x");
        let casos = [
            Problema::Leer(io()),
            Problema::PaqueteGrande,
            Problema::Zip(ErrorZip::NoEsZip),
            Problema::Zip(ErrorZip::NoSoportado(NoSoportado::Cifrado)),
            Problema::Zip(ErrorZip::NoSoportado(NoSoportado::Enlace)),
            Problema::Zip(ErrorZip::Danado("x")),
            Problema::DemasiadosArchivos,
            Problema::DemasiadoGrande,
            Problema::ArchivoGrande("a.png".into()),
            Problema::RutaInsegura("../a".into()),
            Problema::RutaRepetida("a".into()),
            Problema::RutaInesperada("a".into()),
            Problema::TipoNoPermitido("a.exe".into()),
            Problema::ContenidoInvalido("a.png".into()),
            Problema::SinManifiesto,
            Problema::Manifiesto(ErrorManifiesto::Falta("id")),
            Problema::Manifiesto(ErrorManifiesto::Invalido("id")),
            Problema::Manifiesto(ErrorManifiesto::FondoRepetido("x".into())),
            Problema::Manifiesto(ErrorManifiesto::DemasiadosFondos),
            Problema::Manifiesto(ErrorManifiesto::Toml { linea: Some(2), detalle: "x".into() }),
            Problema::Manifiesto(ErrorManifiesto::SinCodigo(Capacidad::Notificar)),
            Problema::Manifiesto(ErrorManifiesto::AjusteRepetido("x".into())),
            Problema::Manifiesto(ErrorManifiesto::DemasiadosAjustes),
            Problema::Manifiesto(ErrorManifiesto::Repetido { clave: "comandos", id: "x".into() }),
            Problema::Manifiesto(ErrorManifiesto::Demasiados { clave: "widgets", max: 4 }),
            Problema::Manifiesto(ErrorManifiesto::NecesitaMundo(Capacidad::Hud)),
            Problema::Incompatible(Incompatible::FormatoNuevo(2)),
            Problema::Incompatible(Incompatible::VersionApp(">=9".into())),
            Problema::Incompatible(Incompatible::Capacidad("red".into())),
            Problema::Incompatible(Incompatible::Mundo("otro:mundo@9.0.0".into())),
            Problema::TemaRepetido("x".into()),
            Problema::DemasiadosTemas,
            Problema::FondoDeTema { archivo: "temas/a.toml".into(), problema: Fondo::Tipo },
            Problema::Fondo { id: "x".into(), problema: Fondo::Medidas },
            Problema::DemasiadosIdiomas,
            Problema::SinDeclarar(Capacidad::Temas),
            Problema::FaltaCodigo,
            Problema::CodigoSinMundo,
            Problema::Codigo(ErrorCodigo::NoEsComponente),
            Problema::Codigo(ErrorCodigo::Invalido("x".into())),
            Problema::Codigo(ErrorCodigo::ImportaDesconocido("wasi:cli/environment@0.2.0".into())),
            Problema::Codigo(ErrorCodigo::MundoDistinto("0.2.0".into())),
            Problema::Codigo(ErrorCodigo::FaltaExport("iniciar")),
            Problema::Codigo(ErrorCodigo::SinCapacidad {
                interfaz: "avisos",
                capacidad: Capacidad::Notificar,
            }),
            Problema::VersionNoNueva { instalada: "1.0.0".into(), nueva: "1.0.0".into() },
            Problema::YaInstalada("x".into()),
            Problema::DemasiadasInstaladas,
            Problema::Escribir(io()),
            Problema::NoInstalada("x".into()),
            Problema::SinRegistro,
            Problema::Modificada("a".into()),
        ];
        for p in &casos {
            let texto = motivo(p);
            assert!(!texto.contains("extensiones."), "{p:?}: {texto}");
            assert!(!texto.contains('{'), "{p:?}: {texto}");
        }
        for m in [
            codigo::Motivo::Modificada,
            codigo::Motivo::Invalida("x".into()),
            codigo::Motivo::Lenta,
            codigo::Motivo::Fallo("x".into()),
            codigo::Motivo::SinMotor,
        ] {
            let texto = motivo_codigo(&m);
            assert!(!texto.contains("extensiones."), "{m:?}: {texto}");
        }
    }

    /// El diálogo de capacidades del ejemplo de la guía dice qué agrega al menú del stream y al
    /// HUD, con sus nombres.
    #[test]
    fn lo_que_trae_el_ejemplo() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/extensiones/ejemplo-codigo/paquete");
        let p = paquete::analizar_bytes(&paquete::empaquetar(&dir).unwrap()).unwrap();
        let items = lo_que_trae(&p, &[Capacidad::MenuStream]);
        let idioma = idioma();
        let comando = p.textos.comando("reiniciar", idioma).unwrap_or("Contar desde cero");
        let widget = p.textos.widget("clips", idioma).unwrap_or("Clips");
        let menu = items.iter().find(|i| i.contains(comando)).expect("sin el comando");
        assert!(items.iter().any(|i| i.contains(widget) && i != menu), "sin el widget: {items:?}");
        // Lo nuevo de una actualización va marcado.
        assert_ne!(menu.as_str(), t!("extensiones.cap_menu", list = comando));
        for i in &items {
            assert!(!i.contains("extensiones.") && !i.contains('{'), "{i}");
        }
    }
}
