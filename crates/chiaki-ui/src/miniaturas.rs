//! Extra: las imágenes del juego en Inicio, como en la maqueta: la miniatura de cada clip y la
//! portada de cada dispositivo (un cuadro del último clip o grabación que se hizo jugando en
//! él). Las saca [`chiaki_plus::miniaturas`] en segundo plano, de a una; mientras tanto (o si no
//! hay ffmpeg) se ve el marco o el dibujo de siempre.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use chiaki_plus::miniaturas::{self, Medida};
use chiaki_settings::app_paths;
use gpui::{AsyncApp, Context, WeakEntity};

use crate::app::AppShell;
use crate::clips_recientes::{self, Clip};
use crate::recientes::Reciente;

/// Cuántas imágenes se guardan como mucho (las más nuevas).
const MAXIMO: usize = 200;

/// Un archivo modificado hace menos que esto puede estar grabándose todavía: se espera.
const RECIEN_ESCRITO: i64 = 45;

/// Lo más que puede durar una sesión para que un clip cuente como de ella.
const SESION_MAXIMA: i64 = 12 * 3600;

struct Estado {
    /// Sacando una ahora (se hacen de a una, para no quitarle CPU a nada).
    ocupado: bool,
    /// Las que ya están en la carpeta (para no mirar el disco en cada cuadro).
    listas: BTreeSet<String>,
    /// Las que no se pudieron sacar en esta sesión (no se reintenta en un bucle).
    fallidas: BTreeSet<String>,
    /// No hay ffmpeg (se vuelve a mirar al reiniciar).
    sin_ffmpeg: bool,
    /// Ya hay una vuelta a dibujar pedida para cuando un clip recién guardado esté quieto.
    esperando: bool,
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado {
    ocupado: false,
    listas: BTreeSet::new(),
    fallidas: BTreeSet::new(),
    sin_ffmpeg: false,
    esperando: false,
});

fn carpeta() -> PathBuf {
    app_paths::base_path().join("miniaturas")
}

/// La imagen de `c` en medida `m`, si ya está. Si no, la pide (de a una) y vuelve a dibujar la
/// ventana cuando esté lista.
pub(crate) fn de(c: &Clip, m: Medida, cx: &mut Context<AppShell>) -> Option<PathBuf> {
    let nombre = miniaturas::nombre(&c.ruta, c.hora, m);
    let ruta = carpeta().join(&nombre);
    let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
    if e.listas.contains(&nombre) {
        return Some(ruta);
    }
    if e.fallidas.contains(&nombre) || e.sin_ffmpeg {
        return None;
    }
    match std::fs::metadata(&ruta) {
        Ok(x) if x.len() > 0 => {
            e.listas.insert(nombre);
            return Some(ruta);
        }
        // Vacía: el clip es todo negro (ya se miró en otra sesión).
        Ok(_) => {
            e.fallidas.insert(nombre);
            return None;
        }
        Err(_) => {}
    }
    if e.ocupado {
        return None;
    }
    let edad = clips_recientes::hace(c.hora);
    if edad < RECIEN_ESCRITO {
        // Se vuelve a dibujar cuando ya esté quieto (si no, nada lo pediría).
        if !e.esperando {
            e.esperando = true;
            let falta = Duration::from_secs((RECIEN_ESCRITO - edad.max(0)) as u64 + 1);
            cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
                cx.background_executor().timer(falta).await;
                ESTADO.lock().unwrap_or_else(|p| p.into_inner()).esperando = false;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        return None;
    }
    e.ocupado = true;
    drop(e);
    let entrada = c.ruta.clone();
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let hecha = cx
            .background_executor()
            .spawn(async move {
                let Some(ff) = chiaki_plus::vertical::ffmpeg() else {
                    return Err(None);
                };
                let r = miniaturas::generar(&ff, &entrada, &ruta, m).map_err(Some);
                match &r {
                    Ok(()) => miniaturas::limpiar(&carpeta(), MAXIMO),
                    // Se anota con una imagen vacía, para no volver a mirarlo en cada arranque
                    // (si el clip cambia, cambia el nombre).
                    Err(Some(miniaturas::Fallo::Negro)) => {
                        if let Err(e) = std::fs::write(&ruta, b"") {
                            tracing::debug!("thumbnails: could not mark a black clip: {e}");
                        }
                    }
                    Err(_) => {}
                }
                r
            })
            .await;
        {
            let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
            e.ocupado = false;
            match hecha {
                Ok(()) => {
                    e.listas.insert(nombre);
                }
                Err(None) => {
                    tracing::info!("thumbnails: no ffmpeg, Home shows no game images");
                    e.sin_ffmpeg = true;
                }
                Err(Some(miniaturas::Fallo::Negro)) => {
                    // La consola dormida o sin señal: sin imagen (se ve el dibujo de siempre) y
                    // la portada usa un clip anterior.
                    tracing::info!("thumbnails: a clip is all black, it gets no image");
                    e.fallidas.insert(nombre);
                }
                Err(Some(err)) => {
                    tracing::warn!("thumbnails: could not get a frame from a clip: {err}");
                    e.fallidas.insert(nombre);
                }
            }
        }
        // Con una lista, se dibuja otra vez (y eso pide la siguiente que falte).
        let _ = this.update(cx, |_, cx| cx.notify());
    })
    .detach();
    None
}

/// De qué dispositivo es un clip de la hora `hora`: el de la última sesión de «Recientes» que
/// empezó antes (y hace menos de [`SESION_MAXIMA`]).
fn dueno(hora: i64, recientes: &[Reciente]) -> Option<&str> {
    recientes
        .iter()
        .filter(|r| r.hora <= hora && hora - r.hora <= SESION_MAXIMA)
        .max_by_key(|r| r.hora)
        .map(|r| r.id.as_str())
}

/// El clip más nuevo que se hizo jugando en `id` (`clips` va del más nuevo al más viejo). Los
/// verticales no cuentan: son copias que se hacen después, y recortadas. (La portada usa
/// [`clips_de`], que sigue con los anteriores si este no tiene imagen.)
#[cfg(test)]
pub(crate) fn clip_de<'a>(id: &str, clips: &'a [Clip], recientes: &[Reciente]) -> Option<&'a Clip> {
    clips
        .iter()
        .filter(|c| !c.vertical)
        .find(|c| dueno(c.hora, recientes) == Some(id))
}

/// Los clips que se hicieron jugando en `id`, del más nuevo al más viejo (sin los verticales).
fn clips_de<'a>(
    id: &'a str,
    clips: &'a [Clip],
    recientes: &'a [Reciente],
) -> impl Iterator<Item = &'a Clip> + 'a {
    clips
        .iter()
        .filter(|c| !c.vertical)
        .filter(move |c| dueno(c.hora, recientes) == Some(id))
}

/// Cuántos clips se miran como mucho para la portada de un dispositivo (si los más nuevos son
/// todos negros, se usa uno anterior). Con la consola dormida salen muchos seguidos (visto: 10);
/// cada uno se mira una sola vez (después queda anotado).
const PORTADA_INTENTOS: usize = 16;

/// ¿Ya se sabe que `c` no tiene imagen en `m` (todo negro o roto)?
fn sin_imagen(c: &Clip, m: Medida) -> bool {
    let nombre = miniaturas::nombre(&c.ruta, c.hora, m);
    ESTADO
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .fallidas
        .contains(&nombre)
}

/// La imagen de lo último que se jugó en `id` (la de la portada o, en `m`, otra medida).
pub(crate) fn de_dispositivo(
    id: &str,
    m: Medida,
    shell: &AppShell,
    cx: &mut Context<AppShell>,
) -> Option<PathBuf> {
    let clips = clips_recientes::lista(shell, cx);
    let recientes = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        crate::recientes::lista(&s)
    };
    // El más nuevo que tenga imagen: los que no tienen (todo negro) se saltan. Si el más nuevo
    // todavía se está sacando se espera, para no mostrar uno viejo y cambiarlo enseguida.
    for c in clips_de(id, &clips, &recientes).take(PORTADA_INTENTOS) {
        match de(c, m, cx) {
            Some(ruta) => return Some(ruta),
            None if sin_imagen(c, m) => continue,
            None => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recientes::Clase;

    fn clip(nombre: &str, hora: i64, vertical: bool) -> Clip {
        Clip {
            ruta: PathBuf::from(format!("C:/Clips/{nombre}.mp4")),
            nombre: nombre.into(),
            hora,
            vertical,
        }
    }

    fn reciente(id: &str, hora: i64) -> Reciente {
        Reciente {
            id: id.into(),
            nombre: id.into(),
            clase: Clase::Ps5,
            hora,
        }
    }

    #[test]
    fn cada_clip_es_de_la_ultima_sesion_que_empezo_antes() {
        let recientes = [reciente("ps5", 1_000), reciente("xbox", 5_000)];
        assert_eq!(dueno(999, &recientes), None, "antes de cualquier sesión");
        assert_eq!(dueno(1_000, &recientes), Some("ps5"));
        assert_eq!(dueno(4_999, &recientes), Some("ps5"));
        assert_eq!(dueno(5_001, &recientes), Some("xbox"));
        assert_eq!(
            dueno(5_000 + SESION_MAXIMA + 1, &recientes),
            None,
            "muy después"
        );
    }

    #[test]
    fn la_portada_es_el_clip_mas_nuevo_de_esa_consola() {
        let recientes = [reciente("ps5", 1_000), reciente("captura", 5_000)];
        // Del más nuevo al más viejo, como los da `clips_recientes`.
        let clips = [
            clip("vertical", 9_000, true),
            clip("visor", 6_000, false),
            clip("ps5-b", 3_000, false),
            clip("ps5-a", 2_000, false),
        ];
        assert_eq!(clip_de("ps5", &clips, &recientes).unwrap().nombre, "ps5-b");
        assert_eq!(
            clip_de("captura", &clips, &recientes).unwrap().nombre,
            "visor"
        );
        assert!(clip_de("xbox", &clips, &recientes).is_none());
        assert!(
            clip_de("ps5", &clips, &[]).is_none(),
            "sin recientes, sin portada"
        );
    }
}
