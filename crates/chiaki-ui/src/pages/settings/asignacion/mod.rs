//! Extra: «Configurar controles…» (Ajustes › Control).
//!
//! Pantalla propia, encima de Ajustes, para asignar cada botón, dirección, palanca y gatillo
//! del mando que se elija (o del teclado): un dibujo del mando que se toca, la lista de todo
//! agrupada, avisos de conflicto con intercambio, la vista en vivo (lo que se aprieta se
//! ilumina; las palancas muestran su posición y la zona muerta), zona muerta y recorrido por
//! palanca, prueba de vibración y perfiles con nombre.
//!
//! - [`estado`]: la lógica sin gpui (captura con cuenta atrás, conflictos, perfiles, foco).
//! - [`dibujo`]: el mando (plantilla SVG con los colores del tema y los lugares que se tocan).
//! - [`vista`]: el resto de la pantalla.
//!
//! Todo cambio se guarda enseguida (como el resto de Ajustes): el teclado en `keymap/*` (lo
//! de siempre) y cada modelo de mando en `asignacion_mandos/<vid-pid>`, que el stream y el
//! visor de la capturadora aplican a ese mando.
//!
//! Teclado y mouse llegan a todo. Con el mando (la navegación del shell convierte la cruceta en
//! flechas y ✕ en Enter) se recorre y se elige; apretar ○ no sale (es probar el botón):
//! se sale manteniéndolo. Mientras se captura, lo que se aprieta es la entrada; la captura
//! acaba sola con la cuenta.

mod dibujo;
mod estado;
mod vista;

pub(crate) use dibujo::cargar as cargar_svg;

use std::sync::Mutex;
use std::time::Instant;

use chiaki_i18n::t;
use chiaki_input::asignacion::{self as a, clave_dispositivo, MapaMando, MapaTeclado};
use gpui::{App, Context, FocusHandle, Global, KeyDownEvent, KeyUpEvent, ScrollHandle, Window};

use crate::app::AppShell;
use crate::backend::Backend;

use estado::{Efectos, Entrada, Foco, Mapa, Nombrando, Pantalla, Paso, Sel};

/// Hasta cuándo dura la captura en curso (para [`captura_activa`]).
static CAPTURA_HASTA: Mutex<Option<Instant>> = Mutex::new(None);

/// La pantalla está esperando una entrada: lo que se apriete en el mando es para ella. La
/// navegación con el mando no debería hacer nada mientras tanto (tampoco cambiar de sección).
/// Se apaga sola al acabarse la cuenta, aunque la pantalla no se vuelva a dibujar.
// La consulta la navegación con el mando del shell (cuando la hay).
#[allow(dead_code)]
pub fn captura_activa() -> bool {
    CAPTURA_HASTA
        .lock()
        .map(|g| g.is_some_and(|t| Instant::now() < t))
        .unwrap_or(false)
}

fn marcar_captura(p: Option<&Pantalla>) {
    let hasta = p
        .and_then(|p| p.captura.as_ref())
        .map(|c| c.desde + estado::CUENTA);
    if let Ok(mut g) = CAPTURA_HASTA.lock() {
        *g = hasta;
    }
}

pub(crate) struct AsignacionUi {
    pantalla: Option<Pantalla>,
    foco: FocusHandle,
    /// La lista de la derecha (para que la fila elegida con el teclado quede a la vista).
    lista: ScrollHandle,
    /// El foco del cuadro anterior (para mover la lista solo cuando cambia).
    foco_antes: Option<Foco>,
}

impl Global for AsignacionUi {}

/// Nombre visible de un destino (el mismo de la lista de teclas de Ajustes).
pub(crate) fn nombre_destino(d: u32) -> &'static str {
    super::controls::button_label(d)
}

/// Los mandos conectados y el teclado, en el orden del selector.
fn dispositivos(backend: &Backend) -> Vec<(Sel, Option<chiaki_input::GamepadDeviceInfo>)> {
    let mut v: Vec<_> = backend
        .controllers()
        .devices()
        .into_iter()
        .map(|(id, info)| (Sel::Mando(id), Some(info)))
        .collect();
    v.push((Sel::Teclado, None));
    v
}

/// La asignación y el perfil guardados de un dispositivo.
fn cargar(backend: &Backend, sel: Sel, info: Option<chiaki_input::GamepadDeviceInfo>) -> Pantalla {
    let s = backend.settings().lock().unwrap_or_else(|e| e.into_inner());
    let (mapa, perfil) = match &info {
        Some(info) if matches!(sel, Sel::Mando(_)) => {
            let clave = clave_dispositivo(info.vendor_id, info.product_id);
            let mapa = MapaMando::desde_pares(&s.asignacion_mando(&clave));
            let perfil = s.perfil_de_mando(&clave);
            (Mapa::Mando { clave, mapa }, perfil)
        }
        _ => (
            Mapa::Teclado(MapaTeclado::desde_keymap(&s.controller_mapping())),
            s.perfil_teclado(),
        ),
    };
    let mut nueva = Pantalla::nueva(sel, info, mapa);
    nueva.perfiles = s.perfiles_entrada();
    nueva.perfil = (!perfil.is_empty()).then_some(perfil);
    nueva.zona_general = s.stick_deadzone().clamp(0, i64::from(a::ZONA_MAX)) as u8;
    nueva
}

/// Abre la pantalla (desde Ajustes › Control). Empieza por el primer mando conectado, o por
/// el teclado si no hay ninguno.
pub(crate) fn abrir(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let backend = shell.backend.clone();
    let (sel, info) = dispositivos(&backend)
        .into_iter()
        .next()
        .unwrap_or((Sel::Teclado, None));
    let p = cargar(&backend, sel, info);
    tracing::info!(
        "input mapping: screen opened ({})",
        if p.es_teclado() {
            "keyboard"
        } else {
            "controller"
        }
    );
    if !cx.has_global::<AsignacionUi>() {
        let foco = cx.focus_handle();
        cx.set_global(AsignacionUi {
            pantalla: None,
            foco,
            lista: ScrollHandle::new(),
            foco_antes: None,
        });
    }
    cx.global_mut::<AsignacionUi>().pantalla = Some(p);
    cx.notify();
}

fn cerrar(backend: &Backend, ui: &mut AsignacionUi) {
    if let Some(p) = ui.pantalla.take() {
        if let (Sel::Mando(id), Some(_)) = (&p.sel, p.vibrar_hasta) {
            backend.controllers().vibrar(id, 0, 0, 0);
        }
    }
    marcar_captura(None);
}

/// Guarda lo que pidan los efectos y lo pone en uso.
fn aplicar(ef: Efectos, backend: &Backend, ui: &mut AsignacionUi) {
    if ef.cerrar {
        if let Some(p) = ui.pantalla.as_mut().filter(|p| p.pregunta()) {
            // Mantener ○ con una pregunta abierta la cierra (no la pantalla).
            p.conflicto = None;
            p.confirmar = None;
            p.nombrando = None;
        } else {
            cerrar(backend, ui);
            return;
        }
    }
    let Some(p) = ui.pantalla.as_mut() else {
        return;
    };
    if ef.parar_vibracion {
        if let Sel::Mando(id) = &p.sel {
            backend.controllers().vibrar(id, 0, 0, 0);
        }
    }
    if ef.guardar || ef.perfiles {
        let settings = backend.settings().clone();
        let mut s = settings.lock().unwrap_or_else(|e| e.into_inner());
        let perfil = p.perfil.clone().unwrap_or_default();
        let resultado = s.update(|s| {
            if ef.perfiles {
                s.set_perfiles_entrada(&p.perfiles);
            }
            if ef.guardar {
                match &p.mapa {
                    Mapa::Teclado(m) => {
                        guardar_teclado(s, m);
                        s.set_perfil_teclado(&perfil);
                    }
                    Mapa::Mando { clave, mapa } => {
                        if mapa.es_por_defecto() {
                            s.quitar_asignacion_mando(clave);
                        } else {
                            s.set_asignacion_mando(clave, &mapa.a_pares());
                        }
                        s.set_perfil_de_mando(clave, &perfil);
                    }
                }
            }
        });
        if let Err(e) = resultado {
            tracing::warn!("input mapping: could not save: {e}");
            p.avisar(t!("asignacion.error_guardar"), true, Instant::now());
        }
        if ef.guardar && matches!(p.mapa, Mapa::Mando { .. }) {
            backend
                .controllers()
                .set_mapas(crate::backend::controllers::mapas_desde_ajustes(&s));
        }
    }
    marcar_captura(ui.pantalla.as_ref());
}

/// El teclado va a `keymap/*` como siempre (vacío = sin tecla), con los mismos nombres que la
/// lista de teclas de Ajustes y el cliente original. Solo se escribe lo que cambió: un valor que
/// esta versión no entiende se queda como estaba hasta que se asigne ese botón.
fn guardar_teclado(s: &mut chiaki_settings::settings::Settings, m: &MapaTeclado) {
    let antes = s.controller_mapping();
    for d in a::DESTINOS {
        let guardada = antes
            .iter()
            .find(|(b, _)| *b == d)
            .and_then(|(_, k)| chiaki_input::keyboard::Key::from_qt_name(k));
        if guardada != m.entrada(d) {
            s.set_controller_button_mapping(d, &m.valor_ini(d));
        }
    }
}

/// Hace `f` con la pantalla abierta (desde un callback de un elemento) y guarda lo que haga
/// falta.
fn con(cx: &mut App, f: impl FnOnce(&mut Pantalla, &Backend, Instant) -> Efectos) {
    super::update_shell(cx, |shell, cx| {
        let backend = shell.backend.clone();
        if !cx.has_global::<AsignacionUi>() {
            return;
        }
        let ui = cx.global_mut::<AsignacionUi>();
        let Some(p) = ui.pantalla.as_mut() else {
            return;
        };
        let ef = f(p, &backend, Instant::now());
        aplicar(ef, &backend, ui);
        cx.notify();
    });
}

/// Tocar un lugar del dibujo (clic).
pub(crate) fn tocar(toque: dibujo::Toque, _window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    con(cx, |p, _, ahora| {
        if p.pregunta() {
            return Efectos::default();
        }
        match toque {
            dibujo::Toque::Destino(d) => {
                p.foco = Foco::Fila(d);
                p.capturar(d, None, ahora);
            }
            dibujo::Toque::Palanca(pal) => p.capturar(0, Some(pal), ahora),
        }
        Efectos::default()
    });
}

/// Clic derecho en un lugar del dibujo: lo deja sin entrada.
pub(crate) fn quitar_toque(toque: dibujo::Toque, _window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    con(cx, |p, _, _| {
        if p.pregunta() || p.captura.is_some() {
            return Efectos::default();
        }
        match toque {
            dibujo::Toque::Destino(d) => {
                p.foco = Foco::Fila(d);
                p.quitar(d)
            }
            dibujo::Toque::Palanca(pal) => {
                let mut ef = Efectos::default();
                for d in pal.direcciones() {
                    ef.sumar(p.quitar(d));
                }
                ef
            }
        }
    });
}

/// Elegir algo con el mouse (lo mismo que llevar el foco ahí y apretar Enter).
pub(crate) fn elegir(foco: Foco, _window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    con(cx, |p, backend, ahora| {
        p.foco = foco;
        activar(p, backend, ahora)
    });
}

/// Quitar con el mouse (clic derecho en una fila o el botón ✕ de la fila).
pub(crate) fn quitar_destino(d: u32, _window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    con(cx, |p, _, _| {
        if p.pregunta() || p.captura.is_some() {
            return Efectos::default();
        }
        p.foco = Foco::Fila(d);
        p.quitar(d)
    });
}

/// − o + de un ajuste de palanca con el mouse.
pub(crate) fn ajustar(foco: Foco, subir: bool, _window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    con(cx, |p, _, _| {
        p.foco = foco;
        match foco {
            Foco::Zona(pal) => p.cambiar_zona(pal, subir),
            Foco::Rango(pal) => p.cambiar_rango(pal, subir),
            _ => Efectos::default(),
        }
    });
}

/// Clic en el fondo de la pantalla: cancela la captura.
fn clic_afuera(cx: &mut App) {
    con(cx, |p, _, _| {
        if p.captura.is_some() {
            p.cancelar_captura();
        }
        Efectos::default()
    });
}

/// Enter (o ✕, o un clic) sobre el foco.
fn activar(p: &mut Pantalla, backend: &Backend, ahora: Instant) -> Efectos {
    use chiaki_input::asignacion::Resolver;
    match p.foco {
        Foco::Cerrar => Efectos {
            cerrar: true,
            ..Efectos::default()
        },
        Foco::Dispositivo(i) => {
            let lista = dispositivos(backend);
            if let Some((sel, info)) = lista.get(i).cloned() {
                if sel != p.sel {
                    if let (Sel::Mando(id), Some(_)) = (&p.sel, p.vibrar_hasta) {
                        backend.controllers().vibrar(id, 0, 0, 0);
                    }
                    let vieja = std::mem::replace(p, cargar(backend, sel, info));
                    p.ultimo_mando = vieja.ultimo_mando;
                }
                p.foco = Foco::Dispositivo(i);
            }
            Efectos::default()
        }
        Foco::Perfil(0) => p.elegir_perfil(None),
        Foco::Perfil(i) => {
            let ef = p.elegir_perfil(Some(i - 1));
            if let Some(n) = p.perfil.clone() {
                p.avisar(t!("asignacion.perfil.cargado", nombre = n), false, ahora);
            }
            ef
        }
        Foco::Nuevo => {
            p.nombrando = Some(Nombrando {
                texto: p.nombre_sugerido(t!("asignacion.perfil.sugerido")),
                error: None,
            });
            p.foco = Foco::NombreListo;
            Efectos::default()
        }
        Foco::Guardar => {
            if p.perfil.is_none() {
                p.foco = Foco::Nuevo;
                return activar(p, backend, ahora);
            }
            let ef = p.guardar_perfil();
            if ef.perfiles {
                p.avisar(t!("asignacion.perfil.guardado"), false, ahora);
            }
            ef
        }
        Foco::Borrar => {
            if p.perfil.is_some() {
                p.confirmar = Some(estado::Confirmar::Borrar);
                p.foco = Foco::No;
            }
            Efectos::default()
        }
        Foco::Restablecer => {
            p.confirmar = Some(estado::Confirmar::Restablecer);
            p.foco = Foco::No;
            Efectos::default()
        }
        Foco::Fila(d) => {
            p.capturar(d, None, ahora);
            Efectos::default()
        }
        Foco::Quitar(d) => p.quitar(d),
        Foco::Zona(pal) => p.poner_zona(pal, None),
        Foco::Rango(pal) => p.poner_rango(pal, a::RANGO_DEFECTO),
        Foco::Invertir(pal) => p.invertir(pal),
        Foco::Vibrar => {
            if let Sel::Mando(id) = &p.sel {
                let ms = estado::VIBRACION.as_millis() as u32;
                backend.controllers().vibrar(id, 0xB0, 0x70, ms);
                p.vibrar_hasta = Some(ahora + estado::VIBRACION);
            }
            Efectos::default()
        }
        Foco::Intercambiar => p.resolver(Some(Resolver::Intercambiar), ahora),
        Foco::Mover => p.resolver(Some(Resolver::Mover), ahora),
        Foco::No => {
            if p.conflicto.is_some() {
                p.resolver(None, ahora)
            } else if let Some(c) = p.confirmar.take() {
                p.foco = match c {
                    estado::Confirmar::Borrar => Foco::Borrar,
                    estado::Confirmar::Restablecer => Foco::Restablecer,
                };
                Efectos::default()
            } else {
                p.nombrando = None;
                p.foco = Foco::Nuevo;
                Efectos::default()
            }
        }
        Foco::Si => match p.confirmar {
            Some(estado::Confirmar::Borrar) => {
                p.confirmar = None;
                let ef = p.borrar_perfil();
                p.avisar(t!("asignacion.perfil.borrado"), false, ahora);
                ef
            }
            Some(estado::Confirmar::Restablecer) => {
                p.foco = Foco::Restablecer;
                let ef = p.restablecer();
                p.avisar(t!("asignacion.restablecido"), false, ahora);
                ef
            }
            None => Efectos::default(),
        },
        Foco::NombreListo => {
            let ef = p.crear_perfil();
            if ef.perfiles {
                if let Some(n) = p.perfil.clone() {
                    p.avisar(t!("asignacion.perfil.creado", nombre = n), false, ahora);
                }
                p.foco = Foco::Nuevo;
            }
            ef
        }
    }
}

/// Un paso de la navegación: las flechas y Enter del teclado, o la cruceta, la palanca
/// izquierda y ✕ del mando. ← y → cambian el valor de los ajustes de palanca y pasan de la fila
/// a su «Quitar» y vuelven; en lo demás se mueven como ↑ y ↓.
fn navegar(
    p: &mut Pantalla,
    paso: Paso,
    backend: &Backend,
    n_disp: usize,
    ahora: Instant,
) -> Efectos {
    let mover = |p: &mut Pantalla, d: isize| {
        p.foco = estado::mover(&estado::orden(p, n_disp), p.foco, d);
        Efectos::default()
    };
    match (paso, p.foco) {
        (Paso::Aceptar, _) => activar(p, backend, ahora),
        (Paso::Arriba, _) => mover(p, -1),
        (Paso::Abajo, _) => mover(p, 1),
        (Paso::Izquierda | Paso::Derecha, foco) => {
            let subir = paso == Paso::Derecha;
            match foco {
                Foco::Zona(pal) => p.cambiar_zona(pal, subir),
                Foco::Rango(pal) => p.cambiar_rango(pal, subir),
                Foco::Fila(d) if subir => {
                    p.foco = Foco::Quitar(d);
                    Efectos::default()
                }
                Foco::Quitar(d) if !subir => {
                    p.foco = Foco::Fila(d);
                    Efectos::default()
                }
                Foco::Fila(_) | Foco::Quitar(_) => Efectos::default(),
                _ => mover(p, if subir { 1 } else { -1 }),
            }
        }
    }
}

/// La tecla como paso de la navegación.
fn paso_de_tecla(key: &str) -> Option<Paso> {
    Some(match key {
        "up" => Paso::Arriba,
        "down" => Paso::Abajo,
        "left" => Paso::Izquierda,
        "right" => Paso::Derecha,
        "enter" | "space" => Paso::Aceptar,
        _ => return None,
    })
}

fn tecla_abajo(
    shell: &mut AppShell,
    ev: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) {
    if !cx.has_global::<AsignacionUi>() {
        return;
    }
    let backend = shell.backend.clone();
    let n_disp = dispositivos(&backend).len();
    let ahora = Instant::now();
    if !abierta(cx) {
        return;
    }
    // Todo lo que llega aquí es de la pantalla (ni Esc ni las flechas van al shell).
    cx.stop_propagation();
    window.prevent_default();
    let ui = cx.global_mut::<AsignacionUi>();
    let Some(p) = ui.pantalla.as_mut() else {
        return;
    };
    let key: &str = ev.keystroke.key.as_ref();
    let del_mando = p.tecla_del_mando(ahora);
    if p.es_teclado() && !ev.is_held {
        if let Some(k) = super::controls::key_from_gpui(key) {
            p.teclas.insert(k);
        }
    }
    // La navegación con el mando la hace la pantalla misma (`cuadro`): las flechas, Enter y Esc
    // que el shell manda por la cruceta, ✕ y ○ no se cuentan dos veces.
    let tecla_de_navegacion = paso_de_tecla(key).is_some() || key == "escape";
    let ef = if del_mando && tecla_de_navegacion {
        Efectos::default()
    } else if p.captura.is_some() {
        if key == "escape" {
            p.cancelar_captura();
            Efectos::default()
        } else if p.es_teclado() && !ev.is_held {
            match super::controls::key_from_gpui(key) {
                Some(k) => p.recibir(Entrada::Tecla(k), ahora).1,
                None => Efectos::default(),
            }
        } else {
            Efectos::default()
        }
    } else if let Some(n) = p.nombrando.as_mut() {
        match key {
            "escape" => {
                p.nombrando = None;
                p.foco = Foco::Nuevo;
                Efectos::default()
            }
            "enter" => activar(p, &backend, ahora),
            "tab" | "up" | "down" | "left" | "right" => {
                let atras =
                    key == "up" || key == "left" || (key == "tab" && ev.keystroke.modifiers.shift);
                p.foco = estado::mover(
                    &estado::orden(p, n_disp),
                    p.foco,
                    if atras { -1 } else { 1 },
                );
                Efectos::default()
            }
            "backspace" => {
                n.texto.pop();
                n.error = None;
                Efectos::default()
            }
            _ => {
                if let Some(c) = ev.keystroke.key_char.as_deref() {
                    if !c.chars().any(char::is_control)
                        && n.texto.chars().count() + c.chars().count() <= a::NOMBRE_MAX
                    {
                        n.texto.push_str(c);
                        n.error = None;
                    }
                }
                Efectos::default()
            }
        }
    } else {
        let orden = estado::orden(p, n_disp);
        match key {
            "tab" => {
                let paso = if ev.keystroke.modifiers.shift { -1 } else { 1 };
                p.foco = estado::mover(&orden, p.foco, paso);
                Efectos::default()
            }
            "enter" | "space" if ev.is_held => Efectos::default(),
            "up" | "down" | "left" | "right" | "enter" | "space" => match paso_de_tecla(key) {
                Some(paso) => navegar(p, paso, &backend, n_disp, ahora),
                None => Efectos::default(),
            },
            "delete" | "backspace" => match p.foco {
                Foco::Fila(d) | Foco::Quitar(d) => p.quitar(d),
                _ => Efectos::default(),
            },
            "escape" if p.pregunta() => {
                p.foco = Foco::No;
                activar(p, &backend, ahora)
            }
            "escape" => Efectos {
                cerrar: true,
                ..Efectos::default()
            },
            _ => Efectos::default(),
        }
    };
    aplicar(ef, &backend, ui);
    cx.notify();
}

fn tecla_arriba(ev: &KeyUpEvent, cx: &mut Context<AppShell>) {
    if !cx.has_global::<AsignacionUi>() {
        return;
    }
    let Some(p) = cx.global_mut::<AsignacionUi>().pantalla.as_mut() else {
        return;
    };
    if let Some(k) = super::controls::key_from_gpui(ev.keystroke.key.as_ref()) {
        p.teclas.remove(&k);
    }
    cx.stop_propagation();
}

/// Lo de cada cuadro con la pantalla abierta: leer los mandos, la captura, la cuenta…
fn cuadro(backend: &Backend, ui: &mut AsignacionUi, ventana_activa: bool) {
    let Some(p) = ui.pantalla.as_mut() else {
        return;
    };
    let ahora = Instant::now();
    let mandos = backend.controllers();
    let mut algun_boton = false;
    let mut crudo = None;
    let mut todos = Vec::new();
    let lista = mandos.devices();
    let n_disp = lista.len() + 1;
    for (id, _) in lista {
        if let Some(s) = mandos.estado_crudo(&id) {
            algun_boton |= s.buttons != 0;
            if p.sel == Sel::Mando(id.clone()) {
                crudo = Some(s);
            }
            todos.push(s);
        }
    }
    let mut ef = Efectos::default();
    if let (Sel::Mando(_), None) = (&p.sel, crudo) {
        // Se desconectó el mando elegido: se pasa al teclado.
        tracing::info!("input mapping: the selected controller is gone, showing the keyboard");
        let mut nueva = cargar(backend, Sel::Teclado, None);
        nueva.ultimo_mando = p.ultimo_mando;
        nueva.avisar(t!("asignacion.desconectado"), true, ahora);
        *p = nueva;
    } else {
        let capturando = p.captura.is_some();
        ef = p.cuadro(crudo.unwrap_or_default(), algun_boton, ahora);
        if ef.vencida {
            p.avisar(t!("asignacion.captura.nada"), true, ahora);
        }
        // Moverse con el mando (no con lo que acaba de terminar una captura).
        for paso in p.pasos_del_mando(&todos, ventana_activa && !capturando, ahora) {
            let e = navegar(p, paso, backend, n_disp, ahora);
            ef.sumar(e);
        }
    }
    aplicar(ef, backend, ui);
    // La fila elegida con el teclado o la cruceta, a la vista.
    let foco = ui.pantalla.as_ref().map(|p| p.foco);
    if foco != ui.foco_antes {
        ui.foco_antes = foco;
        if let Some(Foco::Fila(d) | Foco::Quitar(d)) = foco {
            if let Some(i) = vista::indice_fila(d) {
                ui.lista.scroll_to_item(i);
            }
        }
    }
}

/// Si la pantalla está abierta.
pub(crate) fn abierta(cx: &App) -> bool {
    cx.try_global::<AsignacionUi>()
        .is_some_and(|u| u.pantalla.is_some())
}

/// La capa de la pantalla, encima de Ajustes (`None` si está cerrada).
pub(crate) fn capa(
    shell: &mut AppShell,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> Option<gpui::AnyElement> {
    if !abierta(cx) {
        return None;
    }
    let backend = shell.backend.clone();
    let activa = window.is_window_active();
    cuadro(&backend, cx.global_mut::<AsignacionUi>(), activa);
    let por_posicion = backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .buttons_by_position();
    let lista = dispositivos(&backend);
    let ui = cx.global::<AsignacionUi>();
    let p = ui.pantalla.as_ref()?;
    let foco = ui.foco.clone();
    let el = vista::pantalla(p, &lista, por_posicion, &ui.lista, Instant::now());
    // La vista en vivo y la cuenta atrás se mueven solas.
    window.request_animation_frame();
    let foco_defer = foco.clone();
    window.defer(cx, move |window, _cx| foco_defer.focus(window));
    use gpui::{
        InteractiveElement as _, IntoElement as _, ParentElement as _,
        StatefulInteractiveElement as _, Styled as _,
    };
    Some(
        gpui::div()
            .id("asignacion-capa")
            .absolute()
            .inset_0()
            .occlude()
            .track_focus(&foco)
            .on_key_down(cx.listener(tecla_abajo))
            .on_key_up(cx.listener(|_, ev: &KeyUpEvent, _w, cx| tecla_arriba(ev, cx)))
            .on_click(|_, _w, cx| clic_afuera(cx))
            .child(el)
            .into_any_element(),
    )
}

/// Para la fila «Restablecer la asignación del control»: quita la asignación propia de todos
/// los mandos.
pub(crate) fn restablecer_mandos(backend: &Backend) -> bool {
    let settings = backend.settings().clone();
    let mut s = settings.lock().unwrap_or_else(|e| e.into_inner());
    let r = s.update(|s| {
        for clave in s.mandos_con_asignacion() {
            s.quitar_asignacion_mando(&clave);
        }
    });
    backend
        .controllers()
        .set_mapas(crate::backend::controllers::mapas_desde_ajustes(&s));
    if let Err(e) = &r {
        tracing::warn!("input mapping: could not reset the controllers: {e}");
    }
    r.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chiaki_input::asignacion::Resolver;
    use chiaki_input::keyboard::Key;
    use chiaki_settings::settings::buttons as ext;

    /// Ajustes en una carpeta temporal (nunca el perfil de verdad).
    fn ajustes() -> chiaki_settings::settings::Settings {
        let base = std::env::temp_dir().join(format!(
            "axolot-asignacion-ui-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        chiaki_settings::settings::Settings::open_at(chiaki_settings::settings::SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.default.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base,
        })
        .unwrap()
    }

    /// Lo que guarda la pantalla se lee igual en el stream (`controller_mapping`) y al volver a
    /// abrirla: cruceta y palancas incluidas, que en `keymap/*` tienen otros nombres.
    #[test]
    fn el_teclado_se_guarda_donde_siempre() {
        let mut s = ajustes();
        let antes = MapaTeclado::desde_keymap(&s.controller_mapping());
        assert_eq!(antes, MapaTeclado::de_fabrica(), "sin tocar, de fábrica");
        let mut m = antes.clone();
        m.asignar(ext::DPAD_LEFT, Some(Key::A), Resolver::Mover);
        m.asignar(
            ext::EXT_ANALOG_STICK_LEFT_X_UP,
            Some(Key::D),
            Resolver::Mover,
        );
        m.asignar(ext::CROSS, None, Resolver::Mover);
        s.update(|s| guardar_teclado(s, &m)).unwrap();
        let mapa = s.controller_mapping();
        let tecla = |b: u32| mapa.iter().find(|(x, _)| *x == b).unwrap().1.clone();
        assert_eq!(tecla(ext::DPAD_LEFT), "A");
        assert_eq!(tecla(ext::EXT_ANALOG_STICK_LEFT_X_UP), "D");
        assert_eq!(tecla(ext::CROSS), "");
        assert_eq!(tecla(ext::MOON), "Backspace");
        assert_eq!(MapaTeclado::desde_keymap(&mapa), m);
        let mut raro = ajustes();
        raro.update(|s| s.set_controller_button_mapping(ext::PYRAMID, "Tecla rara"))
            .unwrap();
        let mut m2 = MapaTeclado::desde_keymap(&raro.controller_mapping());
        m2.asignar(ext::CROSS, Some(Key::Space), Resolver::Mover);
        raro.update(|s| guardar_teclado(s, &m2)).unwrap();
        let mapa2 = raro.controller_mapping();
        let tecla2 = |b: u32| mapa2.iter().find(|(x, _)| *x == b).unwrap().1.clone();
        assert_eq!(tecla2(ext::PYRAMID), "Tecla rara");
        assert_eq!(tecla2(ext::CROSS), "Space");
        // El stream: sin tecla para ✕, A en la cruceta izquierda.
        let mapper = crate::backend::sessions::keyboard_mapper_from_settings(&s);
        let apretadas = |k: Key| std::iter::once(k).collect::<std::collections::HashSet<_>>();
        assert_eq!(
            mapper.apply_keyboard_state(&apretadas(Key::Return)).buttons,
            0
        );
        assert_eq!(
            mapper.apply_keyboard_state(&apretadas(Key::A)).buttons,
            chiaki_core::controller::BUTTON_DPAD_LEFT
        );
    }
}
