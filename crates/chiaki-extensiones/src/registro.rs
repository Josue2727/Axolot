//! Las extensiones instaladas: leerlas de su carpeta, ver en qué estado está cada una y dejar
//! registrados los temas y fondos de las activas.
//!
//! Una extensión instalada se vuelve a comprobar cada vez que se carga: su registro
//! (`.instalacion.toml`) tiene que existir, sus archivos tienen que ser los mismos (los `.toml`
//! con el mismo CRC; las imágenes con el mismo tamaño, y se vuelven a mirar sus cabeceras), no
//! puede haber nada más en la carpeta y el manifiesto no puede pedir más de lo que se aceptó.
//! Si algo no cuadra queda como [`Estado::Danada`] y no se carga nada de ella.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use chiaki_settings::temas::{self, comunidad, Tema};

use crate::codigo;
use crate::instalar::{self, Registro, REGISTRO};
use crate::manifiesto::{self, Capacidad, Incompatible, Manifiesto};
use crate::marca;
use crate::paquete::{self, Problema, MAX_ARCHIVOS, MAX_TOML};
use crate::textos::{self, Textos};

/// En qué estado está una extensión instalada.
#[derive(Debug)]
pub enum Estado {
    /// Cargada: sus temas y fondos están en Apariencia.
    Activa,
    /// Instalada, pero apagada.
    Desactivada,
    /// Válida, pero pide algo que esta versión no tiene.
    Incompatible(Incompatible),
    /// Le falta algo, cambió desde que se instaló o no se puede leer.
    Danada(Problema),
}

impl Estado {
    pub fn activa(&self) -> bool {
        matches!(self, Estado::Activa)
    }
}

/// Un fondo de una extensión activa.
#[derive(Debug, Clone, PartialEq)]
pub struct FondoDeExtension {
    /// `<extensión>:<fondo>` (lo que se guarda en los ajustes).
    pub id: String,
    /// El id dentro de la extensión (para buscar su traducción).
    pub id_local: String,
    pub extension: String,
    /// El nombre del manifiesto (sin traducir: ver [`Instalada::nombre_fondo`]).
    pub nombre: String,
    pub ruta: PathBuf,
    pub opacidad: f32,
}

/// El código de una extensión instalada (lo carga `chiaki-extensiones-codigo`, en su hilo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodigoInstalado {
    pub ruta: PathBuf,
    /// Tamaño y CRC del registro de la instalación: si no cuadran, no se carga.
    pub tamano: u64,
    pub crc: u32,
}

/// Lee el código de una extensión instalada y comprueba que sea el que se instaló.
pub fn leer_codigo(c: &CodigoInstalado) -> Result<Vec<u8>, Problema> {
    let modificada = || Problema::Modificada(codigo::ARCHIVO.to_owned());
    if c.tamano > codigo::MAX_CODIGO {
        return Err(modificada());
    }
    let meta = fs::symlink_metadata(&c.ruta).map_err(|_| modificada())?;
    if !meta.is_file() || meta.len() != c.tamano {
        return Err(modificada());
    }
    let bytes = fs::read(&c.ruta).map_err(|_| modificada())?;
    if bytes.len() as u64 != c.tamano || crc32fast::hash(&bytes) != c.crc {
        return Err(modificada());
    }
    Ok(bytes)
}

/// Una extensión instalada.
#[derive(Debug)]
pub struct Instalada {
    /// El nombre de su carpeta.
    pub id: String,
    pub carpeta: PathBuf,
    /// `None` si no se pudo leer (entonces está dañada).
    pub manifiesto: Option<Manifiesto>,
    pub textos: Textos,
    pub estado: Estado,
    /// Sus temas, ya listos (vacío si no está activa).
    pub temas: Vec<&'static Tema>,
    /// Sus fondos (vacío si no está activa).
    pub fondos: Vec<FondoDeExtension>,
    /// Cuántos temas y fondos trae, aunque no esté activa (para la lista).
    pub cuantos_temas: usize,
    pub cuantos_fondos: usize,
    /// Su `icono.png`, si trae.
    pub icono: Option<PathBuf>,
    /// Su código, si trae.
    pub codigo: Option<CodigoInstalado>,
}

impl Instalada {
    /// El nombre en `idioma` (el de la app), o el del manifiesto, o el id.
    pub fn nombre(&self, idioma: &str) -> &str {
        self.textos
            .nombre(idioma)
            .or(self.manifiesto.as_ref().map(|m| m.nombre.as_str()))
            .unwrap_or(&self.id)
    }

    pub fn descripcion(&self, idioma: &str) -> &str {
        self.textos
            .descripcion(idioma)
            .or(self.manifiesto.as_ref().map(|m| m.descripcion.as_str()))
            .unwrap_or_default()
    }

    /// El nombre del tema `id_local` en `idioma`, si la extensión lo traduce.
    pub fn nombre_tema(&self, id_local: &str, idioma: &str) -> Option<&str> {
        self.textos.tema(id_local, idioma)
    }

    pub fn nombre_fondo<'a>(&'a self, f: &'a FondoDeExtension, idioma: &str) -> &'a str {
        self.textos.fondo(&f.id_local, idioma).unwrap_or(&f.nombre)
    }
}

/// Lo que se cargó la última vez.
#[derive(Debug, Default)]
pub struct Cargadas {
    pub extensiones: Vec<Instalada>,
    /// Se arrancó en modo seguro: no se cargó ninguna.
    pub modo_seguro: bool,
}

impl Cargadas {
    pub fn buscar(&self, id: &str) -> Option<&Instalada> {
        self.extensiones.iter().find(|e| e.id == id)
    }

    /// Los fondos de las activas, en orden.
    pub fn fondos(&self) -> impl Iterator<Item = (&Instalada, &FondoDeExtension)> {
        self.extensiones
            .iter()
            .flat_map(|e| e.fondos.iter().map(move |f| (e, f)))
    }

    /// Las activas que llevan código (en modo seguro, ninguna).
    pub fn con_codigo(&self) -> impl Iterator<Item = &Instalada> {
        let modo_seguro = self.modo_seguro;
        self.extensiones
            .iter()
            .filter(move |e| !modo_seguro && e.estado.activa() && e.codigo.is_some())
    }

    /// La extensión que trae el tema `id_global` (`<extensión>:<tema>`) y el id del tema dentro
    /// de ella.
    pub fn de_tema<'a>(&'a self, id_global: &'a str) -> Option<(&'a Instalada, &'a str)> {
        let (ext, local) = id_global.split_once(':')?;
        Some((self.buscar(ext)?, local))
    }
}

static CARGADAS: RwLock<Option<Arc<Cargadas>>> = RwLock::new(None);

/// Lo que se cargó la última vez (vacío si todavía no se cargó).
pub fn cargadas() -> Arc<Cargadas> {
    CARGADAS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_default()
}

/// Lee la carpeta de extensiones, registra los temas de las activas (en lugar de los que hubiera)
/// y lo deja para [`cargadas`]. En modo seguro solo lista las instaladas, sin cargar nada.
pub fn cargar() -> Arc<Cargadas> {
    let cargadas = Arc::new(cargar_de(&instalar::carpeta(), crate::modo_seguro()));
    temas::registrar_de_extensiones(
        cargadas
            .extensiones
            .iter()
            .flat_map(|e| e.temas.iter().copied())
            .collect(),
    );
    *CARGADAS.write().unwrap_or_else(PoisonError::into_inner) = Some(cargadas.clone());
    cargadas
}

/// Lee `base` sin registrar nada.
pub fn cargar_de(base: &Path, modo_seguro: bool) -> Cargadas {
    if !modo_seguro {
        instalar::limpiar_restos(base);
    }
    let desactivadas = instalar::desactivadas_en(base);
    let extensiones: Vec<Instalada> = instalar::ids_en(base)
        .into_iter()
        .take(instalar::MAX_INSTALADAS)
        .map(|id| {
            let dir = base.join(&id);
            let apagada = desactivadas.contains(&id);
            if modo_seguro {
                solo_manifiesto(&dir, &id, apagada)
            } else {
                leer_instalada(&dir, &id, apagada)
            }
        })
        .collect();
    let activas = extensiones.iter().filter(|e| e.estado.activa()).count();
    if !extensiones.is_empty() {
        tracing::info!(
            "extensions: {} installed, {activas} enabled{}",
            extensiones.len(),
            if modo_seguro { " (safe mode: none loaded)" } else { "" }
        );
    }
    for e in &extensiones {
        match &e.estado {
            Estado::Incompatible(i) => tracing::warn!("extensions: {} is incompatible: {i}", e.id),
            Estado::Danada(p) => tracing::warn!("extensions: {} is damaged: {p}", e.id),
            _ => {}
        }
    }
    Cargadas { extensiones, modo_seguro }
}

fn vacia(dir: &Path, id: &str, estado: Estado) -> Instalada {
    Instalada {
        id: id.to_owned(),
        carpeta: dir.to_path_buf(),
        manifiesto: None,
        textos: Textos::default(),
        estado,
        temas: Vec::new(),
        fondos: Vec::new(),
        cuantos_temas: 0,
        cuantos_fondos: 0,
        icono: None,
        codigo: None,
    }
}

/// Un `.toml` de la extensión: tamaño y CRC como en el registro.
fn leer_toml(dir: &Path, a: &instalar::ArchivoInstalado) -> Result<String, Problema> {
    let modificada = || Problema::Modificada(a.ruta.clone());
    if a.tamano > MAX_TOML {
        return Err(modificada());
    }
    let bytes = fs::read(dir.join(&a.ruta)).map_err(|_| modificada())?;
    if bytes.len() as u64 != a.tamano || crc32fast::hash(&bytes) != a.crc {
        return Err(modificada());
    }
    String::from_utf8(bytes).map_err(|_| modificada())
}

/// Lo que hay en la carpeta (rutas con `/` y tamaño), sin seguir enlaces. Un enlace, algo más
/// hondo de lo que puede traer un paquete o demasiadas entradas: cambió.
fn en_disco(dir: &Path) -> Result<Vec<(String, u64)>, Problema> {
    let mut lista = Vec::new();
    let mut pendientes = vec![(dir.to_path_buf(), String::new(), 0)];
    while let Some((carpeta, prefijo, hondo)) = pendientes.pop() {
        let leer = fs::read_dir(&carpeta).map_err(|_| Problema::Modificada(prefijo.clone()))?;
        for e in leer {
            let e = e.map_err(|_| Problema::Modificada(prefijo.clone()))?;
            let nombre = e.file_name().to_string_lossy().into_owned();
            let ruta = format!("{prefijo}{nombre}");
            let tipo = e.file_type().map_err(|_| Problema::Modificada(ruta.clone()))?;
            if tipo.is_dir() && hondo == 0 {
                pendientes.push((e.path(), format!("{ruta}/"), 1));
            } else if tipo.is_file() {
                let largo = e.metadata().map_err(|_| Problema::Modificada(ruta.clone()))?.len();
                lista.push((ruta, largo));
            } else {
                return Err(Problema::Modificada(ruta));
            }
            if lista.len() > MAX_ARCHIVOS + 1 {
                return Err(Problema::DemasiadosArchivos);
            }
        }
    }
    Ok(lista)
}

/// El registro y el manifiesto, comprobados entre sí y contra lo que hay en el disco.
pub(crate) fn comprobar(dir: &Path, id: &str) -> Result<(Registro, Manifiesto), Problema> {
    let registro = Registro::leer(dir)?;
    if registro.id != id {
        return Err(Problema::SinRegistro);
    }
    // Lo que hay tiene que ser justo lo que se instaló.
    let mut hay = en_disco(dir)?;
    hay.retain(|(r, _)| r != REGISTRO);
    for (ruta, largo) in &hay {
        match registro.archivos.iter().find(|a| &a.ruta == ruta) {
            Some(a) if a.tamano == *largo => {}
            _ => return Err(Problema::Modificada(ruta.clone())),
        }
    }
    if let Some(falta) = registro
        .archivos
        .iter()
        .find(|a| !hay.iter().any(|(r, _)| r == &a.ruta))
    {
        return Err(Problema::Modificada(falta.ruta.clone()));
    }
    let a = registro
        .archivos
        .iter()
        .find(|a| a.ruta == marca::MANIFIESTO)
        .ok_or(Problema::SinManifiesto)?;
    let m = manifiesto::leer(&leer_toml(dir, a)?).map_err(Problema::Manifiesto)?;
    if m.id != id || m.version.to_string() != registro.version {
        return Err(Problema::SinRegistro);
    }
    Ok((registro, m))
}

/// La extensión con lo que dicen su registro y su manifiesto, todavía sin su contenido.
fn con_manifiesto(dir: &Path, id: &str, registro: &Registro, m: Manifiesto, estado: Estado) -> Instalada {
    Instalada {
        cuantos_fondos: m.fondos.len(),
        cuantos_temas: registro
            .archivos
            .iter()
            .filter(|a| a.ruta.starts_with("temas/") && a.ruta.ends_with(".toml"))
            .count(),
        icono: registro
            .archivos
            .iter()
            .any(|a| a.ruta == "icono.png")
            .then(|| dir.join("icono.png")),
        codigo: registro
            .archivos
            .iter()
            .find(|a| a.ruta == codigo::ARCHIVO)
            .map(|a| CodigoInstalado { ruta: dir.join(&a.ruta), tamano: a.tamano, crc: a.crc }),
        manifiesto: Some(m),
        ..vacia(dir, id, estado)
    }
}

/// En modo seguro: el registro y el manifiesto, nada más.
fn solo_manifiesto(dir: &Path, id: &str, apagada: bool) -> Instalada {
    match comprobar(dir, id) {
        Ok((registro, m)) => {
            let estado = match m.incompatible() {
                Some(i) => Estado::Incompatible(i),
                None if apagada => Estado::Desactivada,
                // Activa, pero sin cargar: la lista lo dice con el aviso del modo seguro.
                None => Estado::Activa,
            };
            con_manifiesto(dir, id, &registro, m, estado)
        }
        Err(p) => vacia(dir, id, Estado::Danada(p)),
    }
}

/// Lee la extensión instalada en `dir` (con la carpeta `id`) y, si está activa, deja listos sus
/// temas y fondos (sin registrarlos). Nunca falla: lo que no cuadra queda en el estado.
pub fn leer_instalada(dir: &Path, id: &str, apagada: bool) -> Instalada {
    let (registro, m) = match comprobar(dir, id) {
        Ok(r) => r,
        Err(p) => return vacia(dir, id, Estado::Danada(p)),
    };
    if let Some(i) = m.incompatible() {
        return con_manifiesto(dir, id, &registro, m, Estado::Incompatible(i));
    }
    // Nunca más de lo que se aceptó al instalar.
    if let Some(c) = m.capacidades.iter().find(|c| !registro.capacidades.contains(c)) {
        tracing::warn!("extensions: {id} asks for `{}`, which was not accepted", c.id());
        return con_manifiesto(dir, id, &registro, m, Estado::Danada(Problema::SinRegistro));
    }
    // El código está si y solo si el manifiesto lo dice.
    let trae_codigo = registro.archivos.iter().any(|a| a.ruta == codigo::ARCHIVO);
    if trae_codigo != m.con_codigo() {
        let p = if trae_codigo { Problema::CodigoSinMundo } else { Problema::FaltaCodigo };
        return con_manifiesto(dir, id, &registro, m, Estado::Danada(p));
    }
    match contenido(dir, id, &registro, &m, !apagada) {
        Ok((temas, fondos, textos)) => {
            let estado = if apagada { Estado::Desactivada } else { Estado::Activa };
            Instalada { temas, fondos, textos, ..con_manifiesto(dir, id, &registro, m, estado) }
        }
        Err(p) => con_manifiesto(dir, id, &registro, m, Estado::Danada(p)),
    }
}

type Contenido = (Vec<&'static Tema>, Vec<FondoDeExtension>, Textos);

/// Sus traducciones y, con `cargar`, sus temas y fondos ya comprobados.
fn contenido(
    dir: &Path,
    id: &str,
    registro: &Registro,
    m: &Manifiesto,
    cargar: bool,
) -> Result<Contenido, Problema> {
    let mut textos = Textos::default();
    let mut leidos = Vec::new();
    for a in &registro.archivos {
        let Some((carpeta, nombre)) = a.ruta.split_once('/') else {
            continue;
        };
        match (carpeta, nombre.rsplit_once('.').map(|(_, e)| e)) {
            ("temas", Some("toml")) if !cargar => {}
            ("temas", Some("toml")) if m.pide(Capacidad::Temas) => {
                let leido = comunidad::leer(&leer_toml(dir, a)?).map_err(|problema| {
                    Problema::Tema { archivo: a.ruta.clone(), problema }
                })?;
                leidos.push((a.ruta.clone(), leido));
            }
            ("temas", Some("toml")) => return Err(Problema::SinDeclarar(Capacidad::Temas)),
            ("locales", Some("toml")) => {
                let codigo = nombre.trim_end_matches(".toml");
                let error = |problema| Problema::Idioma { archivo: a.ruta.clone(), problema };
                if !textos::codigo_valido(codigo) {
                    return Err(error(textos::ErrorTextos::Codigo(codigo.to_owned())));
                }
                textos
                    .idiomas
                    .insert(codigo.to_owned(), textos::leer(&leer_toml(dir, a)?).map_err(error)?);
            }
            _ => {}
        }
    }
    if leidos.len() > paquete::MAX_TEMAS {
        return Err(Problema::DemasiadosTemas);
    }
    let mut temas = Vec::with_capacity(leidos.len());
    for (archivo, leido) in leidos {
        let fondo = match leido.fondo.as_deref() {
            None => None,
            Some(f) => Some(
                comunidad::comprobar_fondo(&dir.join("temas"), f)
                    .map_err(|problema| Problema::FondoDeTema { archivo: archivo.clone(), problema })?,
            ),
        };
        let autor = m.autor.as_str();
        temas.push(leido.fijar_de_extension(id, autor, dir.join(&archivo), fondo));
    }
    if !m.fondos.is_empty() && !m.pide(Capacidad::Fondos) {
        return Err(Problema::SinDeclarar(Capacidad::Fondos));
    }
    if !cargar {
        return Ok((temas, Vec::new(), textos));
    }
    let mut fondos = Vec::with_capacity(m.fondos.len());
    for f in &m.fondos {
        let nombre = f.archivo.trim_start_matches("fondos/");
        let ruta = comunidad::comprobar_fondo(&dir.join("fondos"), nombre)
            .map_err(|problema| Problema::Fondo { id: f.id.clone(), problema })?;
        fondos.push(FondoDeExtension {
            id: format!("{id}:{}", f.id),
            id_local: f.id.clone(),
            extension: id.to_owned(),
            nombre: f.nombre.clone(),
            ruta,
            opacidad: f.opacidad,
        });
    }
    Ok((temas, fondos, textos))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instalar::{fijar_activa_en, instalar_en, Origen};
    use crate::paquete::analizar_bytes;
    use crate::paquete::pruebas::*;

    fn carpeta_temporal(nombre: &str) -> PathBuf {
        let c = std::env::temp_dir().join(format!(
            "axolot-reg-{}-{nombre}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&c).unwrap();
        c
    }

    fn instalada(nombre: &str) -> (PathBuf, PathBuf) {
        let base = carpeta_temporal(nombre);
        let p = analizar_bytes(&zip_de(&archivos())).unwrap();
        let dir = instalar_en(&base, &p, Origen::Archivo).unwrap();
        (base, dir)
    }

    #[test]
    fn carga_la_activa() {
        let (base, _) = instalada("activa");
        let c = cargar_de(&base, false);
        assert_eq!(c.extensiones.len(), 1);
        let e = &c.extensiones[0];
        assert!(e.estado.activa(), "{:?}", e.estado);
        assert_eq!(e.temas.len(), 1);
        assert_eq!(e.temas[0].id, "prueba:noche");
        let com = e.temas[0].comunidad.as_ref().unwrap();
        assert_eq!((com.autor, com.extension), ("Alguien", Some("prueba")));
        assert!(com.fondo.is_some());
        assert_eq!(e.fondos.len(), 1);
        assert_eq!(e.fondos[0].id, "prueba:cielo");
        assert_eq!(e.nombre("de"), "Test");
        assert_eq!(e.nombre_tema("noche", "es-419"), Some("Night"));
        assert_eq!(c.de_tema("prueba:noche").map(|(e, l)| (e.id.as_str(), l)), Some(("prueba", "noche")));
        assert_eq!(c.fondos().count(), 1);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn desactivada_y_modo_seguro() {
        let (base, _) = instalada("apagada");
        fijar_activa_en(&base, "prueba", false).unwrap();
        let c = cargar_de(&base, false);
        let e = &c.extensiones[0];
        assert!(matches!(e.estado, Estado::Desactivada));
        assert!(e.temas.is_empty() && e.fondos.is_empty());
        assert_eq!((e.cuantos_temas, e.cuantos_fondos), (1, 1));
        assert_eq!(e.nombre("en"), "Test");
        fijar_activa_en(&base, "prueba", true).unwrap();
        // Modo seguro: se lista, pero no se carga nada.
        let c = cargar_de(&base, true);
        assert!(c.modo_seguro);
        let e = &c.extensiones[0];
        assert!(e.temas.is_empty() && e.fondos.is_empty());
        assert_eq!((e.cuantos_temas, e.cuantos_fondos), (1, 1));
        assert_eq!(e.nombre("en"), "Prueba");
        fs::remove_dir_all(&base).unwrap();
    }

    /// Cambiar, agregar o quitar un archivo después de instalar la deja dañada.
    #[test]
    fn lo_que_cambia_despues_queda_danado() {
        let danada = |base: &Path| {
            let c = cargar_de(base, false);
            match &c.extensiones[0].estado {
                Estado::Danada(p) => p.to_string(),
                otro => panic!("debía estar dañada: {otro:?}"),
            }
        };
        // Un tema cambiado (mismo tamaño, otro CRC).
        let (base, dir) = instalada("cambiado");
        let tema = fs::read_to_string(dir.join("temas/noche.toml")).unwrap();
        fs::write(dir.join("temas/noche.toml"), tema.replace("#FF4F9A", "#FF4F9B")).unwrap();
        assert!(danada(&base).contains("temas/noche.toml"));
        fs::remove_dir_all(&base).unwrap();
        // Un ejecutable agregado.
        let (base, dir) = instalada("agregado");
        fs::write(dir.join("fondos/malo.exe"), b"MZ").unwrap();
        assert!(danada(&base).contains("fondos/malo.exe"));
        fs::remove_dir_all(&base).unwrap();
        // Un fondo que falta.
        let (base, dir) = instalada("falta");
        fs::remove_file(dir.join("fondos/cielo.png")).unwrap();
        assert!(danada(&base).contains("fondos/cielo.png"));
        fs::remove_dir_all(&base).unwrap();
        // Sin registro (copiada a mano en la carpeta).
        let (base, dir) = instalada("sin-registro");
        fs::remove_file(dir.join(REGISTRO)).unwrap();
        assert!(matches!(
            cargar_de(&base, false).extensiones[0].estado,
            Estado::Danada(Problema::SinRegistro)
        ));
        fs::remove_dir_all(&base).unwrap();
        // El manifiesto pide algo que no se aceptó al instalar.
        let (base, dir) = instalada("escala");
        let reg = fs::read_to_string(dir.join(REGISTRO)).unwrap();
        fs::write(dir.join(REGISTRO), reg.replace("capacidades = [\"temas\", \"fondos\"]", "capacidades = [\"temas\"]")).unwrap();
        assert!(matches!(
            cargar_de(&base, false).extensiones[0].estado,
            Estado::Danada(Problema::SinRegistro)
        ));
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn ignora_lo_que_no_es_una_extension() {
        let (base, _) = instalada("otras");
        fs::write(base.join("suelto.txt"), b"x").unwrap();
        fs::create_dir(base.join("No Valida")).unwrap();
        fs::create_dir(base.join("otra")).unwrap();
        let c = cargar_de(&base, false);
        let ids: Vec<_> = c.extensiones.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["otra", "prueba"]);
        assert!(matches!(c.extensiones[0].estado, Estado::Danada(Problema::SinRegistro)));
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn instalada_con_codigo() {
        let base = carpeta_temporal("codigo");
        let wasm = crate::codigo::pruebas::vacio();
        let p = analizar_bytes(&con_codigo("1.0.0", "\"eventos.sesion\"", &wasm)).unwrap();
        let dir = instalar_en(&base, &p, Origen::Archivo).unwrap();
        let c = cargar_de(&base, false);
        let e = &c.extensiones[0];
        assert!(e.estado.activa(), "{:?}", e.estado);
        let codigo = e.codigo.clone().unwrap();
        assert_eq!(leer_codigo(&codigo).unwrap(), wasm);
        assert_eq!(c.con_codigo().count(), 1);
        // En modo seguro se lista, pero no hay código que correr.
        let seguro = cargar_de(&base, true);
        assert!(seguro.extensiones[0].codigo.is_some());
        assert_eq!(seguro.con_codigo().count(), 0);
        // Apagada: tampoco.
        fijar_activa_en(&base, "codigo", false).unwrap();
        assert_eq!(cargar_de(&base, false).con_codigo().count(), 0);
        fijar_activa_en(&base, "codigo", true).unwrap();
        // El mismo tamaño con otro contenido: no se lee.
        let mut cambiado = wasm.clone();
        let ultimo = cambiado.len() - 1;
        cambiado[ultimo] ^= 0xff;
        fs::write(dir.join("extension.wasm"), &cambiado).unwrap();
        assert!(matches!(leer_codigo(&codigo), Err(Problema::Modificada(_))));
        // Sin el código, dañada.
        fs::remove_file(dir.join("extension.wasm")).unwrap();
        assert!(matches!(cargar_de(&base, false).extensiones[0].estado, Estado::Danada(_)));
        fs::remove_dir_all(&base).unwrap();
    }
}
