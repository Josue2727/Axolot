//! Extra: las extensiones en la app (fase 1: temas, fondos y traducciones, sin código). El
//! formato, la instalación y las comprobaciones están en [`chiaki_extensiones`]; aquí, cargarlas
//! al arrancar, el flujo de instalar (elegir el archivo, el diálogo de capacidades), quitarlas,
//! activarlas y los textos de cada problema. La página es `pages::settings::extensiones`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use chiaki_extensiones::manifiesto::ErrorManifiesto;
use chiaki_extensiones::zip::{ErrorZip, NoSoportado};
use chiaki_extensiones::{marca, paquete, Capacidad, Incompatible, Paquete, Problema};
use chiaki_i18n::t;
use gpui::{AsyncApp, Context, PathPromptOptions, WeakEntity};

use crate::app::AppShell;
use crate::components::{ButtonVariant, Dialog, DialogButton, ToastData, ToastKind};

/// Cuántos nombres de temas o fondos se ponen en el diálogo (el resto se cuenta).
const MAX_EN_LISTA: usize = 5;

/// Lee las extensiones instaladas y deja sus temas y fondos listos (al arrancar, antes de leer
/// los temas de la comunidad y de elegir el tema y el fondo guardados).
pub fn cargar() {
    chiaki_extensiones::cargar();
    crate::fondos::cargar_de_extensiones();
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
                chiaki_extensiones::instalar::comprobar(&p)?;
                Ok::<Paquete, Problema>(p)
            })
            .await;
        let _ = this.update(cx, |shell, cx| match resultado {
            Ok(p) => confirmar(shell, p, cx),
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

/// Lo que trae el paquete, para el diálogo (con los nombres en el idioma de la app).
pub(crate) fn lo_que_trae(p: &Paquete) -> Vec<String> {
    let idioma = idioma();
    let m = &p.manifiesto;
    let mut items = Vec::new();
    for c in &m.capacidades {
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
            // Pide la capacidad, pero no trae nada de eso.
            _ => {}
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
    items.push(t!("extensiones.sin_codigo").to_owned());
    items
}

/// El diálogo de capacidades: qué es, qué trae y el aviso de que no está verificada.
pub(crate) fn confirmar(shell: &mut AppShell, p: Paquete, cx: &mut Context<AppShell>) {
    let idioma = idioma();
    let m = &p.manifiesto;
    let nombre = p.textos.nombre(idioma).unwrap_or(&m.nombre).to_owned();
    let mut cuerpo = t!(
        "extensiones.instalar_cuerpo",
        version = m.version,
        author = m.autor,
        license = m.licencia
    );
    let descripcion = p.textos.descripcion(idioma).unwrap_or(&m.descripcion);
    if !descripcion.is_empty() {
        cuerpo = format!("{descripcion}\n\n{cuerpo}");
    }
    let items = lo_que_trae(&p);
    let weak = cx.entity().downgrade();
    let paquete = Rc::new(RefCell::new(Some(p)));
    let dialogo = Dialog::new(
        "extension-instalar",
        t!("extensiones.instalar_titulo", name = nombre),
        cuerpo,
    )
    .items(items)
    .aviso(t!("extensiones.sin_verificar"))
    .button(DialogButton::new(t!("common.cancel"), ButtonVariant::Ghost))
    .button(
        DialogButton::new(t!("extensiones.instalar_boton"), ButtonVariant::Primary).action(
            move |_, cx| {
                let Some(p) = paquete.borrow_mut().take() else {
                    return;
                };
                let _ = weak.update(cx, |shell, cx| instalar(shell, p, cx));
            },
        ),
    );
    shell.push_dialog(dialogo, cx);
}

/// Instala el paquete ya aceptado (escribe los bytes que se comprobaron, no vuelve a leer el
/// archivo).
fn instalar(_shell: &mut AppShell, p: Paquete, cx: &mut Context<AppShell>) {
    let nombre = p
        .textos
        .nombre(idioma())
        .unwrap_or(&p.manifiesto.nombre)
        .to_owned();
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
                shell.push_toast(
                    ToastData::new(
                        ToastKind::Success,
                        t!("extensiones.instalada", name = nombre),
                    )
                    .message(t!("extensiones.instalada_desc")),
                    cx,
                );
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
        Incompatible::Codigo => t!("extensiones.i_codigo").to_owned(),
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
            Problema::Incompatible(Incompatible::FormatoNuevo(2)),
            Problema::Incompatible(Incompatible::VersionApp(">=9".into())),
            Problema::Incompatible(Incompatible::Capacidad("red".into())),
            Problema::Incompatible(Incompatible::Codigo),
            Problema::TemaRepetido("x".into()),
            Problema::DemasiadosTemas,
            Problema::FondoDeTema { archivo: "temas/a.toml".into(), problema: Fondo::Tipo },
            Problema::Fondo { id: "x".into(), problema: Fondo::Medidas },
            Problema::DemasiadosIdiomas,
            Problema::SinDeclarar(Capacidad::Temas),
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
    }
}
