//! Extra: los últimos clips, para «Clips recientes» en Inicio y la sección Clips.
//!
//! Se buscan en la carpeta de clips elegida en Ajustes (o la de grabación de OBS, o Videos) y en
//! la de versiones verticales. Leer carpetas puede tardar (un disco dormido, una carpeta de red),
//! así que se hace en segundo plano cada [`VIGENCIA`] y la interfaz lee lo último que se supo.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{AsyncApp, Context, WeakEntity};

use crate::app::AppShell;

/// Cada cuánto se vuelve a mirar.
const VIGENCIA: Duration = Duration::from_secs(20);

/// Cuántos se recuerdan (la sección Clips muestra todos; Inicio, los primeros).
pub(crate) const MAXIMO: usize = 60;

/// Un clip (o una grabación) en disco.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Clip {
    pub ruta: PathBuf,
    /// Nombre del archivo sin la extensión.
    pub nombre: String,
    /// Hora unix de la última modificación.
    pub hora: i64,
    /// Está en la carpeta de versiones verticales.
    pub vertical: bool,
}

struct Estado {
    lista: Vec<Clip>,
    mirado: Option<Instant>,
    buscando: bool,
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado {
    lista: Vec::new(),
    mirado: None,
    buscando: false,
});

/// La carpeta de clips: la elegida en Ajustes, la de grabación de OBS o la de Videos.
pub(crate) fn carpeta(elegida: &str) -> PathBuf {
    if elegida.trim().is_empty() {
        chiaki_plus::carpetas::grabaciones()
    } else {
        PathBuf::from(elegida.trim())
    }
}

fn es_video(p: &Path) -> bool {
    p.extension().and_then(|x| x.to_str()).is_some_and(|x| {
        ["mp4", "mkv", "mov"]
            .iter()
            .any(|v| x.eq_ignore_ascii_case(v))
    })
}

/// Los videos de `carpeta` (sin entrar en subcarpetas).
fn de_carpeta(carpeta: &Path, vertical: bool) -> Vec<Clip> {
    let Ok(dir) = std::fs::read_dir(carpeta) else {
        return Vec::new();
    };
    dir.flatten()
        .filter_map(|e| {
            let ruta = e.path();
            if !es_video(&ruta) {
                return None;
            }
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let hora = meta
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_secs() as i64;
            let nombre = ruta.file_stem()?.to_string_lossy().into_owned();
            Some(Clip {
                ruta,
                nombre,
                hora,
                vertical,
            })
        })
        .collect()
}

/// Junta las carpetas, del más nuevo al más viejo, sin repetir y como mucho `max`.
pub(crate) fn juntar(mut listas: Vec<Vec<Clip>>, max: usize) -> Vec<Clip> {
    let mut todos: Vec<Clip> = listas.drain(..).flatten().collect();
    todos.sort_by(|a, b| b.hora.cmp(&a.hora).then_with(|| a.nombre.cmp(&b.nombre)));
    todos.dedup_by(|a, b| a.ruta == b.ruta);
    todos.truncate(max);
    todos
}

fn buscar(elegida: String) -> Vec<Clip> {
    let principal = carpeta(&elegida);
    let vertical = chiaki_plus::carpetas::tiktok();
    let mut listas = vec![de_carpeta(&principal, false)];
    if vertical != principal {
        listas.push(de_carpeta(&vertical, true));
    }
    juntar(listas, MAXIMO)
}

/// Los últimos clips según lo último que se supo; si hace rato que no se mira, vuelve a mirar
/// en segundo plano.
pub(crate) fn lista(shell: &AppShell, cx: &mut Context<AppShell>) -> Vec<Clip> {
    let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
    if !e.buscando && e.mirado.is_none_or(|t| t.elapsed() > VIGENCIA) {
        e.buscando = true;
        let elegida = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .plus_clips_carpeta();
        cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
            let lista = cx
                .background_executor()
                .spawn(async move { buscar(elegida) })
                .await;
            let cambio = {
                let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
                e.buscando = false;
                e.mirado = Some(Instant::now());
                let cambio = e.lista != lista;
                e.lista = lista;
                cambio
            };
            if cambio {
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }
    e.lista.clone()
}

/// Olvida la lista (al cambiar de perfil o de carpeta): la próxima vez se mira de nuevo.
pub(crate) fn olvidar() {
    let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
    e.lista.clear();
    e.mirado = None;
}

/// Abre el clip con el reproductor de siempre.
#[cfg(windows)]
pub(crate) fn abrir(ruta: &Path) -> std::io::Result<()> {
    // El Explorador abre el archivo con el programa predeterminado.
    std::process::Command::new("explorer.exe")
        .arg(ruta)
        .spawn()
        .map(drop)
}

/// Linux: con el programa predeterminado del escritorio.
#[cfg(not(windows))]
pub(crate) fn abrir(ruta: &Path) -> std::io::Result<()> {
    std::process::Command::new("xdg-open")
        .arg(ruta)
        .spawn()
        .map(drop)
}

/// Segundos desde la hora unix `hora`.
pub(crate) fn hace(hora: i64) -> i64 {
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    ahora - hora
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(nombre: &str, hora: i64) -> Clip {
        Clip {
            ruta: PathBuf::from(format!("{nombre}.mp4")),
            nombre: nombre.into(),
            hora,
            vertical: false,
        }
    }

    #[test]
    fn junta_del_mas_nuevo_al_mas_viejo() {
        let l = juntar(
            vec![
                vec![clip("a", 1), clip("b", 5)],
                vec![clip("c", 3), clip("b", 5)],
            ],
            10,
        );
        let n: Vec<&str> = l.iter().map(|c| c.nombre.as_str()).collect();
        assert_eq!(n, ["b", "c", "a"]);
        assert_eq!(juntar(vec![vec![clip("a", 1), clip("b", 2)]], 1).len(), 1);
    }

    #[test]
    fn lee_solo_videos_de_la_carpeta() {
        let dir = std::env::temp_dir().join(format!("axolot-clips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for f in ["uno.mp4", "dos.MKV", "nota.txt", "sub/tres.mp4"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let mut n: Vec<String> = de_carpeta(&dir, true)
            .into_iter()
            .map(|c| c.nombre)
            .collect();
        n.sort();
        assert_eq!(n, ["dos", "uno"]);
        assert!(de_carpeta(&dir.join("no-existe"), false).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
