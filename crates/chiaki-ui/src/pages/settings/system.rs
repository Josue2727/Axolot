//! Settings-Kategorie „System“ (QML: `SettingsSystem.qml`): Profile,
//! Settings-Backup (Import/Export, libplacebo-Tuning), Logging, Steam,
//! About + Datenordner.

use chiaki_i18n::t;
use chiaki_settings::app_paths;

use crate::app::AppShell;

use super::{action_row, inactive, info_row, select_row, toggle_row, toggle_row_with, Section};

pub(crate) fn sections(
    shell: &mut AppShell,
    _needle: &str,
    _cx: &mut gpui::Context<AppShell>,
) -> Vec<Section> {
    let settings = shell.backend.settings().clone();
    let s = settings.lock().unwrap_or_else(|e| e.into_inner());
    let current = s.current_profile();
    let sanitize = s.log_sanitize();
    let verbose = s.log_verbose();
    let actualizar_solo = s.plus_actualizar_al_abrir();
    let al_abrir_opciones = crate::perfiles::AlAbrir::opciones(&s);
    let al_abrir_valor = crate::perfiles::AlAbrir::de(&s).valor();
    let base = s.paths().base.clone();
    drop(s);

    let mut profiles_section = Section::new(t!("settings.system.section_profiles"));
    // Extra: «Al abrir» (como elegir la cuenta al abrir): preguntar quién juega, el último o
    // siempre uno. Reemplaza el «perfil actual» de antes, que no cambiaba de perfil.
    profiles_section.push(select_row(
        "system-al-abrir",
        t!("perfiles.al_abrir"),
        Some(t!("perfiles.al_abrir_desc")),
        "profile start open default ask who perfil abrir inicio predeterminado preguntar quien juega cuenta",
        true,
        al_abrir_opciones,
        al_abrir_valor,
        |v, s| crate::perfiles::fijar_al_abrir(s, v),
    ));
    if !current.is_empty() {
        profiles_section.push(action_row(
            "system-delete-profile",
            t!("settings.system.delete_profile"),
            Some(&t!("settings.system.delete_profile_desc", name = current)),
            "profile remove delete perfil borrar quitar",
            true,
            t!("settings.system.delete"),
            true,
            |shell, cx| {
                let settings = shell.backend.settings().clone();
                let result = (|| {
                    let mut guard = settings.lock().unwrap_or_else(|e| e.into_inner());
                    let profile = guard.current_profile();
                    if profile.is_empty() {
                        return Ok(());
                    }
                    guard.delete_profile(&profile)
                })();
                let kind = if result.is_ok() {
                    crate::components::ToastKind::Success
                } else {
                    crate::components::ToastKind::Danger
                };
                shell.push_toast(
                    crate::components::ToastData::new(kind, t!("settings.system.profile_delete_title")).message(
                        result
                            .err()
                            .map(|e| e.to_string())
                            .unwrap_or_else(|| t!("settings.system.profile_deleted").into()),
                    ),
                    cx,
                );
            },
        ));
    }

    // Backup: ohne Datei-Dialog im Fundament wird in feste Dateien im
    // data-Ordner exportiert/importiert (dokumentierte Abweichung zum
    // QML-Dateidialog).
    let export_path = base.join("settings-export.ini");
    let mut backup = Section::new(t!("settings.system.section_backup"));
    backup.push(action_row(
        "system-export",
        t!("settings.system.export_settings"),
        Some(&t!("settings.system.export_settings_desc", path = export_path.display())),
        "export backup save file exportar respaldo guardar archivo",
        true,
        t!("settings.system.export"),
        false,
        move |shell, cx| {
            let settings = shell.backend.settings().clone();
            let path = export_path_display();
            let result = settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .export_settings(&path);
            push_result(shell, cx, t!("settings.system.export_settings"), result);
        },
    ));
    backup.push(action_row(
        "system-import",
        t!("settings.system.import_settings"),
        Some(&t!("settings.system.import_settings_desc", path = export_path_display().display())),
        "import restore load file importar restaurar cargar archivo",
        true,
        t!("settings.system.import"),
        false,
        move |shell, cx| {
            let settings = shell.backend.settings().clone();
            let path = export_path_display();
            let result = (|| {
                let mut guard = settings.lock().unwrap_or_else(|e| e.into_inner());
                guard.import_settings(&path)?;
                guard.save()
            })();
            push_result(shell, cx, t!("settings.system.import_settings"), result);
        },
    ));
    backup.push(action_row(
        "system-export-placebo",
        t!("settings.system.export_placebo"),
        Some(t!("settings.system.export_placebo_desc")),
        "placebo export tuning exportar ajuste fino imagen",
        true,
        t!("settings.system.export"),
        false,
        move |shell, cx| {
            let settings = shell.backend.settings().clone();
            let path = placebo_export_path_display();
            let result = settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .export_placebo_settings(&path);
            push_result(shell, cx, t!("settings.system.export_placebo"), result);
        },
    ));
    backup.push(action_row(
        "system-import-placebo",
        t!("settings.system.import_placebo"),
        Some(t!("settings.system.import_placebo_desc")),
        "placebo import tuning importar ajuste fino imagen",
        true,
        t!("settings.system.import"),
        false,
        move |shell, cx| {
            let settings = shell.backend.settings().clone();
            let result = (|| {
                let mut guard = settings.lock().unwrap_or_else(|e| e.into_inner());
                guard.import_placebo_settings(&placebo_export_path_display())?;
                guard.save()
            })();
            push_result(shell, cx, t!("settings.system.import_placebo"), result);
        },
    ));

    let mut logging = Section::new(t!("settings.system.section_logging"));
    logging.push(inactive(toggle_row(
        "system-log-sanitize",
        t!("settings.system.log_sanitize"),
        Some(t!("settings.system.log_sanitize_desc")),
        "sanitize privacy logs registros privacidad limpiar",
        true,
        sanitize,
    ), t!("settings.system.log_sanitize_reason")));
    // log_verbose: wird beim nächsten App-Start als tracing-EnvFilter-Default
    // gelesen (debug statt info); RUST_LOG überschreibt weiterhin.
    logging.push(toggle_row(
        "system-log-verbose",
        t!("settings.system.log_verbose"),
        Some(t!("settings.system.log_verbose_desc")),
        "verbose debug logs registros detallados depuracion depuración",
        true,
        verbose,
    ));

    // Extra: Steam (biblioteca, Steam Input y Modo TV) en su propio archivo.
    let steam = super::steam::section(shell, &current);

    let mut data = Section::new(t!("settings.system.section_data"));
    data.push(action_row(
        "system-open-data",
        t!("settings.system.open_data"),
        Some(&base.display().to_string()),
        "data folder portable files datos carpeta portatil portátil archivos",
        true,
        t!("settings.system.open"),
        false,
        move |_shell, _cx| {
            let _ = std::process::Command::new("explorer").arg(&base).spawn();
        },
    ));

    let mut about = Section::new(t!("settings.system.section_about"));
    about.push(info_row(
        t!("settings.system.about"),
        "about version license agpl credits gpui informacion información licencia creditos créditos version versión",
    ));
    // Extra: que nadie lo revenda.
    about.push(info_row(
        &crate::pages::info::aviso_gratis(),
        "free gratis official oficial download descargar scam estafa pagar paid",
    ));

    // Extra: actualizaciones. Sola al abrir solo en Windows (con el instalador).
    let mut updates = Section::new(t!("settings.system.section_updates"));
    updates.push(toggle_row_with(
        "system-auto-update",
        t!("settings.system.auto_update"),
        Some(t!("settings.system.auto_update_desc")),
        "update updates automatic actualizar actualizaciones automatico automático version versión",
        cfg!(windows),
        actualizar_solo,
        |v, s| s.set_plus_actualizar_al_abrir(v),
    ));
    updates.push(action_row(
        "system-check-update",
        t!("settings.system.check_update"),
        Some(&t!("settings.system.check_update_desc", version = env!("CARGO_PKG_VERSION"))),
        "update check new version buscar actualizacion actualización nueva versión",
        true,
        t!("settings.system.check_now"),
        false,
        crate::actualizacion::buscar_ahora,
    ));

    vec![profiles_section, backup, logging, steam, data, about, updates]
}

/// Extra: imágenes de la biblioteca de Steam (`docs/marca/steam-*.svg`, example `marca`).
pub(super) const STEAM_ICONO: &[u8] = include_bytes!("../../../assets/logo.png");
pub(super) const STEAM_PORTADA: &[u8] = include_bytes!("../../../assets/steam/portada.png");
pub(super) const STEAM_CAPSULA: &[u8] = include_bytes!("../../../assets/steam/capsula.png");
pub(super) const STEAM_CABECERA: &[u8] = include_bytes!("../../../assets/steam/cabecera.png");
pub(super) const STEAM_LOGO: &[u8] = include_bytes!("../../../assets/steam/logo.png");

fn export_path_display() -> std::path::PathBuf {
    app_paths::base_path().join("settings-export.ini")
}

fn placebo_export_path_display() -> std::path::PathBuf {
    app_paths::base_path().join("placebo-export.ini")
}

fn push_result(
    shell: &mut AppShell,
    cx: &mut gpui::Context<AppShell>,
    title: &'static str,
    result: chiaki_settings::settings::Result<()>,
) {
    let kind = if result.is_ok() {
        crate::components::ToastKind::Success
    } else {
        crate::components::ToastKind::Danger
    };
    shell.push_toast(
        crate::components::ToastData::new(kind, title).message(
            result
                .err()
                .map(|e| e.to_string())
                .unwrap_or_else(|| t!("settings.system.done").into()),
        ),
        cx,
    );
}
