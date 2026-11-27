// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Importa la configuración de PS-WRAP (fork de chiaki-ng que guarda QSettings en el
//! registro, `HKCU\Software\PS-WRAP\PS-WRAP`) a `settings.ini` de chiaki-rust.
//!
//! Las claves son las mismas del C++; solo cambia el soporte:
//! - QSettings en el registro guarda `QByteArray` como texto `@ByteArray(...)` (REG_SZ) o,
//!   si contiene bytes 0, como REG_BINARY con ese texto en UTF-16LE.
//! - Los enteros van como REG_DWORD.
//!
//! Nunca se imprimen claves, PIN ni tokens: el informe solo cuenta qué se copió.

use chiaki_settings::hosts::RegisteredHost;
use chiaki_settings::{IniStore, Settings, Value};

#[cfg(windows)]
const RAIZ: &str = r"Software\PS-WRAP\PS-WRAP";

/// Ajustes de `settings/` que existen igual en chiaki-rust y conviene traer.
pub const AJUSTES: &[&str] = &[
    "psn_auth_token",
    "psn_refresh_token",
    "psn_auth_token_expiry",
    "psn_account_id",
    "resolution_local_ps5",
    "fps_local_ps5",
    "bitrate_local_ps5",
    "codec_local_ps5",
    "resolution_remote_ps5",
    "fps_remote_ps5",
    "bitrate_remote_ps5",
    "codec_remote_ps5",
    "packet_loss_reported_max",
    "idr_on_fec_failure",
    "wifi_dropped_notif_percent",
    "hide_cursor",
    "fullscreen_doubleclick",
    "window_type",
    "audio_volume",
    "audio_buffer_size",
    "rumble_haptics_intensity",
    "haptic_override",
    "disconnect_action",
    "suspend_action",
    "remote_play_ask",
    "add_steam_shortcut_ask",
    "buttons_by_pos",
    "dpad_touch_enabled",
    "stream_menu_enabled",
];

/// Valor tal como sale del registro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValorReg {
    Texto(String),
    Dword(u32),
    Qword(u64),
    Binario(Vec<u8>),
}

/// Registro → `Value` de QSettings (misma conversión que `QSettings` en Windows).
/// Bytes UTF-16LE → unidades (un byte suelto al final se ignora).
fn utf16(b: &[u8]) -> Vec<u16> {
    b.as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect()
}

pub fn a_valor(v: &ValorReg) -> Value {
    match v {
        ValorReg::Dword(n) => Value::Int(i64::from(*n)),
        ValorReg::Qword(n) => Value::UInt(*n),
        ValorReg::Texto(s) => Value::from_variant_string(s),
        ValorReg::Binario(b) => {
            if b.len() % 2 == 0 {
                let u = utf16(b);
                // Qt añade el terminador nulo en algunos casos.
                let s = String::from_utf16_lossy(&u);
                Value::from_variant_string(s.strip_suffix('\0').unwrap_or(&s))
            } else {
                Value::ByteArray(b.clone())
            }
        }
    }
}

/// Construye la consola registrada desde sus valores del registro (con la validación de
/// longitudes de `RegisteredHost::load_from`).
pub fn consola_de(valores: &[(String, ValorReg)]) -> RegisteredHost {
    let mut tmp = IniStore::new();
    for (k, v) in valores {
        tmp.set_value(&format!("h/1/{k}"), a_valor(v));
    }
    RegisteredHost::load_from(&tmp, "h/1")
}

/// Una consola es utilizable si tiene clave de registro y `rp_key` completas.
pub fn consola_valida(h: &RegisteredHost) -> bool {
    h.rp_regist_key.iter().any(|&b| b != 0)
        && h.rp_key.iter().any(|&b| b != 0)
        && h.server_mac.mac().iter().any(|&b| b != 0)
}

#[derive(Debug, Default)]
pub struct Informe {
    pub consolas: Vec<String>,
    pub ajustes: usize,
    pub tokens_psn: bool,
    pub avisos: Vec<String>,
}

#[cfg(windows)]
fn leer(clave: &windows_registry::Key) -> Vec<(String, ValorReg)> {
    use windows_registry::Type;
    let Ok(valores) = clave.values() else {
        return Vec::new();
    };
    valores
        .filter_map(|(nombre, v)| {
            let datos: &[u8] = &v;
            let r = match v.ty() {
                Type::U32 => ValorReg::Dword(u32::from_le_bytes(datos.get(..4)?.try_into().ok()?)),
                Type::U64 => ValorReg::Qword(u64::from_le_bytes(datos.get(..8)?.try_into().ok()?)),
                Type::String | Type::ExpandString => {
                    let u = utf16(datos);
                    let s = String::from_utf16_lossy(&u);
                    ValorReg::Texto(s.trim_end_matches('\0').to_owned())
                }
                _ => ValorReg::Binario(datos.to_vec()),
            };
            Some((nombre, r))
        })
        .collect()
}

/// Linux: PS-WRAP solo existe en Windows, así que nunca hay nada que importar.
#[cfg(not(windows))]
pub fn hay_pswrap() -> bool {
    false
}

/// Linux: ver [`hay_pswrap`].
#[cfg(not(windows))]
pub fn importar(_settings: &mut Settings) -> Result<Informe, String> {
    Err(chiaki_i18n::t!("plus.import.not_found").to_string())
}

/// ¿Hay configuración de PS-WRAP en este usuario?
#[cfg(windows)]
pub fn hay_pswrap() -> bool {
    windows_registry::CURRENT_USER
        .open(format!(r"{RAIZ}\registered_hosts"))
        .is_ok()
}

/// Copia consolas registradas y ajustes de PS-WRAP a `settings` (sin guardar: lo hace quien
/// llama). No toca PS-WRAP.
#[cfg(windows)]
pub fn importar(settings: &mut Settings) -> Result<Informe, String> {
    let cu = windows_registry::CURRENT_USER;
    let mut inf = Informe::default();
    let hosts = cu
        .open(format!(r"{RAIZ}\registered_hosts"))
        .map_err(|_| chiaki_i18n::t!("plus.import.not_found").to_string())?;
    let total = match hosts.get_u32("size") {
        Ok(n) => n,
        Err(_) => hosts
            .get_string("size")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
    };
    for n in 1..=total {
        let Ok(k) = hosts.open(n.to_string()) else {
            continue;
        };
        let h = consola_de(&leer(&k));
        if consola_valida(&h) {
            inf.consolas.push(h.server_nickname.clone());
            settings.add_registered_host(h);
        } else {
            inf.avisos
                .push(chiaki_i18n::t!("plus.import.console_incomplete", n = n));
        }
    }
    if let Ok(k) = cu.open(format!(r"{RAIZ}\settings")) {
        for (nombre, v) in leer(&k) {
            if AJUSTES.contains(&nombre.as_str()) {
                if nombre.starts_with("psn_") {
                    inf.tokens_psn = true;
                }
                settings.set_imported_value(&format!("settings/{nombre}"), a_valor(&v));
                inf.ajustes += 1;
            }
        }
    }
    Ok(inf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn convierte_valores_del_registro() {
        assert_eq!(a_valor(&ValorReg::Dword(100_000)), Value::Int(100_000));
        assert_eq!(
            a_valor(&ValorReg::Texto("h265".into())),
            Value::Str("h265".into())
        );
        assert_eq!(
            a_valor(&ValorReg::Texto("@ByteArray(ab\n)".into())),
            Value::ByteArray(vec![b'a', b'b', b'\n'])
        );
        // Con bytes 0 Qt lo guarda como binario UTF-16LE.
        let bin = utf16("@ByteArray(\0\u{1}\u{ff})");
        assert_eq!(
            a_valor(&ValorReg::Binario(bin)),
            Value::ByteArray(vec![0, 1, 0xff])
        );
        let con_nulo = [utf16("@ByteArray(\0)"), vec![0, 0]].concat();
        assert_eq!(
            a_valor(&ValorReg::Binario(con_nulo)),
            Value::ByteArray(vec![0])
        );
    }

    #[test]
    fn arma_la_consola_registrada() {
        // 16 bytes con ceros al final (así llega a REG_BINARY).
        let regist_pad: String = (1..=12u8).map(char::from).chain(['\0'; 4]).collect();
        let rp_key: String = (0x40..0x50u8).map(char::from).collect();
        let valores = vec![
            ("target".to_string(), ValorReg::Dword(1_000_100)),
            (
                "server_nickname".to_string(),
                ValorReg::Texto("PS5-123".into()),
            ),
            (
                "server_mac".to_string(),
                ValorReg::Texto(format!("@ByteArray({})", "\u{a}\u{b}\u{c}\u{d}\u{e}\u{f}")),
            ),
            (
                "rp_regist_key".to_string(),
                ValorReg::Binario(utf16(&format!("@ByteArray({regist_pad})"))),
            ),
            ("rp_key_type".to_string(), ValorReg::Dword(2)),
            (
                "rp_key".to_string(),
                ValorReg::Texto(format!("@ByteArray({rp_key})")),
            ),
            ("console_pin".to_string(), ValorReg::Texto("".into())),
        ];
        let h = consola_de(&valores);
        assert_eq!(h.server_nickname, "PS5-123");
        assert!(h.target.is_ps5());
        assert_eq!(h.server_mac.mac(), &[10, 11, 12, 13, 14, 15]);
        assert_eq!(&h.rp_regist_key[..12], &(1..=12u8).collect::<Vec<_>>()[..]);
        assert_eq!(&h.rp_regist_key[12..], &[0; 4]);
        assert_eq!(h.rp_key, *b"@ABCDEFGHIJKLMNO");
        assert_eq!(h.rp_key_type, 2);
        assert!(consola_valida(&h));
        assert!(!consola_valida(&RegisteredHost::default()));
    }
}

#[cfg(all(windows, test))]
mod comprobacion_local {
    use super::*;

    /// Compara (sin imprimir valores) la consola de PS-WRAP con la importada en
    /// `%LOCALAPPDATA%\Chiaki-Rust\data\settings.ini`. Solo en este equipo: `--ignored`.
    #[test]
    #[ignore]
    fn importada_identica_a_pswrap() {
        let k = windows_registry::CURRENT_USER
            .open(format!(r"{RAIZ}\registered_hosts\1"))
            .expect("PS-WRAP");
        let origen = consola_de(&leer(&k));
        let base = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap())
            .join(r"Chiaki-Rust\data");
        let s = Settings::open_at(chiaki_settings::settings::SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base: base.clone(),
        })
        .expect("settings.ini");
        let destino = s
            .registered_hosts()
            .into_iter()
            .next()
            .expect("consola importada")
            .clone();
        assert!(consola_valida(&origen));
        assert!(
            origen == destino,
            "la consola importada no coincide byte a byte"
        );
        println!("consola importada idéntica a PS-WRAP (claves, MAC, PIN, tipo)");
    }
}
