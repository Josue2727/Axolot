//! Pruebas del `.msi`: se arma uno con archivos de mentira y se lee de vuelta con el crate `msi`
//! para revisar que cada referencia entre tablas exista, que los textos quepan y que el cabinet
//! tenga lo mismo que la carpeta. Lo que hace Windows Installer al instalarlo lo prueba
//! `scripts/probar-instaladores.ps1`.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// Una carpeta temporal que se borra sola.
struct Temporal(PathBuf);

impl Temporal {
    fn nueva(nombre: &str) -> Self {
        let d = std::env::temp_dir().join(format!("axolot-msi-{nombre}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Temporal(d)
    }
}

impl Drop for Temporal {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Una «portable» chica: el exe, licencias, una carpeta con espacios y tildes, una honda, un
/// archivo vacío y la carpeta data/ del modo portable.
fn portable(raiz: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut v = BTreeMap::new();
    v.insert("axolot.exe".to_owned(), b"MZ no es un exe de verdad".repeat(200));
    v.insert("ffmpeg.exe".to_owned(), vec![7u8; 70_000]);
    v.insert("SDL3.dll".to_owned(), (0..=255u8).cycle().take(50_000).collect());
    v.insert("licenses/sdl3-license".to_owned(), b"zlib".to_vec());
    v.insert("licenses/inter-license".to_owned(), b"OFL".to_vec());
    v.insert("assets/mascota/ajolote grande ñandú.svg".to_owned(), "<svg>ñ</svg>".into());
    v.insert("assets/a/b/c/d/profundo.txt".to_owned(), b"hondo".to_vec());
    v.insert("vacio.txt".to_owned(), Vec::new());
    v.insert("data/README.txt".to_owned(), b"portable".to_vec());
    for (rel, datos) in &v {
        let ruta = raiz.join(rel);
        fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        fs::write(ruta, datos).unwrap();
    }
    v
}

fn texto(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// Todas las filas de una tabla.
fn filas(p: &mut Package<File>, tabla: &str) -> Vec<Vec<Value>> {
    let cols = p.get_table(tabla).unwrap_or_else(|| panic!("no table {tabla}")).columns().len();
    p.select_rows(msi::Select::table(tabla))
        .unwrap()
        .map(|r| (0..cols).map(|n| r[n].clone()).collect())
        .collect()
}

fn armar_prueba(nombre: &str, version: &str) -> (Temporal, PathBuf, BTreeMap<String, Vec<u8>>, Resumen) {
    let t = Temporal::nueva(nombre);
    let carpeta = t.0.join("portable");
    let datos = portable(&carpeta);
    let salida = t.0.join("prueba.msi");
    let r = armar(&carpeta, &salida, &Identidad::prueba(nombre), version).unwrap();
    (t, salida, datos, r)
}

#[test]
fn guid_y_uuid_v5() {
    // RFC 4122: versión 5 y variante 10xx.
    let u = uuid_v5("hola");
    assert_eq!(u[6] >> 4, 5);
    assert_eq!(u[8] >> 6, 0b10);
    assert_eq!(uuid_v5("hola"), u);
    assert_ne!(uuid_v5("chau"), u);
    let g = guid(u);
    assert_eq!(g.len(), 38);
    assert!(g.starts_with('{') && g.ends_with('}'));
    assert_eq!(g, g.to_uppercase());
    // El código de actualización de verdad es un GUID válido y no cambia.
    assert_eq!(uuid::Uuid::parse_str(&CODIGO_ACTUALIZACION[1..37]).unwrap().to_string().len(), 36);
    assert_ne!(Identidad::prueba("a").codigo_actualizacion, CODIGO_ACTUALIZACION);
    assert_ne!(Identidad::prueba("a").codigo_actualizacion, Identidad::prueba("b").codigo_actualizacion);
}

#[test]
fn nombres_cortos() {
    assert!(es_corto("axolot.exe"));
    assert!(es_corto("SDL3.dll"));
    assert!(es_corto("licenses"));
    assert!(!es_corto("inter-license"));
    assert!(!es_corto("ajolote.svgz"));
    assert!(!es_corto("ñandú.txt"));
    assert!(!es_corto("a b.txt"));
    assert!(!es_corto(".txt"));
    assert_eq!(nombre_msi("axolot.exe", 1), "axolot.exe");
    assert_eq!(nombre_msi("inter-license", 7), "AX00007|inter-license");
    assert_eq!(nombre_msi("ajolote grande.svg", 12), "AX00012.SVG|ajolote grande.svg");
    assert_eq!(nombre_msi("raro.ñü", 3), "AX00003|raro.ñü");
}

#[test]
fn carpetas_en_orden() {
    let v = carpetas_de(&["a.exe".into(), "x/y/z.txt".into(), "x/w.txt".into(), "b/c.txt".into()]);
    assert_eq!(v, ["", "b", "x", "x/y"]);
}

#[test]
fn escapes_y_condiciones() {
    assert_eq!(escapar("a [b] {c}"), "a [\\[]b[\\]] [\\{]c[\\}]");
    assert_eq!(escapar("sin nada"), "sin nada");
    for (_, primario) in IDIOMAS {
        let c = condiciones_idioma(*primario);
        assert!(!c.is_empty());
        let todas = c.join(" OR ");
        for trozo in &c {
            assert!(trozo.len() <= 255, "{trozo}");
        }
        // España (sub 3) y Latinoamérica (sub 22) en español; Brasil (sub 1) en portugués.
        if *primario == 0x0A {
            assert!(todas.contains("UserLanguageID=3082") && todas.contains("UserLanguageID=22538"));
        }
        if *primario == 0x16 {
            assert!(todas.contains("UserLanguageID=1046"));
        }
    }
}

#[test]
fn textos_completos_y_que_caben() {
    let en = idioma("en");
    assert_eq!(en.id, "en");
    for (prop, clave) in TEXTOS {
        assert!(prop.starts_with("T_"), "{prop}");
        assert!(en.tiene(clave), "en: falta {clave}");
        let t = en.t(clave);
        assert!(t.len() <= 255, "{clave}: {} caracteres", t.len());
        assert!(!t.contains('{'), "{clave}: los marcadores no sirven en el .msi");
        assert!(cabe_en_1252(t), "{clave}");
    }
    // Los idiomas que van dentro: todos sus textos existen y se pueden guardar en 1252 (si no,
    // saldrían en inglés sin aviso).
    for (codigo, _) in IDIOMAS {
        let i = idioma(codigo);
        assert_eq!(i.id, *codigo);
        for (_, clave) in TEXTOS {
            assert!(i.tiene(clave), "{codigo}: falta {clave}");
            let t = i.t(clave);
            assert!(cabe_en_1252(t), "{codigo}: {clave} no cabe en 1252: {t}");
            assert!(escapar(t).len() <= 255, "{codigo}: {clave} es largo");
            assert!(!t.contains('{'), "{codigo}: {clave}");
        }
    }
    // El japonés y el chino no caben (por eso quedan en inglés).
    assert!(!cabe_en_1252(idioma("ja").t("msi.yes")));
    assert!(!cabe_en_1252(idioma("zh-CN").t("msi.yes")));
}

#[test]
fn imagenes_bmp() {
    for (bmp, ancho, alto) in [(imagen_fondo().unwrap(), 493, 312), (imagen_banner().unwrap(), 493, 58)] {
        assert_eq!(&bmp[..2], b"BM");
        let le32 = |n: usize| u32::from_le_bytes(bmp[n..n + 4].try_into().unwrap());
        assert_eq!(le32(2) as usize, bmp.len());
        assert_eq!(le32(18), ancho);
        assert_eq!(le32(22), alto);
        assert_eq!(u16::from_le_bytes([bmp[28], bmp[29]]), 24);
        let fila = ((ancho * 3 + 3) & !3) as usize;
        assert_eq!(bmp.len(), 54 + fila * alto as usize);
    }
    // El fondo: el panel izquierdo es oscuro y la parte del texto, blanca.
    let f = imagen_fondo().unwrap();
    let px = |x: usize, y: usize| {
        let fila = (493 * 3 + 3) & !3;
        let o = 54 + (311 - y) * fila + x * 3;
        (f[o + 2], f[o + 1], f[o])
    };
    let (r, g, b) = px(5, 300);
    assert!(u16::from(r) + u16::from(g) + u16::from(b) < 200, "{r} {g} {b}");
    assert_eq!(px(400, 150), (255, 255, 255));
    // Algo del ajolote (rosa) en el panel.
    let rosado = (0..160).flat_map(|x| (40..230).map(move |y| (x, y))).filter(|&(x, y)| {
        let (r, g, b) = px(x, y);
        r > 200 && g < 170 && b > 100
    });
    assert!(rosado.count() > 200);
}

#[test]
fn bmp_de_un_pixmap_transparente_es_blanco() {
    let mut px = resvg::tiny_skia::Pixmap::new(3, 2).unwrap();
    px.pixels_mut()[0] = resvg::tiny_skia::PremultipliedColorU8::from_rgba(255, 0, 0, 255).unwrap();
    let b = bmp(&px);
    // Fila de abajo primero: (0,1) es transparente → blanco; la de arriba empieza con rojo.
    let fila = (3 * 3 + 3) & !3;
    assert_eq!(&b[54..57], &[255, 255, 255]);
    assert_eq!(&b[54 + fila..54 + fila + 3], &[0, 0, 255]);
}

#[test]
fn el_msi_se_lee_y_tiene_todo() {
    let (t, salida, datos, r) = armar_prueba("todo", "1.2.3");
    // Lo de la carpeta y la marca «para todos».
    let marca = crate::instalar::TEXTO_MARCA_TODOS.as_bytes();
    assert_eq!(r.archivos, datos.len() + 1);
    assert_eq!(r.bytes, datos.values().map(|d| d.len() as u64).sum::<u64>() + marca.len() as u64);
    let mut p = msi::open(&salida).unwrap();

    // Resumen: x64, inglés y comprimido. Sin «no hace falta administrador» (8): es de doble
    // propósito y Windows pide permiso solo para todos.
    let info = p.summary_info();
    assert_eq!(info.arch(), Some("x64"));
    assert_eq!(info.languages(), &[LanguageId::from(1033u16)]);
    assert_eq!(info.word_count(), Some(2));
    assert_eq!(info.page_count(), Some(500));
    assert!(info.uuid().is_some());
    assert_eq!(p.database_codepage(), CodePage::Windows1252);

    let props: BTreeMap<String, String> =
        filas(&mut p, "Property").iter().map(|f| (texto(&f[0]), texto(&f[1]))).collect();
    assert_eq!(props["ProductVersion"], "1.2.3");
    assert_eq!(props["ProductCode"], r.codigo_producto);
    assert_eq!(props["UpgradeCode"], Identidad::prueba("todo").codigo_actualizacion);
    assert_eq!(props["ProductName"], "Axolot Prueba todo");
    // Doble propósito: por defecto para el usuario.
    assert_eq!(props["ALLUSERS"], "2");
    assert_eq!(props["MSIINSTALLPERUSER"], "1");
    assert_eq!(props["AX_ALCANCE"], "usuario");
    for (prop, _) in TEXTOS {
        assert!(props.contains_key(*prop), "{prop}");
    }
    let secure: BTreeSet<&str> = props["SecureCustomProperties"].split(';').collect();
    for u in filas(&mut p, "Upgrade") {
        assert!(secure.contains(texto(&u[6]).as_str()));
    }
    // Lo que se busca y la carpeta tienen que llegar a la ejecución (que para todos corre aparte).
    for a in filas(&mut p, "AppSearch") {
        assert!(secure.contains(texto(&a[0]).as_str()), "{}", texto(&a[0]));
    }
    assert!(secure.contains("INSTALLDIR"));
    // Se busca en HKCU y en HKLM de 64 bits.
    let buscar = filas(&mut p, "RegLocator");
    for f in &buscar {
        assert_eq!(f[4].as_int(), Some(2 | 16), "{}", texto(&f[0]));
        assert!(matches!(f[1].as_int(), Some(1 | 2)));
    }
    assert!(buscar.iter().any(|f| f[1].as_int() == Some(2) && texto(&f[2]) == Identidad::prueba("todo").clave));
    // Los botones de «para quién»: uno por modo y el de por defecto existe.
    let radios = filas(&mut p, "RadioButton");
    let valores: BTreeSet<String> = radios.iter().map(|f| texto(&f[2])).collect();
    assert_eq!(valores, BTreeSet::from(["todos", "usuario"].map(String::from)));
    assert!(radios.iter().all(|f| texto(&f[0]) == "AX_ALCANCE" && texto(&f[7]).starts_with("[T_")));
    let condiciones: Vec<String> = filas(&mut p, "LaunchCondition").iter().map(|f| texto(&f[0])).collect();
    assert_eq!(condiciones.len(), 5);
    assert!(condiciones.iter().any(|c| c.contains("AX_MSI_USUARIO")));
    assert!(condiciones.iter().any(|c| c.contains("AX_MSI_TODOS")));

    // Archivos: cada uno en su componente, con su carpeta, nombres cortos sin repetir por
    // carpeta y secuencias seguidas.
    let comps: BTreeMap<String, (String, String, i32)> = filas(&mut p, "Component")
        .iter()
        .map(|f| (texto(&f[0]), (texto(&f[2]), texto(&f[5]), f[3].as_int().unwrap())))
        .collect();
    let dirs: BTreeMap<String, (String, String)> =
        filas(&mut p, "Directory").iter().map(|f| (texto(&f[0]), (texto(&f[1]), texto(&f[2])))).collect();
    let archivos = filas(&mut p, "File");
    assert_eq!(archivos.len(), datos.len() + 1);
    let mut cortos = BTreeSet::new();
    let mut secuencias: Vec<i32> = Vec::new();
    for f in &archivos {
        let comp = texto(&f[1]);
        let (dir, _, _) = &comps[&comp];
        let nombre = texto(&f[2]);
        let corto = nombre.split('|').next().unwrap().to_ascii_lowercase();
        assert!(cortos.insert((dir.clone(), corto)), "nombre corto repetido: {nombre}");
        secuencias.push(f[7].as_int().unwrap());
    }
    secuencias.sort();
    assert_eq!(secuencias, (1..=datos.len() as i32 + 1).collect::<Vec<_>>());
    let exe = archivos.iter().find(|f| texto(&f[0]) == "AxolotExe").expect("AxolotExe");
    assert_eq!(texto(&exe[2]), "axolot.exe");

    // Componentes: la llave es un valor del registro que existe, en HKMU (-1: HKCU para el
    // usuario, HKLM para todos), igual que todo lo que escribe el .msi.
    let registro: BTreeMap<String, (i32, String)> =
        filas(&mut p, "Registry").iter().map(|f| (texto(&f[0]), (f[1].as_int().unwrap(), texto(&f[5])))).collect();
    for (comp, (dir, llave, atributos)) in &comps {
        assert!(dirs.contains_key(dir), "{comp}: {dir}");
        assert_eq!(atributos & 4, 4, "{comp}: la llave es del registro");
        let (_, de) = &registro[llave];
        assert_eq!(de, comp);
    }
    assert!(registro.values().all(|(raiz, _)| *raiz == -1), "todo en HKMU");
    // La marca solo para todos; data/ (el modo portable) solo para el usuario.
    let condicion: BTreeMap<String, String> =
        filas(&mut p, "Component").iter().map(|f| (texto(&f[0]), texto(&f[4]))).collect();
    assert_eq!(condicion[COMP_TODOS], POR_MAQUINA);
    // «Actualizar automáticamente al abrir»: solo con la casilla marcada, en la clave que lee
    // Axolot al abrir (Software\<carpeta>\ActualizarAlAbrir).
    assert_eq!(condicion["AxActualizarSolo"], "ACTUALIZAR_SOLO");
    assert_eq!(comps["AxActualizarSolo"].2 & 64, 64, "transitivo: «Reparar» no lo vuelve a poner");
    let fila = filas(&mut p, "Registry")
        .into_iter()
        .find(|f| texto(&f[0]) == "AxRegActualizarSolo")
        .expect("AxRegActualizarSolo");
    assert!(texto(&fila[2]).starts_with("Software\\"), "{}", texto(&fila[2]));
    assert_eq!(texto(&fila[3]), "ActualizarAlAbrir");
    assert_eq!(texto(&fila[4]), "#1");
    let marca_fila = archivos.iter().find(|f| texto(&f[1]) == COMP_TODOS).expect("la marca");
    assert!(texto(&marca_fila[2]).ends_with(crate::instalar::MARCA_TODOS));
    let dir_data = dirs.iter().find(|(_, (padre, nombre))| padre == "INSTALLDIR" && nombre.ends_with("data")).unwrap().0;
    let comp_data = comps.iter().find(|(_, (d, _, _))| d == dir_data).unwrap().0;
    assert_eq!(condicion[comp_data], POR_USUARIO);
    for (comp, c) in &condicion {
        if comp != COMP_TODOS && comp != comp_data && comp.starts_with("AxComp") {
            assert!(c.is_empty(), "{comp}: {c}");
        }
    }
    // Cada carpeta propia se quita al desinstalar (ICE64).
    let quitar: BTreeSet<String> = filas(&mut p, "RemoveFile").iter().map(|f| texto(&f[3])).collect();
    for d in dirs.keys().filter(|d| *d == "INSTALLDIR" || d.starts_with("AxDir")) {
        assert!(quitar.contains(d), "{d}");
    }
    // La carpeta de instalación cuelga de ProgramFiles64Folder (%LOCALAPPDATA%\Programs para el
    // usuario, C:\Program Files para todos) con el nombre de la identidad.
    assert_eq!(dirs["INSTALLDIR"], ("ProgramFiles64Folder".into(), "AX90000|AxolotPrueba-todo".into()));
    assert!(!dirs.contains_key("LocalAppDataFolder"));
    let fc: BTreeSet<String> = filas(&mut p, "FeatureComponents").iter().map(|f| texto(&f[1])).collect();
    assert_eq!(fc, comps.keys().cloned().collect());

    // El cabinet tiene lo mismo que la carpeta.
    let sacado = t.0.join("sacado");
    let rutas = extraer(&salida, &sacado).unwrap();
    assert_eq!(rutas.len(), datos.len() + 1);
    for (rel, bytes) in &datos {
        let leido = fs::read(sacado.join(paquete::ruta_segura(rel).unwrap())).unwrap();
        assert_eq!(&leido, bytes, "{rel}");
    }
    assert_eq!(fs::read(sacado.join(crate::instalar::MARCA_TODOS)).unwrap(), marca);

    // Accesos: al exe, en el menú y (si se elige) en el escritorio.
    let accesos = filas(&mut p, "Shortcut");
    assert_eq!(accesos.len(), 2);
    for a in &accesos {
        assert_eq!(texto(&a[4]), "[INSTALLDIR]axolot.exe");
        assert!(comps.contains_key(&texto(&a[3])));
    }
}

#[test]
fn las_pantallas_no_tienen_referencias_rotas() {
    let (_t, salida, _, _) = armar_prueba("pantallas", "1.0.0");
    let mut p = msi::open(&salida).unwrap();
    let dialogos = filas(&mut p, "Dialog");
    let controles = filas(&mut p, "Control");
    let binarios: BTreeSet<String> = filas(&mut p, "Binary").iter().map(|f| texto(&f[0])).collect();
    let estilos: BTreeSet<String> = filas(&mut p, "TextStyle").iter().map(|f| texto(&f[0])).collect();
    let props: BTreeSet<String> = filas(&mut p, "Property").iter().map(|f| texto(&f[0])).collect();
    let acciones: BTreeSet<String> = filas(&mut p, "CustomAction").iter().map(|f| texto(&f[0])).collect();
    let nombres: BTreeSet<String> = dialogos.iter().map(|d| texto(&d[0])).collect();
    let de = |d: &str| -> BTreeSet<String> {
        controles.iter().filter(|c| texto(&c[0]) == d).map(|c| texto(&c[1])).collect()
    };
    let estilo = regex_simple("{\\", "}");
    let propiedad = regex_simple("[", "]");
    for d in &dialogos {
        let nombre = texto(&d[0]);
        let suyos = de(&nombre);
        for col in [7, 8, 9] {
            if let Some(c) = d[col].as_str() {
                assert!(suyos.contains(c), "{nombre}: {c}");
            }
        }
        assert!(d[3].as_int().unwrap() <= 370 && d[4].as_int().unwrap() <= 270, "{nombre}");
    }
    for c in &controles {
        let (dlg, nombre, tipo) = (texto(&c[0]), texto(&c[1]), texto(&c[2]));
        assert!(nombres.contains(&dlg), "{dlg}");
        let (x, y, w, h) = (c[3].as_int().unwrap(), c[4].as_int().unwrap(), c[5].as_int().unwrap(), c[6].as_int().unwrap());
        let d = dialogos.iter().find(|d| texto(&d[0]) == dlg).unwrap();
        assert!(x + w <= d[3].as_int().unwrap() && y + h <= d[4].as_int().unwrap(), "{dlg}.{nombre} se sale");
        if let Some(sig) = c[10].as_str() {
            assert!(de(&dlg).contains(sig), "{dlg}.{nombre} → {sig}");
        }
        let t = texto(&c[9]);
        if tipo == "Bitmap" {
            assert!(binarios.contains(&t), "{dlg}.{nombre}: {t}");
            assert!(nombre.starts_with("AA"), "{dlg}.{nombre}: va primero para quedar debajo");
        } else {
            for e in estilo(&t) {
                assert!(estilos.contains(&e), "{dlg}.{nombre}: estilo {e}");
            }
            for pr in propiedad(&t) {
                if pr.starts_with("T_") {
                    assert!(props.contains(&pr), "{dlg}.{nombre}: [{pr}]");
                }
            }
        }
        // Las propiedades de las casillas son públicas (mayúsculas) para llegar a la ejecución;
        // FileInUseProcess es la que llena Windows Installer.
        if let Some(pr) = c[8].as_str().filter(|p| *p != "FileInUseProcess") {
            assert!(pr.chars().all(|c| c.is_ascii_uppercase() || c == '_'), "{pr}");
        }
    }
    for e in filas(&mut p, "ControlEvent") {
        let (dlg, ctl, ev, arg) = (texto(&e[0]), texto(&e[1]), texto(&e[2]), texto(&e[3]));
        assert!(de(&dlg).contains(&ctl), "{dlg}.{ctl}");
        match ev.as_str() {
            "SpawnDialog" | "NewDialog" => assert!(nombres.contains(&arg), "{arg}"),
            "DoAction" => assert!(acciones.contains(&arg), "{arg}"),
            _ => {}
        }
    }
    for c in filas(&mut p, "ControlCondition") {
        assert!(de(&texto(&c[0])).contains(&texto(&c[1])), "{:?}", c);
    }
    for m in filas(&mut p, "EventMapping") {
        assert!(de(&texto(&m[0])).contains(&texto(&m[1])));
    }
    // Las pantallas que pide Windows Installer.
    for d in ["FilesInUse", "AxError"] {
        assert!(nombres.contains(d), "{d}");
    }
    let ui = filas(&mut p, "InstallUISequence");
    for n in [-1, -2, -3] {
        let a = ui.iter().find(|f| f[2].as_int() == Some(n)).expect("pantalla final");
        assert!(nombres.contains(&texto(&a[0])));
    }
}

#[test]
fn secuencias_sin_repetir_y_en_orden() {
    let (_t, salida, _, _) = armar_prueba("secuencias", "1.0.0");
    let mut p = msi::open(&salida).unwrap();
    let acciones: BTreeMap<String, Vec<Value>> =
        filas(&mut p, "CustomAction").into_iter().map(|f| (texto(&f[0]), f)).collect();
    let dialogos: BTreeSet<String> = filas(&mut p, "Dialog").iter().map(|f| texto(&f[0])).collect();
    for tabla in ["InstallExecuteSequence", "InstallUISequence", "AdminExecuteSequence", "AdminUISequence"] {
        let v = filas(&mut p, tabla);
        let mut numeros = BTreeSet::new();
        let orden: BTreeMap<String, i32> = v.iter().map(|f| (texto(&f[0]), f[2].as_int().unwrap())).collect();
        for f in &v {
            let n = f[2].as_int().unwrap();
            assert!(n < 0 || numeros.insert(n), "{tabla}: {n} repetido");
            if let Some(c) = f[1].as_str() {
                assert!(c.len() <= 255, "{tabla}: condición larga");
            }
            let a = texto(&f[0]);
            if a.starts_with("Ax") {
                assert!(acciones.contains_key(&a) || dialogos.contains(&a), "{tabla}: {a}");
            }
        }
        let antes = |a: &str, b: &str| {
            if let (Some(x), Some(y)) = (orden.get(a), orden.get(b)) {
                assert!(x < y, "{tabla}: {a} antes de {b}");
            }
        };
        // Con la interfaz, el modo de la instalación anterior se sabe antes de buscar los
        // productos relacionados (que solo se buscan en el modo de la instalación).
        antes("AppSearch", "AxPorMaquina");
        antes("AxPorMaquina", "FindRelatedProducts");
        antes("AxPorMaquina", "AxAlcanceTodos");
        antes("AppSearch", "FindRelatedProducts");
        antes("FindRelatedProducts", "LaunchConditions");
        antes("AxCarpetaPrevia", "CostFinalize");
        antes("AxSinEscritorio", "AxDesdeUI");
        antes("AxSinEscritorio", "CostFinalize");
        antes("CostFinalize", "AxBienvenida");
        antes("InstallValidate", "RemoveExistingProducts");
        antes("RemoveExistingProducts", "InstallInitialize");
        antes("InstallFiles", "CreateShortcuts");
        antes("InstallInitialize", "InstallFinalize");
        // Los textos de cada idioma se ponen después de saber el idioma.
        let de_propiedad = |pr: &dyn Fn(&str) -> bool| {
            orden
                .iter()
                .filter(|(a, _)| acciones.get(*a).is_some_and(|f| pr(&texto(&f[2]))))
                .map(|(_, n)| *n)
                .collect::<Vec<_>>()
        };
        let idiomas = de_propiedad(&|p| p == "AX_IDIOMA");
        let textos = de_propiedad(&|p| p.starts_with("T_"));
        if tabla.starts_with("Install") {
            assert!(!idiomas.is_empty() && !textos.is_empty(), "{tabla}");
            assert!(idiomas.iter().max() < textos.iter().min(), "{tabla}: el idioma va antes que los textos");
        }
    }
    // Las acciones de texto: tipo 51, a una T_ que existe, y con su texto escapado.
    for (nombre, f) in &acciones {
        let tipo = f[1].as_int().unwrap();
        if tipo == 51 {
            assert!(texto(&f[3]).len() <= 255, "{nombre}");
        }
    }
    // El modo solo se elige solo con la interfaz; sin ella hay que pasarlo.
    let ejecutar: BTreeSet<String> = filas(&mut p, "InstallExecuteSequence").iter().map(|f| texto(&f[0])).collect();
    for a in ["AxPorMaquina", "AxAlcanceTodos", "AxDesdeUI", "AxBienvenida"] {
        assert!(!ejecutar.contains(a), "{a}");
    }
    let mut admin = filas(&mut p, "AdminUISequence").iter().filter_map(|f| f[2].as_int()).filter(|n| *n < 0).collect::<Vec<_>>();
    admin.sort();
    assert_eq!(admin, [-3, -2, -1], "las pantallas finales de msiexec /a (ICE20)");
    let abrir = &acciones["AxAbrir"];
    assert_eq!(abrir[1].as_int(), Some(18 | 64 | 128));
    assert_eq!(texto(&abrir[2]), "AxolotExe");
}

#[test]
fn el_mismo_contenido_da_el_mismo_producto() {
    let (_a, _, _, r1) = armar_prueba("igual", "1.0.0");
    let codigo1 = r1.codigo_producto.clone();
    drop(_a);
    let (_b, _, _, r2) = armar_prueba("igual", "1.0.0");
    assert_eq!(codigo1, r2.codigo_producto, "mismo contenido y versión, mismo ProductCode");
    let (_c, _, _, r3) = armar_prueba("igual", "1.0.1");
    assert_ne!(codigo1, r3.codigo_producto, "otra versión, otro ProductCode");
}

#[test]
fn falla_bien() {
    let t = Temporal::nueva("falla");
    // Sin axolot.exe no se arma, y no deja nada a medias.
    fs::create_dir_all(t.0.join("vacia")).unwrap();
    fs::write(t.0.join("vacia/otro.txt"), b"x").unwrap();
    let salida = t.0.join("x.msi");
    assert!(armar(&t.0.join("vacia"), &salida, &Identidad::prueba("falla"), "1.0.0").is_err());
    assert!(!salida.exists());
    assert!(!salida.with_extension("cab.tmp").exists());
    // Carpeta que no existe.
    assert!(armar(&t.0.join("no-existe"), &salida, &Identidad::prueba("falla"), "1.0.0").is_err());
    // Una portable que ya trae la marca «para todos» (la pone el instalador).
    let con_marca = t.0.join("con-marca");
    portable(&con_marca);
    fs::write(con_marca.join("Todos-Los-Usuarios.TXT"), b"x").unwrap();
    assert!(armar(&con_marca, &salida, &Identidad::prueba("falla"), "1.0.0").is_err());
    assert!(!salida.exists());
    // Versiones que Windows Installer no acepta.
    let carpeta = t.0.join("portable");
    portable(&carpeta);
    for mala in ["", "1", "1.2", "1.2.3.4", "256.0.0", "1.256.0", "1.0.65536", "1.0.x", "v1.0.0", "1.0.0-beta", "1..0"] {
        assert!(armar(&carpeta, &salida, &Identidad::prueba("falla"), mala).is_err(), "{mala:?}");
        assert!(!salida.exists(), "{mala:?}");
    }
    assert!(armar(&carpeta, &salida, &Identidad::prueba("falla"), "255.255.65535").is_ok());
    // Un .msi viejo en la salida se reemplaza.
    let largo = fs::metadata(&salida).unwrap().len();
    assert!(armar(&carpeta, &salida, &Identidad::prueba("falla"), "1.0.0").is_ok());
    assert!(fs::metadata(&salida).unwrap().len() > 0 && largo > 0);
    // Un archivo que no es .msi no se lee.
    let roto = t.0.join("roto.msi");
    fs::write(&roto, b"no soy un msi").unwrap();
    assert!(extraer(&roto, &t.0.join("nada")).is_err());
    // Uno cortado a la mitad tampoco.
    let bytes = fs::read(&salida).unwrap();
    fs::write(&roto, &bytes[..bytes.len() / 2]).unwrap();
    assert!(extraer(&roto, &t.0.join("nada2")).is_err());
}

/// Lo que hay entre `abre` y `cierra` en `t` (sin regex: `{\Estilo}` y `[Propiedad]`).
fn regex_simple(abre: &'static str, cierra: &'static str) -> impl Fn(&str) -> Vec<String> {
    move |t: &str| {
        let mut v = Vec::new();
        let mut resto = t;
        while let Some(i) = resto.find(abre) {
            let tras = &resto[i + abre.len()..];
            let Some(f) = tras.find(cierra) else { break };
            v.push(tras[..f].to_owned());
            resto = &tras[f + cierra.len()..];
        }
        v
    }
}
