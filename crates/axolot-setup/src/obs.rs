//! OBS Studio (opcional). Axolot lo usa para grabar, guardar clips con F9 y hacer directos, y lo
//! prepara solo (escena, obs-websocket) cuando hace falta; aquí solo se instala. Se usa winget con
//! el paquete oficial `OBSProject.OBSStudio` (instalador de su GitHub, con SHA256 comprobado). Va
//! en Archivos de programa, así que Windows pide permiso. Sin winget, o si falla, se ofrece la
//! página oficial de descarga.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

/// Paquete oficial de OBS en winget (editor: OBS Project).
pub const PAQUETE: &str = "OBSProject.OBSStudio";
pub const DESCARGA: &str = "https://obsproject.com/download";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Dónde puede estar `obs64.exe`: lo mismo que mira Axolot (`chiaki-plus/src/obs.rs`).
fn candidatos() -> Vec<PathBuf> {
    const EXE: &str = r"bin\64bit\obs64.exe";
    let mut v = Vec::new();
    for clave in [r"SOFTWARE\OBS Studio", r"SOFTWARE\WOW6432Node\OBS Studio"] {
        if let Ok(d) = windows_registry::LOCAL_MACHINE
            .open(clave)
            .and_then(|k| k.get_string(""))
        {
            v.push(PathBuf::from(d).join(EXE));
        }
    }
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Some(d) = std::env::var_os(var) {
            v.push(PathBuf::from(d).join("obs-studio").join(EXE));
        }
    }
    v.push(PathBuf::from(r"C:\Program Files\obs-studio").join(EXE));
    if let Some(d) = std::env::var_os("ProgramFiles(x86)") {
        v.push(
            PathBuf::from(d)
                .join(r"Steam\steamapps\common\OBS Studio")
                .join(EXE),
        );
    }
    v
}

/// ¿Está OBS Studio instalado?
pub fn instalado() -> bool {
    candidatos().iter().any(|p| p.is_file())
}

fn winget() -> Command {
    let mut c = Command::new("winget");
    c.stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
    c
}

/// ¿Hay winget? (Windows 10 1809+ y 11 lo traen con el Instalador de aplicaciones.)
pub fn hay_winget() -> bool {
    winget()
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Argumentos de winget: el paquete exacto, del origen oficial, sin preguntas.
pub fn argumentos() -> [&'static str; 9] {
    [
        "install",
        "--id",
        PAQUETE,
        "--exact",
        "--source",
        "winget",
        "--silent",
        "--accept-package-agreements",
        "--accept-source-agreements",
    ]
}

/// Instala OBS Studio con winget y comprueba que quedó (puede tardar unos minutos).
pub fn instalar() -> Result<(), String> {
    if !hay_winget() {
        return Err("winget is not available on this PC".into());
    }
    let salida = winget()
        .args(argumentos())
        .output()
        .map_err(|e| format!("cannot run winget: {e}"))?;
    if instalado() {
        return Ok(());
    }
    // La última línea con texto de winget suele decir por qué (p. ej. permiso cancelado).
    let texto = String::from_utf8_lossy(&salida.stdout);
    let motivo = texto
        .split(['\r', '\n'])
        .map(str::trim)
        .rfind(|l| l.chars().filter(|c| c.is_alphabetic()).count() >= 3)
        .unwrap_or("");
    let codigo = salida.status.code().unwrap_or(-1);
    Err(if motivo.is_empty() {
        format!("winget exit code {codigo}")
    } else {
        format!("winget exit code {codigo}: {motivo}")
    })
}

/// Abre la página oficial de descarga en el navegador.
pub fn abrir_descarga() {
    // SAFETY: cadenas válidas durante la llamada; sin ventana dueña.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(DESCARGA),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busca_donde_axolot() {
        let c = candidatos();
        assert!(c.iter().all(|p| p.ends_with(r"bin\64bit\obs64.exe")));
        assert!(
            c.iter()
                .any(|p| p.starts_with(r"C:\Program Files\obs-studio"))
        );
        // Solo comprueba que no falla: en CI no hay OBS y aquí puede que sí.
        let _ = instalado();
    }

    #[test]
    fn winget_con_el_paquete_oficial_y_sin_preguntas() {
        let a = argumentos();
        assert_eq!(&a[..3], &["install", "--id", "OBSProject.OBSStudio"]);
        for f in ["--exact", "--silent", "--accept-package-agreements"] {
            assert!(a.contains(&f), "{f}");
        }
        let i = a.iter().position(|x| *x == "--source").unwrap();
        assert_eq!(a[i + 1], "winget");
    }
}
