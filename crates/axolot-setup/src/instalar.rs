//! Instalar y desinstalar en una carpeta. Aquí solo van los archivos; los accesos directos, el
//! registro y los diálogos están en `sistema` y `dialogo`.
//!
//! Instalar: se descomprime todo en `.instalando` y luego cada archivo se mueve a su sitio. Si un
//! archivo está en uso (Axolot abierto), el viejo se renombra a `*.viejo-<n>` y se pone el nuevo
//! (Windows deja renombrar un exe o una DLL en uso); esos restos se borran en la siguiente
//! instalación. Lo que ya hay en `data/` (ajustes, consolas, registros) nunca se pisa. Al
//! actualizar, lo que traía la versión anterior y la nueva ya no se borra.
//!
//! Extra (plus): la actualización liviana no trae FFmpeg ni SDL3: usa los instalados si son
//! los mismos (su SHA-256). [`falta_para_el_ligero`] lo mira antes de tocar nada.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::paquete;

/// Lista de lo instalado (marca la carpeta como instalación de Axolot).
pub const LISTA: &str = "instalado.txt";
pub const DESINSTALADOR: &str = "desinstalar.exe";
pub const EXE: &str = "axolot.exe";
/// Marca de «instalado para todos los usuarios», junto a axolot.exe. Con ella Axolot no usa
/// `data/` junto al exe (la compartirían todos) y cada usuario guarda lo suyo en
/// `%APPDATA%\Axolot`. El mismo nombre está en `chiaki-settings` (`app_paths.rs`).
pub const MARCA_TODOS: &str = "todos-los-usuarios.txt";
/// Lo que dice la marca.
pub const TEXTO_MARCA_TODOS: &str = "Axolot is installed for all users of this computer.\r\n\
Each user's settings, consoles and recordings are kept in %APPDATA%\\Axolot.\r\n";
const PREPARANDO: &str = ".instalando";
/// Carpetas que crea Axolot al usarse (se borran solo si se pide borrar los datos).
pub const DATOS: [&str; 2] = ["data", "whisper"];

#[derive(Debug, Default)]
pub struct Instalado {
    /// Rutas relativas instaladas (con '/').
    pub archivos: Vec<String>,
    /// Algún archivo estaba en uso (Axolot abierto): hace falta reabrirlo.
    pub en_uso: bool,
    /// Bytes de lo instalado (para «Aplicaciones instaladas»).
    pub bytes: u64,
}

fn segundos() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `axolot.exe` → `axolot.viejo-<n>.exe`.
fn nombre_viejo(ruta: &Path, n: u64) -> PathBuf {
    let tallo = ruta
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let nombre = match ruta.extension() {
        Some(ext) => format!("{tallo}.viejo-{n}.{}", ext.to_string_lossy()),
        None => format!("{tallo}.viejo-{n}"),
    };
    ruta.with_file_name(nombre)
}

fn es_viejo(nombre: &str) -> bool {
    nombre.contains(".viejo-")
}

/// Borra los restos `*.viejo-*` (de instalaciones con Axolot abierto). Los que sigan en uso se
/// quedan para la próxima.
fn borrar_viejos(dir: &Path) {
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let p = e.path();
        if p.is_dir() {
            if e.file_name() != PREPARANDO && !DATOS.iter().any(|d| e.file_name() == *d) {
                borrar_viejos(&p);
            }
        } else if es_viejo(&e.file_name().to_string_lossy()) {
            let _ = fs::remove_file(&p);
        }
    }
}

/// Pone `nuevo` en `destino`. `Ok(true)` = el de antes estaba en uso y quedó como `*.viejo-*`.
fn poner(nuevo: &Path, destino: &Path) -> io::Result<bool> {
    if let Some(padre) = destino.parent() {
        fs::create_dir_all(padre)?;
    }
    match fs::rename(nuevo, destino) {
        Ok(()) => Ok(false),
        Err(e) if destino.exists() => {
            let viejo = nombre_viejo(destino, segundos());
            fs::rename(destino, &viejo).map_err(|e2| {
                io::Error::new(
                    e2.kind(),
                    format!("cannot replace {} ({e}; {e2})", destino.display()),
                )
            })?;
            fs::rename(nuevo, destino)?;
            Ok(true)
        }
        Err(e) => Err(e),
    }
}

/// Extra (plus): si el paquete de `exe` es una actualización liviana, qué le falta en `destino`
/// (un archivo que no está, o que no es el mismo). `Ok(None)`: no es liviana, o tiene todo.
/// No toca nada.
pub fn falta_para_el_ligero(exe: &Path, destino: &Path) -> io::Result<Option<String>> {
    for r in paquete::reutilizables(exe)? {
        let Some(rel) = paquete::ruta_segura(&r.ruta) else {
            return Ok(Some(format!("{} is not a valid path", r.ruta)));
        };
        let ruta = destino.join(rel);
        let tam = match fs::metadata(&ruta) {
            Ok(m) if m.is_file() => m.len(),
            _ => return Ok(Some(format!("{} is not installed", r.ruta))),
        };
        if tam != r.tam || paquete::sha256_de(&ruta)? != r.sha256 {
            return Ok(Some(format!("the installed {} is not the same", r.ruta)));
        }
    }
    Ok(None)
}

/// Instala (o actualiza) el paquete de `exe` en `destino`. `avance` recibe bytes sin comprimir
/// leídos (de `pie.total`). `para_todos`: sin `data/` (cada usuario tiene la suya en
/// `%APPDATA%\Axolot`) y con la marca [`MARCA_TODOS`].
pub fn instalar(exe: &Path, destino: &Path, para_todos: bool, avance: impl FnMut(u64)) -> io::Result<Instalado> {
    // Extra (plus): la actualización liviana solo si tiene todo lo que reutiliza (y entonces
    // antes de tocar nada; quien llama ya lo miró, ver `main.rs`).
    if let Some(falta) = falta_para_el_ligero(exe, destino)? {
        let detalle = format!("this light update needs the full installer: {falta}");
        return Err(io::Error::other(detalle));
    }
    let nueva = !destino.exists();
    fs::create_dir_all(destino)?;
    borrar_viejos(destino);
    let preparando = destino.join(PREPARANDO);
    if preparando.exists() {
        fs::remove_dir_all(&preparando)?;
    }
    let resultado = (|| {
        let (_, escritos, reusos) = paquete::extraer_con_reusos(exe, &preparando, avance)?;
        let mut hecho = Instalado::default();
        // Extra (plus): lo que reutiliza la liviana ya está en su lugar (comprobado arriba).
        for r in &reusos {
            hecho.bytes += r.tam;
            hecho.archivos.push(r.ruta.clone());
        }
        for rel in &escritos {
            let rel_ruta = paquete::ruta_segura(rel)
                .ok_or_else(|| io::Error::other(format!("unsafe path: {rel}")))?;
            let final_ = destino.join(&rel_ruta);
            // Los datos del usuario no se pisan (el README de data/ incluido). Para todos, data/
            // no va.
            if rel.starts_with("data/") && (para_todos || final_.exists()) {
                continue;
            }
            hecho.bytes += fs::metadata(preparando.join(&rel_ruta))?.len();
            hecho.en_uso |= poner(&preparando.join(&rel_ruta), &final_)?;
            hecho.archivos.push(rel.clone());
        }
        // El desinstalador es este mismo programa sin el paquete.
        let des = preparando.join(DESINSTALADOR);
        paquete::copiar_sin_paquete(exe, &des)?;
        hecho.bytes += fs::metadata(&des)?.len();
        hecho.en_uso |= poner(&des, &destino.join(DESINSTALADOR))?;
        hecho.archivos.push(DESINSTALADOR.to_owned());
        let marca = destino.join(MARCA_TODOS);
        if para_todos {
            fs::write(&marca, TEXTO_MARCA_TODOS)?;
            hecho.archivos.push(MARCA_TODOS.to_owned());
        } else if marca.is_file() {
            fs::remove_file(&marca)?;
        }
        quitar_sobrantes(destino, &hecho.archivos);
        escribir_lista(destino, &hecho.archivos)?;
        Ok(hecho)
    })();
    let _ = fs::remove_dir_all(&preparando);
    if resultado.is_err() && nueva {
        // Si falló una instalación nueva no queda la carpeta vacía (remove_dir no borra si hay algo).
        let _ = fs::remove_dir(destino);
    }
    resultado
}

/// Borra lo de la lista anterior que la versión nueva (`ahora`) ya no trae, menos `data/`. Lo que
/// esté en uso queda como `*.viejo-*` (se borra en la próxima). Windows no distingue mayúsculas:
/// `Foo.dll` → `foo.dll` es el mismo archivo y no se borra.
fn quitar_sobrantes(destino: &Path, ahora: &[String]) {
    let Ok(antes) = leer_lista(destino) else {
        return;
    };
    let ahora: std::collections::HashSet<String> = ahora.iter().map(|a| a.to_lowercase()).collect();
    let mut algo = false;
    for rel in antes {
        if rel.starts_with("data/") || ahora.contains(&rel.to_lowercase()) {
            continue;
        }
        let Some(r) = paquete::ruta_segura(&rel) else {
            continue;
        };
        let p = destino.join(r);
        if fs::remove_file(&p).is_err() && p.is_file() {
            let _ = fs::rename(&p, nombre_viejo(&p, segundos()));
        }
        algo = true;
    }
    if algo {
        borrar_vacias(destino);
    }
}

fn escribir_lista(destino: &Path, archivos: &[String]) -> io::Result<()> {
    let mut texto = format!("# Axolot {}\n", env!("CARGO_PKG_VERSION"));
    for a in archivos {
        texto.push_str(a);
        texto.push('\n');
    }
    fs::write(destino.join(LISTA), texto)
}

/// Rutas de la lista de lo instalado (sin comentarios ni rutas raras).
pub fn leer_lista(destino: &Path) -> io::Result<Vec<String>> {
    let texto = fs::read_to_string(destino.join(LISTA))?;
    Ok(texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter(|l| paquete::ruta_segura(l).is_some())
        .map(str::to_owned)
        .collect())
}

/// ¿Hay una instalación de Axolot en `destino`?
pub fn hay_instalacion(destino: &Path) -> bool {
    destino.join(LISTA).is_file()
}

/// ¿Está Axolot abierto desde `destino`? (su exe no se deja abrir en exclusiva).
pub fn axolot_abierto(destino: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    let exe = destino.join(EXE);
    exe.exists()
        && fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&exe)
            .is_err()
}

/// Borra lo instalado en `destino` (y los datos si `borrar_datos`). No toca `exe_actual` (el
/// desinstalador en marcha: se borra luego con [`crate::sistema::borrar_al_salir`]).
/// Devuelve lo que no se pudo borrar.
pub fn desinstalar(
    destino: &Path,
    borrar_datos: bool,
    exe_actual: &Path,
) -> io::Result<Vec<PathBuf>> {
    if !hay_instalacion(destino) {
        return Err(io::Error::other(format!(
            "no Axolot installation in {}",
            destino.display()
        )));
    }
    let mut quedan = Vec::new();
    let mismo = |p: &Path| {
        fs::canonicalize(p)
            .ok()
            .is_some_and(|a| fs::canonicalize(exe_actual).ok() == Some(a))
    };
    for rel in leer_lista(destino)? {
        let Some(r) = paquete::ruta_segura(&rel) else {
            continue;
        };
        if r.starts_with("data") && !borrar_datos {
            continue;
        }
        let p = destino.join(r);
        if mismo(&p) {
            continue;
        }
        match fs::remove_file(&p) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => quedan.push(p),
        }
    }
    borrar_viejos(destino);
    if borrar_datos {
        for d in DATOS {
            let p = destino.join(d);
            if p.exists() && fs::remove_dir_all(&p).is_err() {
                quedan.push(p);
            }
        }
    }
    let _ = fs::remove_file(destino.join(LISTA));
    borrar_vacias(destino);
    // Solo si quedó vacía (con el desinstalador dentro la quita `borrar_al_salir`).
    let _ = fs::remove_dir(destino);
    Ok(quedan)
}

/// Borra las subcarpetas vacías (no la propia `dir`).
fn borrar_vacias(dir: &Path) {
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let p = e.path();
        if p.is_dir() {
            borrar_vacias(&p);
            let _ = fs::remove_dir(&p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporal(nombre: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("axolot-instalar-{nombre}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// Un instalador de prueba con `axolot.exe`, una DLL, licencias y `data/README.txt`.
    fn instalador(base: &Path, version: &str) -> PathBuf {
        let origen = base.join(format!("origen-{version}"));
        fs::create_dir_all(origen.join("data")).unwrap();
        fs::create_dir_all(origen.join("licenses")).unwrap();
        fs::write(origen.join(EXE), format!("axolot {version}")).unwrap();
        fs::write(origen.join("SDL3.dll"), format!("sdl {version}")).unwrap();
        fs::write(origen.join("licenses/sdl3-license"), "zlib").unwrap();
        fs::write(origen.join("data/README.txt"), format!("readme {version}")).unwrap();
        let stub = base.join("stub.exe");
        fs::write(&stub, b"MZ desinstalador").unwrap();
        let exe = base.join(format!("setup-{version}.exe"));
        paquete::empaquetar(&stub, &origen, &exe).unwrap();
        exe
    }

    /// La actualización liviana de `version`: sin la SDL3 (la reutiliza del instalado).
    fn ligero(base: &Path, version: &str) -> PathBuf {
        let completo = instalador(base, version);
        let exe = base.join(format!("ligero-{version}.exe"));
        let origen = base.join(format!("origen-{version}"));
        paquete::empaquetar_con(&completo, &origen, &exe, &["SDL3.dll".to_owned()]).unwrap();
        exe
    }

    /// Todos los archivos de la carpeta con su contenido (para ver que no se tocó nada).
    fn foto(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut v: Vec<_> = paquete::listar(dir)
            .unwrap()
            .into_iter()
            .map(|r| {
                let c = fs::read(dir.join(&r)).unwrap();
                (r, c)
            })
            .collect();
        v.sort();
        v
    }

    #[test]
    fn el_ligero_reutiliza_la_misma_dll() {
        let base = temporal("ligero-ok");
        let destino = base.join("Axolot");
        // La SDL3 de la 1 y de la 2 iguales (como FFmpeg entre versiones).
        instalar(&instalador(&base, "1"), &destino, false, |_| {}).unwrap();
        instalador(&base, "2");
        fs::write(base.join("origen-2/SDL3.dll"), "sdl 1").unwrap();
        let l2 = base.join("ligero-2.exe");
        let reusar = ["SDL3.dll".to_owned()];
        let origen = base.join("origen-2");
        paquete::empaquetar_con(&base.join("stub.exe"), &origen, &l2, &reusar).unwrap();
        assert_eq!(falta_para_el_ligero(&l2, &destino).unwrap(), None);
        let hecho = instalar(&l2, &destino, false, |_| {}).unwrap();
        assert_eq!(fs::read_to_string(destino.join(EXE)).unwrap(), "axolot 2");
        assert_eq!(fs::read_to_string(destino.join("SDL3.dll")).unwrap(), "sdl 1");
        // Sigue en la lista de lo instalado (desinstalar la borra; actualizar no la quita).
        assert!(hecho.archivos.contains(&"SDL3.dll".to_owned()));
        assert!(leer_lista(&destino).unwrap().contains(&"SDL3.dll".to_owned()));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn el_ligero_con_otra_dll_no_toca_nada() {
        let base = temporal("ligero-otra");
        let destino = base.join("Axolot");
        instalar(&instalador(&base, "1"), &destino, false, |_| {}).unwrap();
        let antes = foto(&destino);
        // La liviana de la 2 trae la huella de «sdl 2»; la instalada es «sdl 1».
        let l2 = ligero(&base, "2");
        let falta = falta_para_el_ligero(&l2, &destino).unwrap().unwrap();
        assert!(falta.contains("SDL3.dll is not the same"), "{falta}");
        assert!(instalar(&l2, &destino, false, |_| {}).is_err());
        assert_eq!(foto(&destino), antes, "nothing changed");
        // Mismo tamaño, otro contenido: tampoco.
        fs::write(destino.join("SDL3.dll"), "sdl X").unwrap();
        assert!(falta_para_el_ligero(&l2, &destino).unwrap().is_some());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn el_ligero_sin_la_dll_no_toca_nada() {
        let base = temporal("ligero-falta");
        let destino = base.join("Axolot");
        instalar(&instalador(&base, "2"), &destino, false, |_| {}).unwrap();
        fs::remove_file(destino.join("SDL3.dll")).unwrap();
        let antes = foto(&destino);
        let l2 = ligero(&base, "2");
        let falta = falta_para_el_ligero(&l2, &destino).unwrap().unwrap();
        assert!(falta.contains("SDL3.dll is not installed"), "{falta}");
        assert!(instalar(&l2, &destino, false, |_| {}).is_err());
        assert_eq!(foto(&destino), antes, "nothing changed");
        // Sin nada instalado: tampoco, y no queda la carpeta.
        let otro = base.join("Nuevo");
        assert!(falta_para_el_ligero(&l2, &otro).unwrap().is_some());
        assert!(instalar(&l2, &otro, false, |_| {}).is_err());
        assert!(!otro.exists());
        // El completo no es liviano.
        assert_eq!(falta_para_el_ligero(&instalador(&base, "2"), &otro).unwrap(), None);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn nombres_viejos() {
        let p = Path::new(r"C:\x\axolot.exe");
        assert_eq!(nombre_viejo(p, 5), Path::new(r"C:\x\axolot.viejo-5.exe"));
        assert!(es_viejo("axolot.viejo-033222.exe"));
        assert!(!es_viejo("axolot.exe"));
    }

    #[test]
    fn instala_actualiza_y_desinstala() {
        let base = temporal("ciclo");
        let destino = base.join("Axolot");
        let v1 = instalador(&base, "1");
        let hecho = instalar(&v1, &destino, false, |_| {}).unwrap();
        assert!(!hecho.en_uso);
        assert!(hecho.archivos.contains(&EXE.to_owned()));
        assert_eq!(fs::read_to_string(destino.join(EXE)).unwrap(), "axolot 1");
        assert_eq!(
            fs::read(destino.join(DESINSTALADOR)).unwrap(),
            b"MZ desinstalador"
        );
        assert!(hay_instalacion(&destino));
        assert!(!destino.join(PREPARANDO).exists());

        // Ajustes del usuario y un resto de una instalación anterior.
        fs::write(destino.join("data/settings.ini"), "[plus]\n").unwrap();
        fs::write(destino.join("data/README.txt"), "mío").unwrap();
        fs::write(destino.join("axolot.viejo-1.exe"), "viejo").unwrap();

        let v2 = instalador(&base, "2");
        instalar(&v2, &destino, false, |_| {}).unwrap();
        assert_eq!(fs::read_to_string(destino.join(EXE)).unwrap(), "axolot 2");
        assert_eq!(
            fs::read_to_string(destino.join("SDL3.dll")).unwrap(),
            "sdl 2"
        );
        assert_eq!(
            fs::read_to_string(destino.join("data/settings.ini")).unwrap(),
            "[plus]\n"
        );
        assert_eq!(
            fs::read_to_string(destino.join("data/README.txt")).unwrap(),
            "mío"
        );
        assert!(!destino.join("axolot.viejo-1.exe").exists());
        let lista = leer_lista(&destino).unwrap();
        assert!(lista.contains(&"licenses/sdl3-license".to_owned()));
        assert!(!lista.contains(&"data/README.txt".to_owned()));

        // Desinstalar sin borrar datos: quedan data/ y la carpeta.
        let otro = base.join("no-soy-yo.exe");
        let quedan = desinstalar(&destino, false, &otro).unwrap();
        assert!(quedan.is_empty(), "{quedan:?}");
        assert!(!destino.join(EXE).exists());
        assert!(!destino.join(DESINSTALADOR).exists());
        assert!(!destino.join("licenses").exists());
        assert!(!hay_instalacion(&destino));
        assert!(destino.join("data/settings.ini").exists());
        // Sin lista no se borra nada más.
        assert!(desinstalar(&destino, true, &otro).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn actualizar_borra_lo_que_ya_no_viene() {
        let base = temporal("sobrantes");
        let destino = base.join("Axolot");
        let stub = base.join("stub.exe");
        fs::write(&stub, b"MZ desinstalador").unwrap();
        let paquete_con = |nombre: &str, archivos: &[(&str, &str)]| {
            let origen = base.join(nombre);
            for (rel, texto) in archivos {
                let p = origen.join(rel);
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(p, texto).unwrap();
            }
            let exe = base.join(format!("{nombre}.exe"));
            paquete::empaquetar(&stub, &origen, &exe).unwrap();
            exe
        };
        let v1 = paquete_con(
            "v1",
            &[
                (EXE, "1"),
                ("Mayus.dll", "1"),
                ("solo-v1.txt", "1"),
                ("sub/hondo/viejo.txt", "1"),
                ("data/README.txt", "1"),
            ],
        );
        let v2 = paquete_con(
            "v2",
            &[(EXE, "2"), ("mayus.dll", "2"), ("nuevo.txt", "2"), ("data/README.txt", "2")],
        );
        instalar(&v1, &destino, false, |_| {}).unwrap();
        fs::write(destino.join("data/settings.ini"), "mío").unwrap();
        instalar(&v2, &destino, false, |_| {}).unwrap();
        assert!(!destino.join("solo-v1.txt").exists());
        assert!(!destino.join("sub").exists(), "empty folders go too");
        assert_eq!(fs::read_to_string(destino.join("mayus.dll")).unwrap(), "2");
        assert!(destino.join("nuevo.txt").exists());
        assert_eq!(fs::read_to_string(destino.join("data/README.txt")).unwrap(), "1");
        assert!(destino.join("data/settings.ini").exists());
        let lista = leer_lista(&destino).unwrap();
        assert!(!lista.iter().any(|l| l == "solo-v1.txt"));
        // Desinstalar no deja nada fuera de data/.
        let quedan = desinstalar(&destino, false, &base.join("otro.exe")).unwrap();
        assert!(quedan.is_empty(), "{quedan:?}");
        let resto: Vec<_> = fs::read_dir(&destino)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(resto, ["data"]);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn para_todos_sin_data_y_con_marca() {
        let base = temporal("todos");
        let destino = base.join("Axolot");
        let hecho = instalar(&instalador(&base, "1"), &destino, true, |_| {}).unwrap();
        assert!(destino.join(EXE).exists());
        assert!(!destino.join("data").exists(), "data/ es de cada usuario");
        assert_eq!(fs::read_to_string(destino.join(MARCA_TODOS)).unwrap(), TEXTO_MARCA_TODOS);
        assert!(hecho.archivos.contains(&MARCA_TODOS.to_owned()));
        assert!(leer_lista(&destino).unwrap().contains(&MARCA_TODOS.to_owned()));
        // Al desinstalar se va también la marca.
        let quedan = desinstalar(&destino, false, &base.join("otro.exe")).unwrap();
        assert!(quedan.is_empty(), "{quedan:?}");
        assert!(!destino.exists(), "no queda nada");
        // Si después se instala para el usuario en la misma carpeta, la marca no queda.
        fs::create_dir_all(&destino).unwrap();
        fs::write(destino.join(MARCA_TODOS), "vieja").unwrap();
        instalar(&instalador(&base, "1"), &destino, false, |_| {}).unwrap();
        assert!(!destino.join(MARCA_TODOS).exists());
        assert!(destino.join("data/README.txt").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn desinstalar_con_datos_y_sin_tocar_el_desinstalador_en_marcha() {
        let base = temporal("datos");
        let destino = base.join("Axolot");
        instalar(&instalador(&base, "1"), &destino, false, |_| {}).unwrap();
        fs::create_dir_all(destino.join("whisper")).unwrap();
        fs::write(destino.join("whisper/modelo.bin"), "m").unwrap();
        fs::write(destino.join("data/settings.ini"), "x").unwrap();
        let en_marcha = destino.join(DESINSTALADOR);
        let quedan = desinstalar(&destino, true, &en_marcha).unwrap();
        assert!(quedan.is_empty(), "{quedan:?}");
        assert!(!destino.join("data").exists());
        assert!(!destino.join("whisper").exists());
        // El desinstalador en marcha se queda (se borra al salir).
        assert!(en_marcha.exists());
        let _ = fs::remove_dir_all(&base);
    }
}
