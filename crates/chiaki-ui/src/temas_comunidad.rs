//! Extra: temas de la comunidad en la app (el formato y la carga están en
//! [`chiaki_settings::temas::comunidad`]).
//!
//! - Al arrancar se leen y, si alguno no se pudo cargar entero, sale un aviso que no bloquea.
//! - En Ajustes → Extras → Apariencia: «Carpeta de temas» la abre y «Exportar tema actual»
//!   guarda el tema en uso como `.toml` para compartirlo o editarlo.

use std::time::Duration;

use chiaki_i18n::t;
use chiaki_settings::temas::comunidad::{self, Fondo, Informe, Problema};
use gpui::{AsyncApp, Context, WeakEntity};

use crate::app::AppShell;
use crate::components::{ToastData, ToastKind};

/// Cuántos archivos se nombran en el aviso (el resto se cuenta).
const MAX_EN_AVISO: usize = 4;

/// Aviso con los archivos que no se cargaron enteros (no hace nada si no hubo problemas).
pub fn avisar(shell: &mut AppShell, informe: &Informe, cx: &mut Context<AppShell>) {
    if let Some(aviso) = aviso(informe) {
        shell.push_toast(aviso, cx);
    }
}

fn aviso(informe: &Informe) -> Option<ToastData> {
    if informe.avisos.is_empty() {
        return None;
    }
    let mut lineas: Vec<String> = informe
        .avisos
        .iter()
        .take(MAX_EN_AVISO)
        .map(|a| format!("{}: {}", a.archivo, motivo(&a.problema)))
        .collect();
    let resto = informe.avisos.len().saturating_sub(MAX_EN_AVISO);
    if resto > 0 {
        lineas.push(t!("settings.extras.themes_skipped_more", n = resto));
    }
    Some(
        ToastData::new(ToastKind::Warn, t!("settings.extras.themes_skipped"))
            .message(lineas.join("\n"))
            .timeout(Duration::from_secs(12)),
    )
}

/// El motivo, traducido (el registro lo guarda en inglés con más detalle).
pub(crate) fn motivo(p: &Problema) -> String {
    match p {
        Problema::Leer(_) => t!("settings.extras.theme_problem_read").to_owned(),
        Problema::Grande => t!("settings.extras.theme_problem_big").to_owned(),
        Problema::Toml { linea: Some(n), .. } => {
            t!("settings.extras.theme_problem_toml", line = n)
        }
        Problema::Toml { linea: None, .. } => {
            t!("settings.extras.theme_problem_toml_nl").to_owned()
        }
        Problema::Formato => t!("settings.extras.theme_problem_format").to_owned(),
        Problema::FormatoNuevo(n) => t!("settings.extras.theme_problem_format_new", n = n),
        Problema::Id => t!("settings.extras.theme_problem_id").to_owned(),
        Problema::IdIntegrado(id) => t!("settings.extras.theme_problem_id_builtin", id = id),
        Problema::IdRepetido(id) => t!("settings.extras.theme_problem_id_taken", id = id),
        Problema::Nombre => t!("settings.extras.theme_problem_name").to_owned(),
        Problema::Autor => t!("settings.extras.theme_problem_author").to_owned(),
        Problema::SinColores => t!("settings.extras.theme_problem_colors").to_owned(),
        Problema::FaltaColor(k) => t!("settings.extras.theme_problem_color_missing", key = k),
        Problema::Color(k) => t!("settings.extras.theme_problem_color", key = k),
        Problema::Ajolote(_) => t!("settings.extras.theme_problem_axolotl").to_owned(),
        Problema::Demasiados => t!(
            "settings.extras.theme_problem_too_many",
            n = comunidad::MAX_TEMAS
        ),
        Problema::Fondo(f) => match f {
            Fondo::Ruta => t!("settings.extras.theme_problem_bg_path"),
            Fondo::NoExiste => t!("settings.extras.theme_problem_bg_missing"),
            Fondo::Tipo => t!("settings.extras.theme_problem_bg_type"),
            Fondo::Grande => t!("settings.extras.theme_problem_bg_big"),
            Fondo::Medidas => t!("settings.extras.theme_problem_bg_size"),
        }
        .to_owned(),
    }
}

/// Abre la carpeta de los temas de la comunidad en el explorador (la crea si falta).
pub fn abrir_carpeta(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let carpeta = comunidad::carpeta();
    match std::fs::create_dir_all(&carpeta) {
        Ok(()) => cx.open_with_system(&carpeta),
        Err(e) => {
            tracing::warn!("themes: could not create {}: {e}", carpeta.display());
            shell.push_toast(
                ToastData::new(
                    ToastKind::Danger,
                    t!("settings.extras.themes_folder_failed"),
                )
                .message(e.to_string()),
                cx,
            );
        }
    }
}

/// Pregunta dónde guardar el tema en uso (de entrada, en la carpeta de temas) y lo exporta. Si
/// queda en esa carpeta, se vuelven a leer los temas y ya sale en el selector.
pub fn exportar(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let tema = crate::theme::actual().tema;
    // Un integrado se exporta como copia (su id no puede repetirse); uno de la comunidad, igual.
    let (sugerido, nombre) = match &tema.comunidad {
        None => (
            format!("{}_personal.toml", tema.id),
            t!(
                "settings.extras.theme_copy",
                name = chiaki_i18n::t(tema.nombre)
            ),
        ),
        // Extra (extensiones): su id es `<extensión>:<tema>`, y `:` no puede ir en un nombre de
        // archivo de Windows: se sugiere solo el del tema.
        Some(c) if c.extension.is_some() => (
            format!("{}.toml", tema.id.rsplit(':').next().unwrap_or(tema.id)),
            crate::theme::actual().nombre_visible().to_owned(),
        ),
        Some(_) => (format!("{}.toml", tema.id), tema.nombre.to_owned()),
    };
    let carpeta = comunidad::carpeta();
    if let Err(e) = std::fs::create_dir_all(&carpeta) {
        tracing::warn!("themes: could not create {}: {e}", carpeta.display());
    }
    let rx = cx.prompt_for_new_path(&carpeta, Some(&sugerido));
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let Ok(Ok(Some(ruta))) = rx.await else {
            return;
        };
        let resultado = comunidad::exportar(tema, &ruta, &nombre);
        let _ = this.update(cx, |shell, cx| match resultado {
            Ok(guardado) => {
                let en_la_carpeta = guardado
                    .parent()
                    .and_then(|p| std::fs::canonicalize(p).ok())
                    .is_some_and(|p| std::fs::canonicalize(&carpeta).ok() == Some(p));
                if en_la_carpeta {
                    let informe = crate::theme::cargar_comunidad();
                    avisar(shell, &informe, cx);
                }
                shell.push_toast(
                    ToastData::new(ToastKind::Success, t!("settings.extras.theme_exported"))
                        .message(t!(
                            "settings.extras.theme_exported_desc",
                            path = guardado.display()
                        )),
                    cx,
                );
            }
            Err(e) => {
                tracing::warn!("themes: could not export to {}: {e}", ruta.display());
                shell.push_toast(
                    ToastData::new(ToastKind::Danger, t!("settings.extras.theme_export_failed"))
                        .message(e.to_string()),
                    cx,
                );
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use chiaki_settings::temas::comunidad::Aviso;

    fn informe(problemas: Vec<Problema>) -> Informe {
        Informe {
            cargados: 0,
            avisos: problemas
                .into_iter()
                .enumerate()
                .map(|(i, problema)| Aviso {
                    archivo: format!("t{i}.toml"),
                    problema,
                })
                .collect(),
        }
    }

    #[test]
    fn sin_problemas_no_hay_aviso() {
        assert!(aviso(&informe(Vec::new())).is_none());
    }

    #[test]
    fn el_aviso_nombra_los_archivos_y_cuenta_el_resto() {
        let todos = vec![
            Problema::Leer(std::io::Error::other("x")),
            Problema::Grande,
            Problema::Toml {
                linea: Some(3),
                detalle: String::new(),
            },
            Problema::Toml {
                linea: None,
                detalle: String::new(),
            },
            Problema::Formato,
            Problema::FormatoNuevo(2),
            Problema::Id,
            Problema::IdIntegrado("vice".into()),
            Problema::IdRepetido("x".into()),
            Problema::Nombre,
            Problema::Autor,
            Problema::SinColores,
            Problema::FaltaColor("bg"),
            Problema::Color("accent"),
            Problema::Ajolote("verde".into()),
            Problema::Demasiados,
            Problema::Fondo(Fondo::Ruta),
            Problema::Fondo(Fondo::NoExiste),
            Problema::Fondo(Fondo::Tipo),
            Problema::Fondo(Fondo::Grande),
            Problema::Fondo(Fondo::Medidas),
        ];
        // Cada motivo tiene su texto, sin marcadores sin cambiar.
        for p in &todos {
            let m = motivo(p);
            assert!(
                !m.is_empty() && !m.starts_with("settings.") && !m.contains('{'),
                "{p:?}: {m}"
            );
        }
        let total = todos.len();
        let a = aviso(&informe(todos)).expect("aviso");
        assert_eq!(a.kind, ToastKind::Warn);
        let texto = a.message.expect("mensaje").to_string();
        assert_eq!(texto.lines().count(), MAX_EN_AVISO + 1);
        assert!(texto.starts_with("t0.toml: "));
        assert!(texto.contains(&(total - MAX_EN_AVISO).to_string()));
    }
}
