//! El ejemplo de `docs/extensiones/ejemplo` (el de la guía) se empaqueta, pasa todas las
//! comprobaciones, se instala en una carpeta temporal y queda cargado: su tema y su fondo.

use std::path::{Path, PathBuf};

use chiaki_extensiones::{instalar, paquete, registro, Capacidad, Estado, Origen};

fn ejemplo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/extensiones/ejemplo")
}

fn carpeta_temporal(nombre: &str) -> PathBuf {
    let c = std::env::temp_dir().join(format!("axolot-ejemplo-{}-{nombre}", std::process::id()));
    let _ = std::fs::remove_dir_all(&c);
    std::fs::create_dir_all(&c).unwrap();
    c
}

#[test]
fn el_ejemplo_se_instala_y_carga() {
    let bytes = paquete::empaquetar(&ejemplo()).unwrap();
    let p = paquete::analizar_bytes(&bytes).unwrap();
    assert_eq!(p.manifiesto.id, "ejemplo-lago");
    assert_eq!(p.manifiesto.capacidades, [Capacidad::Temas, Capacidad::Fondos]);
    assert_eq!(p.temas.len(), 1);
    assert_eq!(p.idiomas(), ["en", "es-419"]);
    assert!(p.manifiesto.incompatible().is_none());

    let base = carpeta_temporal("instalar");
    instalar::instalar_en(&base, &p, Origen::Archivo).unwrap();
    let c = registro::cargar_de(&base, false);
    let e = c.buscar("ejemplo-lago").expect("instalada");
    assert!(matches!(e.estado, Estado::Activa), "{:?}", e.estado);
    assert_eq!(e.temas.len(), 1);
    assert_eq!(e.temas[0].id, "ejemplo-lago:lago");
    assert!(e.temas[0].comunidad.as_ref().unwrap().fondo.is_some());
    assert_eq!(e.fondos.len(), 1);
    assert_eq!(e.fondos[0].id, "ejemplo-lago:noche");
    assert_eq!(e.nombre("en"), "Sunrise lake");
    assert_eq!(e.nombre("es-MX"), "Lago al amanecer");
    assert_eq!(e.nombre_fondo(&e.fondos[0], "de"), "Lake at night");

    instalar::desinstalar_en(&base, "ejemplo-lago").unwrap();
    assert!(registro::cargar_de(&base, false).extensiones.is_empty());
    std::fs::remove_dir_all(&base).unwrap();
}

/// El mismo ejemplo con un archivo que intenta salir de la carpeta (zip-slip): se rechaza entero
/// y no se escribe nada, ni dentro ni fuera.
#[test]
fn el_ejemplo_con_zip_slip_no_se_instala() {
    use chiaki_extensiones::zip::escribir::Escritor;
    let base = carpeta_temporal("slip");
    let datos = base.join("datos");
    let extensiones = datos.join("extensiones");
    std::fs::create_dir_all(&extensiones).unwrap();
    std::fs::write(datos.join("settings.ini"), "no tocar").unwrap();

    let correcto = paquete::empaquetar(&ejemplo()).unwrap();
    let zip = chiaki_extensiones::zip::Zip::abrir(&correcto, 100).unwrap();
    let mut z = Escritor::new();
    for e in zip.entradas() {
        z.agregar(&e.nombre, &zip.leer(e, 1 << 24).unwrap());
    }
    z.agregar("../settings.ini", b"pisado");
    let malo = z.terminar();
    assert!(matches!(
        paquete::analizar_bytes(&malo),
        Err(chiaki_extensiones::Problema::RutaInsegura(r)) if r == "../settings.ini"
    ));
    assert_eq!(std::fs::read_to_string(datos.join("settings.ini")).unwrap(), "no tocar");
    assert!(std::fs::read_dir(&extensiones).unwrap().next().is_none());
    std::fs::remove_dir_all(&base).unwrap();
}
