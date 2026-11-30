//! Lo que lleva la marca: si Axolot cambia de nombre, solo cambia este archivo (y los textos de
//! la guía). Nada más del formato de las extensiones dice «Axolot».

/// Extensión de los paquetes, sin el punto (`mi-tema.axolot-ext`).
pub const EXTENSION_ARCHIVO: &str = "axolot-ext";

/// Nombre del formato para el selector de archivos y los avisos.
pub const NOMBRE_FORMATO: &str = "Axolot extension";

/// Carpeta de las extensiones instaladas, dentro de la carpeta de datos.
pub const CARPETA: &str = "extensiones";

/// El manifiesto, en la raíz del paquete.
pub const MANIFIESTO: &str = "extension.toml";

/// Opciones de la línea de comandos que arrancan sin extensiones (modo seguro).
pub const OPCIONES_MODO_SEGURO: [&str; 2] = ["--sin-extensiones", "--no-extensions"];

/// El paquete del mundo WIT de las extensiones con código, sin la versión. Tiene que ser el
/// mismo que dice `crates/extension-sdk/wit/extension.wit` (una prueba lo comprueba).
pub const PAQUETE_WIT: &str = "axolot:extension";
