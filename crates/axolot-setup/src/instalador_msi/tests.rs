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

/// Las filas de una consulta, leídas con `msi.dll` (lo mismo que lee Windows al instalar), cada
/// campo como texto.
fn filas_con_windows(ruta: &Path, sql: &str) -> Vec<Vec<String>> {
    use windows::Win32::System::ApplicationInstallationAndServicing::{
        MSIHANDLE, MsiCloseHandle, MsiDatabaseOpenViewW, MsiOpenDatabaseW, MsiRecordGetFieldCount, MsiRecordGetStringW,
        MsiViewExecute, MsiViewFetch,
    };
    use windows::core::{HSTRING, PCWSTR, PWSTR};
    let mut filas = Vec::new();
    // SAFETY: cada handle se cierra antes de salir; los búferes viven durante cada llamada.
    unsafe {
        let mut db = MSIHANDLE::default();
        // MSIDBOPEN_READONLY = 0.
        assert_eq!(MsiOpenDatabaseW(&HSTRING::from(ruta.as_os_str()), PCWSTR::null(), &mut db), 0);
        let mut vista = MSIHANDLE::default();
        assert_eq!(MsiDatabaseOpenViewW(db, &HSTRING::from(sql), &mut vista), 0, "{sql}");
        assert_eq!(MsiViewExecute(vista, MSIHANDLE::default()), 0, "{sql}");
        let mut fila = MSIHANDLE::default();
        while MsiViewFetch(vista, &mut fila) == 0 {
            let mut campos = Vec::new();
            for n in 1..=MsiRecordGetFieldCount(fila) {
                let mut largo = 0u32;
                assert_eq!(MsiRecordGetStringW(fila, n, None, Some(&mut largo)), 0);
                let mut buf = vec![0u16; largo as usize + 1];
                largo += 1;
                assert_eq!(MsiRecordGetStringW(fila, n, Some(PWSTR(buf.as_mut_ptr())), Some(&mut largo)), 0);
                buf.truncate(largo as usize);
                campos.push(String::from_utf16(&buf).unwrap());
            }
            filas.push(campos);
            MsiCloseHandle(fila);
        }
        MsiCloseHandle(vista);
        MsiCloseHandle(db);
    }
    filas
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
fn textos_localizados_y_condiciones() {
    assert_eq!(localizar("{\\AxTitulo}[T_LEMA]"), "{\\AxTitulo}[[T_LEMA]]");
    assert_eq!(localizar("&[T_SI] y [T_NO]."), "&[[T_SI]] y [[T_NO]].");
    assert_eq!(localizar("[INSTALLDIR]Axolot\\"), "[INSTALLDIR]Axolot\\");
    assert_eq!(localizar("[T_roto"), "[T_roto");
    assert_eq!(sufijo("es-419"), "es419");
    assert_eq!(sufijo("pt-BR"), "ptBR");
    let todos: Vec<u16> = (1..=60).collect();
    let c = condiciones_idioma(&todos);
    assert!(c.len() > 1);
    for trozo in &c {
        assert!(trozo.len() <= 255, "{trozo}");
    }
    let juntas = c.join(" OR ");
    for n in todos {
        assert!(juntas.contains(&format!("{LANGID_UI}={n} ")) || juntas.ends_with(&format!("{LANGID_UI}={n}")));
    }
}

#[test]
fn idiomas_de_windows_como_automatico() {
    let m = idiomas_windows();
    // El inglés es el de base; el javanés no tiene LANGID.
    assert!(!m.contains_key("en") && !m.contains_key("jv"));
    let apps: BTreeSet<&str> = chiaki_i18n::idiomas().iter().map(|i| i.id).filter(|c| *c != "en" && *c != "jv").collect();
    assert_eq!(m.keys().copied().collect::<BTreeSet<_>>(), apps, "todos los de la app que Windows puede pedir");
    let de = |langid: u16| m.iter().find(|(_, v)| v.contains(&langid)).map(|(c, _)| *c);
    for (langid, codigo) in [
        (3082, Some("es-419")),  // es-ES
        (2058, Some("es-419")),  // es-MX
        (22538, Some("es-419")), // es-419
        (1046, Some("pt-BR")),
        (2070, Some("pt-BR")), // pt-PT
        (1041, Some("ja")),
        (2052, Some("zh-CN")),
        (4100, Some("zh-CN")), // zh-SG
        (1028, Some("zh-TW")),
        (3076, Some("zh-TW")), // zh-HK
        (1094, Some("pa")),    // pa-IN (gurmukhi)
        (2118, None),          // pa-Arab-PK: el de aquí es gurmukhi
        (1025, Some("ar")),
        (1037, Some("he")),
        (1065, Some("fa")),
        (1056, Some("ur")),
        (1118, Some("am")),
        (1128, Some("ha")),
        (1054, Some("th")),
        (1066, Some("vi")),
        (2067, Some("nl")), // nl-BE
        (2077, Some("sv")), // sv-FI
        (1033, None),
        (2057, None), // en-GB
    ] {
        assert_eq!(de(langid), codigo, "LANGID {langid}");
    }
    // Ningún LANGID en dos idiomas.
    let mut vistos = BTreeSet::new();
    for l in m.values().flatten() {
        assert!(vistos.insert(*l), "{l} repetido");
    }
}

#[test]
fn los_textos_llegan_a_windows_letra_por_letra() {
    // Lo que Windows Installer lee del .msi (de UTF-8 a UTF-16) es, byte por byte, el texto de
    // chiaki-i18n, en todos los idiomas que van dentro.
    let (_t, salida, _, _) = armar_prueba("windows", "1.0.0");
    let leidas: BTreeMap<String, String> = filas_con_windows(&salida, "SELECT `Property`, `Value` FROM `Property`")
        .into_iter()
        .map(|mut f| (std::mem::take(&mut f[0]), std::mem::take(&mut f[1])))
        .collect();
    let idiomas = idiomas_windows();
    for codigo in ["ja", "zh-CN", "zh-TW", "ko", "el", "ru", "he", "ar", "fa", "ur", "hi", "ta", "bn", "th", "vi", "am"] {
        assert!(idiomas.contains_key(codigo), "{codigo} no va dentro");
    }
    for codigo in std::iter::once(chiaki_i18n::BASE).chain(idiomas.keys().copied()) {
        let i = idioma(codigo);
        for (prop, clave) in TEXTOS {
            let nombre = format!("{prop}.{}", sufijo(codigo));
            assert_eq!(leidas[&nombre].as_bytes(), i.t(clave).as_bytes(), "{nombre}");
        }
    }
    // El nombre del producto (lo que sale en Aplicaciones instaladas) también.
    assert_eq!(leidas["ProductName"], Identidad::prueba("windows").nombre);
    // Y el crate msi lee lo mismo (sin los ceros de relleno que quedarían sin la marca
    // CADENA_MULTIBYTE).
    let mut p = msi::open(&salida).unwrap();
    for f in filas(&mut p, "Property") {
        let (k, v) = (texto(&f[0]), texto(&f[1]));
        assert_eq!(v, leidas[&k], "{k}");
    }
    // Los nombres de archivo con tildes, igual.
    let nombres = filas_con_windows(&salida, "SELECT `FileName` FROM `File`");
    assert!(nombres.iter().any(|f| f[0].ends_with("|ajolote grande ñandú.svg")), "{nombres:?}");
}

#[test]
fn cadenas_multibyte_marcadas() {
    // El nombre del flujo de una tabla, como lo escribe el crate msi.
    assert_eq!(flujo_de_tabla("_StringPool").encode_utf16().count(), 7);
    assert!(flujo_de_tabla("_StringData").starts_with('\u{4840}'));
    assert_ne!(flujo_de_tabla("_StringPool"), flujo_de_tabla("_StringData"));
    // Código de página 65001; «ab» (2 refs), «ñ» (1 ref), vacía libre, y una larga (largo 0 y
    // el de verdad en 32 bits) con «日».
    let mut pool = 65001u32.to_le_bytes().to_vec();
    let larga = "日".repeat(30);
    for (largo, refs) in [(2u16, 2u16), (2, 1), (0, 0), (0, 3)] {
        pool.extend(largo.to_le_bytes());
        pool.extend(refs.to_le_bytes());
    }
    pool.extend((larga.len() as u32).to_le_bytes());
    let datos = [b"ab".as_slice(), "ñ".as_bytes(), larga.as_bytes()].concat();
    let antes = pool.clone();
    assert_eq!(marcar_pool(&mut pool, &datos).unwrap(), 2);
    let refs = |p: &[u8], i: usize| u16::from_le_bytes([p[i], p[i + 1]]);
    assert_eq!(refs(&pool, 6), 2, "ASCII: sin marca");
    assert_eq!(refs(&pool, 10), 1 | CADENA_MULTIBYTE);
    assert_eq!(refs(&pool, 14), 0);
    assert_eq!(refs(&pool, 18), 3 | CADENA_MULTIBYTE);
    assert_eq!(pool.len(), antes.len());
    // Ya marcada (o con demasiadas referencias): no se toca a ciegas.
    assert!(marcar_pool(&mut pool, &datos).is_err());
    // Datos que no cuadran con la tabla.
    let mut otra = antes.clone();
    assert!(marcar_pool(&mut otra, &datos[..3]).is_err());
    assert!(marcar_pool(&mut otra, &[datos.as_slice(), b"x"].concat()).is_err());
    assert!(marcar_pool(&mut [0u8; 2], &[]).is_err());
}

#[test]
fn la_dll_del_idioma_sirve() {
    // La que va dentro: x64, exporta su función, pone AX_LANGID_UI y no depende del runtime de
    // Visual C++ (no está en todos los Windows).
    comprobar_accion(DLL_IDIOMA_UI).unwrap();
    let utf16: Vec<u8> = LANGID_UI.encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert!(DLL_IDIOMA_UI.windows(utf16.len()).any(|w| w == utf16.as_slice()), "AX_LANGID_UI");
    let minusculas = DLL_IDIOMA_UI.to_ascii_lowercase();
    for dll in ["vcruntime", "api-ms-win-crt", "msvcp"] {
        assert!(!minusculas.windows(dll.len()).any(|w| w == dll.as_bytes()), "depende de {dll}");
    }
    // Y lo que no sirve se nota antes de armar.
    let pe = u32::from_le_bytes(DLL_IDIOMA_UI[0x3C..0x40].try_into().unwrap()) as usize;
    let mut de_32 = DLL_IDIOMA_UI.to_vec();
    de_32[pe + 4..pe + 6].copy_from_slice(&0x014Cu16.to_le_bytes());
    assert!(comprobar_accion(&de_32).unwrap_err().to_string().contains(PLATAFORMA.0));
    let mut sin_funcion = DLL_IDIOMA_UI.to_vec();
    let n = sin_funcion.windows(ACCION_IDIOMA_UI.len() + 1).position(|w| w == format!("{ACCION_IDIOMA_UI}\0").as_bytes()).unwrap();
    sin_funcion[n] = b'X';
    assert!(comprobar_accion(&sin_funcion).is_err());
    assert!(comprobar_accion(b"no es una DLL").is_err());
    assert!(comprobar_accion(&[]).is_err());
}

/// Una sesión de Windows Installer sobre el `.msi`, sin instalar nada y sin interfaz, para
/// correr acciones sueltas. La restringida (`MSIOPENPACKAGEFLAGS_IGNOREMACHINESTATE`) no mira
/// el equipo, pero solo corre acciones que ponen propiedades; la otra también corre la DLL.
struct Sesion(windows::Win32::System::ApplicationInstallationAndServicing::MSIHANDLE);

impl Sesion {
    fn abrir(ruta: &Path, restringida: bool) -> Self {
        use windows::Win32::System::ApplicationInstallationAndServicing::{
            INSTALLUILEVEL_NONE, MSIHANDLE, MsiOpenPackageExW, MsiSetInternalUI,
        };
        use windows::core::HSTRING;
        let opciones = u32::from(restringida); // MSIOPENPACKAGEFLAGS_IGNOREMACHINESTATE = 1
        let mut h = MSIHANDLE::default();
        // SAFETY: la ruta vive durante la llamada; el handle se cierra en Drop.
        unsafe {
            MsiSetInternalUI(INSTALLUILEVEL_NONE, None);
            assert_eq!(MsiOpenPackageExW(&HSTRING::from(ruta.as_os_str()), opciones, &mut h), 0);
        }
        Sesion(h)
    }

    fn poner(&self, propiedad: &str, valor: &str) {
        use windows::Win32::System::ApplicationInstallationAndServicing::MsiSetPropertyW;
        use windows::core::HSTRING;
        // SAFETY: cadenas vivas durante la llamada.
        assert_eq!(unsafe { MsiSetPropertyW(self.0, &HSTRING::from(propiedad), &HSTRING::from(valor)) }, 0);
    }

    fn formatear(&self, texto: &str) -> String {
        use windows::Win32::System::ApplicationInstallationAndServicing::{
            MsiCloseHandle, MsiCreateRecord, MsiFormatRecordW, MsiRecordSetStringW,
        };
        use windows::core::{HSTRING, PWSTR};
        // SAFETY: el registro se cierra antes de salir; el búfer vive durante la llamada.
        unsafe {
            let r = MsiCreateRecord(0);
            assert_eq!(MsiRecordSetStringW(r, 0, &HSTRING::from(texto)), 0);
            let mut largo = 0u32;
            let mut vacio = [0u16; 1];
            MsiFormatRecordW(self.0, r, Some(PWSTR(vacio.as_mut_ptr())), Some(&mut largo));
            let mut buf = vec![0u16; largo as usize + 1];
            largo += 1;
            assert_eq!(MsiFormatRecordW(self.0, r, Some(PWSTR(buf.as_mut_ptr())), Some(&mut largo)), 0);
            MsiCloseHandle(r);
            buf.truncate(largo as usize);
            String::from_utf16(&buf).unwrap()
        }
    }

    fn propiedad(&self, nombre: &str) -> String {
        self.formatear(&format!("[{nombre}]"))
    }

    /// Corre lo que la secuencia haría antes de `hasta`: cada acción cuya condición se cumple.
    fn correr_hasta(&self, secuencia: &[(String, String, i32)], hasta: &str) {
        use windows::Win32::System::ApplicationInstallationAndServicing::{
            MSICONDITION_TRUE, MsiDoActionW, MsiEvaluateConditionW,
        };
        use windows::core::HSTRING;
        for (accion, condicion, _) in secuencia.iter().take_while(|(a, _, _)| a != hasta) {
            // SAFETY: cadenas vivas durante cada llamada.
            unsafe {
                if !condicion.is_empty() && MsiEvaluateConditionW(self.0, &HSTRING::from(condicion.as_str())) != MSICONDITION_TRUE {
                    continue;
                }
                assert_eq!(MsiDoActionW(self.0, &HSTRING::from(accion.as_str())), 0, "{accion}");
            }
        }
    }
}

impl Drop for Sesion {
    fn drop(&mut self) {
        // SAFETY: el handle es de esta sesión y se cierra una vez.
        unsafe { windows::Win32::System::ApplicationInstallationAndServicing::MsiCloseHandle(self.0) };
    }
}

#[test]
fn el_idioma_sale_de_la_interfaz_de_windows() {
    let (_t, salida, _, _) = armar_prueba("idioma-ui", "1.0.0");
    let mut secuencia: Vec<(String, String, i32)> =
        filas_con_windows(&salida, "SELECT `Action`, `Condition`, `Sequence` FROM `InstallExecuteSequence`")
            .into_iter()
            .map(|f| (f[0].clone(), f[1].clone(), f[2].parse().unwrap()))
            .collect();
    secuencia.sort_by_key(|(_, _, n)| *n);
    // La DLL de verdad, en el proceso de acciones de Windows Installer (la sesión restringida no
    // corre DLL): pone el idioma de la interfaz de este Windows, no el formato regional.
    let idiomas = idiomas_windows();
    let de = |langid: u16| idiomas.iter().find(|(_, v)| v.contains(&langid)).map_or("en", |(c, _)| *c);
    let s = Sesion::abrir(&salida, false);
    s.correr_hasta(&secuencia, "AppSearch");
    // SAFETY: sin argumentos.
    let (ui, regional) = unsafe {
        (windows::Win32::Globalization::GetUserDefaultUILanguage(), windows::Win32::Globalization::GetUserDefaultLangID())
    };
    assert_eq!(s.propiedad(LANGID_UI), ui.to_string(), "AX_LANGID_UI = GetUserDefaultUILanguage");
    assert_eq!(s.propiedad("UserLanguageID"), regional.to_string());
    assert_eq!(s.propiedad("AX_IDIOMA"), sufijo(de(ui)), "el de la interfaz ({ui}), no el regional ({regional})");
    drop(s);
    // Cada LANGID, al idioma que elegiría «Automático» (lo que no tiene idioma, inglés), con su
    // texto y la dirección. Pasado en la línea de comandos, la DLL no lo pisa.
    for (langid, codigo) in [
        (1033, "en"),
        (2058, "es-419"), // es-MX
        (3082, "es-419"), // es-ES
        (1041, "ja"),
        (2070, "pt-BR"), // pt-PT
        (3076, "zh-TW"), // zh-HK
        (1025, "ar"),
        (1037, "he"),
        (1065, "fa"),
        (1056, "ur"),
        (1118, "am"),
        (1054, "th"),
        (0x1400, "en"), // LOCALE_CUSTOM_UI_DEFAULT (un paquete de idioma sin LANGID)
        (9999, "en"),
    ] {
        assert!(codigo == "en" || idiomas.contains_key(codigo), "{codigo}");
        let s = Sesion::abrir(&salida, true);
        s.poner(LANGID_UI, &langid.to_string());
        s.correr_hasta(&secuencia, "AppSearch");
        assert_eq!(s.propiedad(LANGID_UI), langid.to_string(), "{langid}: la DLL no pisa lo que se pasó");
        assert_eq!(s.propiedad("AX_IDIOMA"), sufijo(codigo), "{langid}");
        assert_eq!(s.propiedad(RTL), if chiaki_i18n::es_rtl(codigo) { "1" } else { "" }, "{langid}");
        assert_eq!(s.formatear("[[T_LEMA]]"), idioma(codigo).t("setup.tagline"), "{langid}");
    }
}

#[test]
fn textos_completos() {
    let en = idioma("en");
    assert_eq!(en.id, "en");
    for (prop, clave) in TEXTOS {
        assert!(prop.starts_with("T_") && !prop.contains('.'), "{prop}");
        assert!(en.tiene(clave), "en: falta {clave}");
        let t = en.t(clave);
        assert!(t.len() <= 255, "{clave}: {} caracteres", t.len());
        assert!(!t.contains('{'), "{clave}: los marcadores no sirven en el .msi");
    }
    // Los completos tienen todos sus textos; los borradores, lo que les falte sale en inglés.
    for codigo in chiaki_i18n::COMPLETOS {
        let i = idioma(codigo);
        for (_, clave) in TEXTOS {
            assert!(i.tiene(clave), "{codigo}: falta {clave}");
        }
    }
    for (codigo, _) in idiomas_windows() {
        let i = idioma(codigo);
        assert_eq!(i.id, codigo);
        for (_, clave) in TEXTOS {
            let t = i.t(clave);
            // Ni marcadores ni corchetes: el valor se muestra tal cual con [[T_…]], y un
            // corchete o una llave se confundirían con el formato de Windows Installer.
            assert!(!t.contains(['{', '}', '[', ']', '\0']), "{codigo}: {clave}: {t}");
            assert!(t.len() <= 1024, "{codigo}: {clave}");
        }
    }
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
    assert_eq!(info.arch(), Some(PLATAFORMA.0));
    assert_eq!(info.languages(), &[LanguageId::from(1033u16)]);
    assert_eq!(info.word_count(), Some(2));
    assert_eq!(info.page_count(), Some(500));
    assert!(info.uuid().is_some());
    // Los textos en UTF-8 (todas las escrituras); el resumen, solo ASCII, en 1252.
    assert_eq!(p.database_codepage(), CodePage::Utf8);
    assert_eq!(info.codepage(), CodePage::Windows1252);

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
    // Cada texto, en cada idioma; T_… dice cuál se muestra (el inglés hasta saber el idioma).
    let idiomas = idiomas_windows();
    for (prop, _) in TEXTOS {
        assert_eq!(props[*prop], format!("{prop}.en"));
        for codigo in std::iter::once("en").chain(idiomas.keys().copied()) {
            assert!(props.contains_key(&format!("{prop}.{}", sufijo(codigo))), "{prop}.{codigo}");
        }
    }
    assert_eq!(props["AX_IDIOMA"], "en");
    assert!(!props.contains_key(RTL), "sin idioma de derecha a izquierda hasta elegirlo");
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
    assert!(radios.iter().all(|f| texto(&f[0]) == "AX_ALCANCE" && texto(&f[7]).starts_with("[[T_")));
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
    let sufijos: Vec<String> =
        std::iter::once("en").chain(idiomas_windows().keys().copied()).map(sufijo).collect();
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
            // Los textos van como [[T_…]] (el nombre de la propiedad del idioma elegido), y esa
            // propiedad existe en cada idioma.
            assert!(!t.contains("[T_") || t.contains("[[T_"), "{dlg}.{nombre}: {t}");
            for pr in propiedad(&t) {
                if let Some(pr) = pr.strip_prefix('[') {
                    assert!(pr.starts_with("T_"), "{dlg}.{nombre}: {t}");
                    for suf in &sufijos {
                        assert!(props.contains(&format!("{pr}.{suf}")), "{dlg}.{nombre}: {pr}.{suf}");
                    }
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
    // De derecha a izquierda: cada texto traducido (y los botones de opción) tiene su gemelo
    // «…R» en el mismo lugar, con RTLRO y RightAligned, que empieza oculto; uno se muestra con
    // AX_RTL y el otro sin. Las rutas y los botones no tienen.
    let conds = filas(&mut p, "ControlCondition");
    let cond_de = |dlg: &str, ctl: &str, accion: &str| -> Vec<String> {
        conds
            .iter()
            .filter(|c| texto(&c[0]) == dlg && texto(&c[1]) == ctl && texto(&c[2]) == accion)
            .map(|c| texto(&c[3]))
            .collect()
    };
    // Los eventos (ControlEvent, EventMapping) llegan a un control por su nombre: ninguno de los
    // que tienen gemelo puede usarlos, porque el gemelo no los recibiría.
    let con_eventos: BTreeSet<(String, String)> = filas(&mut p, "ControlEvent")
        .into_iter()
        .chain(filas(&mut p, "EventMapping"))
        .map(|e| (texto(&e[0]), texto(&e[1])))
        .collect();
    let mut gemelos = 0;
    for c in &controles {
        let (dlg, nombre, tipo) = (texto(&c[0]), texto(&c[1]), texto(&c[2]));
        let t = texto(&c[9]);
        let traducido = matches!(tipo.as_str(), "Text" | "CheckBox") && t.contains("[[T_") || tipo == "RadioButtonGroup";
        let es_gemelo =
            nombre.strip_suffix('R').is_some_and(|b| controles.iter().any(|o| texto(&o[0]) == dlg && texto(&o[1]) == b));
        if es_gemelo {
            continue;
        }
        let gemelo = controles.iter().find(|g| texto(&g[0]) == dlg && texto(&g[1]) == format!("{nombre}R"));
        if !traducido {
            assert!(gemelo.is_none(), "{dlg}.{nombre}: no es un texto traducido");
            assert_eq!(c[7].as_int().unwrap_or(0) & BIDI, 0, "{dlg}.{nombre}: sin atributos RTL");
            continue;
        }
        let g = gemelo.unwrap_or_else(|| panic!("{dlg}.{nombre}: sin gemelo RTL"));
        gemelos += 1;
        assert!(!con_eventos.contains(&(dlg.clone(), nombre.clone())), "{dlg}.{nombre}: tiene eventos");
        for col in [2, 3, 4, 5, 6, 8, 9] {
            assert_eq!(texto(&g[col]), texto(&c[col]), "{dlg}.{nombre}R: columna {col}");
            assert_eq!(g[col].as_int(), c[col].as_int(), "{dlg}.{nombre}R: columna {col}");
        }
        let (a, ag) = (c[7].as_int().unwrap(), g[7].as_int().unwrap());
        assert_eq!(ag & BIDI, BIDI, "{dlg}.{nombre}R");
        assert_eq!(ag & 0x80, 0, "{dlg}.{nombre}R: LeftScroll no vale en este control (ICE45)");
        assert_eq!(ag & VISIBLE, 0, "{dlg}.{nombre}R: empieza oculto");
        assert_eq!(ag & !BIDI, a & !(BIDI | VISIBLE), "{dlg}.{nombre}R: los demás atributos iguales");
        for (ctl, debe) in [(nombre.clone(), format!("NOT {RTL}")), (format!("{nombre}R"), RTL.to_owned())] {
            let si = cond_de(&dlg, &ctl, "Show");
            let no = cond_de(&dlg, &ctl, "Hide");
            assert_eq!((si.len(), no.len()), (1, 1), "{dlg}.{ctl}: un Show y un Hide");
            assert!(si[0].ends_with(&debe), "{dlg}.{ctl}: {}", si[0]);
            assert_eq!(no[0], format!("NOT ({})", si[0]), "{dlg}.{ctl}");
        }
        // En el orden del tabulador, el gemelo va justo después.
        if c[10].as_str().is_some() {
            assert_eq!(texto(&c[10]), format!("{nombre}R"), "{dlg}.{nombre}");
        }
    }
    assert!(gemelos >= 20, "{gemelos} gemelos");
    let rutas = ["CarpetaFija", "CarpetaYo", "CarpetaTodos", "Datos", "DatosTodos"];
    for c in &controles {
        let nombre = texto(&c[1]);
        assert!(!rutas.iter().any(|r| nombre == format!("{r}R")), "{nombre}: las rutas van de izquierda a derecha");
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
        let rtl = de_propiedad(&|p| p == RTL);
        if tabla.starts_with("Install") {
            assert!(!idiomas.is_empty() && !textos.is_empty() && rtl.len() == 1, "{tabla}");
            // Primero el idioma de la interfaz (la DLL y, si no pudo, el regional), en las dos
            // secuencias (sin interfaz solo corre la de ejecución).
            let (dll, regional) = (orden.get(ACCION_IDIOMA_UI), orden.get("AxIdiomaRegional"));
            assert!(dll.is_some() && dll < regional, "{tabla}: la DLL y después el respaldo");
            assert!(regional < idiomas.iter().min(), "{tabla}: AX_LANGID_UI antes que AX_IDIOMA");
            // La carpeta de este producto, para reparar y desinstalar: después de buscarla y
            // antes de que CostFinalize resuelva INSTALLDIR.
            for a in ["AxCarpetaUsuario", "AxCarpetaTodos"] {
                antes("AppSearch", a);
                antes(a, "CostFinalize");
                assert!(orden.contains_key(a), "{tabla}: {a}");
            }
            assert!(idiomas.iter().max() < textos.iter().min(), "{tabla}: el idioma va antes que los textos");
            assert!(idiomas.iter().max() < rtl.first(), "{tabla}: el idioma va antes que AX_RTL");
            // Todo eso, antes de la primera pantalla y de las condiciones de lanzamiento (sus
            // mensajes también van traducidos).
            let despues = [orden.get("AppSearch"), orden.get("LaunchConditions"), orden.get("AxBienvenida")];
            let ultima = textos.iter().chain(&rtl).max();
            assert!(despues.iter().flatten().all(|n| Some(*n) > ultima), "{tabla}");
        }
    }
    // Las acciones del idioma: tipo 51 y cortas; cada T_ apunta a la suya en el idioma elegido, y
    // AX_RTL se pone solo con árabe, persa, urdu o hebreo.
    for (nombre, f) in &acciones {
        let tipo = f[1].as_int().unwrap();
        if tipo == 51 {
            assert!(texto(&f[3]).len() <= 255, "{nombre}");
        }
        if texto(&f[2]).starts_with("T_") {
            assert_eq!(texto(&f[3]), format!("{}.[AX_IDIOMA]", texto(&f[2])), "{nombre}");
        }
    }
    let condicion: BTreeMap<String, String> =
        filas(&mut p, "InstallUISequence").iter().map(|f| (texto(&f[0]), texto(&f[1]))).collect();
    let (rtl, _) = acciones.iter().find(|(_, f)| texto(&f[2]) == RTL).unwrap();
    let mut con_rtl: Vec<String> = condicion[rtl].split(" OR ").map(str::to_owned).collect();
    con_rtl.sort();
    assert_eq!(con_rtl, ["AX_IDIOMA=\"ar\"", "AX_IDIOMA=\"fa\"", "AX_IDIOMA=\"he\"", "AX_IDIOMA=\"ur\""]);
    // La acción del idioma de la interfaz: DLL de la tabla Binary (tipo 1) que no corta la
    // instalación si falla (64); ella y su respaldo, solo si AX_LANGID_UI no vino ya puesta. Los
    // idiomas se eligen con AX_LANGID_UI, ya no con UserLanguageID.
    let dll = &acciones[ACCION_IDIOMA_UI];
    assert_eq!(dll[1].as_int(), Some(1 | 64));
    assert_eq!((texto(&dll[2]), texto(&dll[3])), (ACCION_IDIOMA_UI.to_owned(), ACCION_IDIOMA_UI.to_owned()));
    let regional = &acciones["AxIdiomaRegional"];
    assert_eq!((texto(&regional[2]), texto(&regional[3])), (LANGID_UI.to_owned(), "[UserLanguageID]".to_owned()));
    for tabla in ["InstallExecuteSequence", "InstallUISequence"] {
        let cond: BTreeMap<String, String> = filas(&mut p, tabla).iter().map(|f| (texto(&f[0]), texto(&f[1]))).collect();
        assert_eq!(cond[ACCION_IDIOMA_UI], format!("NOT {LANGID_UI}"));
        assert_eq!(cond["AxIdiomaRegional"], format!("NOT {LANGID_UI}"));
        for (a, c) in &cond {
            assert!(!c.contains("UserLanguageID"), "{tabla}: {a}: {c}");
            if a.starts_with("AxIdioma") && acciones[a][2].as_str() == Some("AX_IDIOMA") {
                assert!(c.starts_with(&format!("{LANGID_UI}=")), "{tabla}: {a}: {c}");
            }
        }
        // Reparar y desinstalar: la carpeta del modo cuyo producto es este.
        assert_eq!(
            cond["AxCarpetaUsuario"],
            "Installed AND NOT INSTALLDIR AND AX_PRODUCTO_USUARIO = ProductCode AND AX_CARPETA_USUARIO"
        );
        assert_eq!(
            cond["AxCarpetaTodos"],
            "Installed AND NOT INSTALLDIR AND AX_PRODUCTO_TODOS = ProductCode AND AX_CARPETA_TODOS"
        );
    }
    let binarios: BTreeSet<String> = filas(&mut p, "Binary").iter().map(|f| texto(&f[0])).collect();
    assert!(binarios.contains(ACCION_IDIOMA_UI));
    for (accion, valor) in [("AxCarpetaUsuario", "[AX_CARPETA_USUARIO]"), ("AxCarpetaTodos", "[AX_CARPETA_TODOS]")] {
        assert_eq!((texto(&acciones[accion][2]), texto(&acciones[accion][3])), ("INSTALLDIR".to_owned(), valor.to_owned()));
    }
    // Lo que se busca: la carpeta y el producto de cada modo, cada uno en su rama.
    let raiz: BTreeMap<String, (i32, String)> = filas(&mut p, "RegLocator")
        .iter()
        .map(|f| (texto(&f[0]), (f[1].as_int().unwrap(), texto(&f[3]))))
        .collect();
    let busca: BTreeMap<String, String> = filas(&mut p, "AppSearch").iter().map(|f| (texto(&f[0]) + "/" + &texto(&f[1]), texto(&f[1]))).collect();
    for (propiedad, rama, valor) in [
        ("AX_PRODUCTO_USUARIO", 1, "Producto"),
        ("AX_PRODUCTO_TODOS", 2, "Producto"),
        ("AX_CARPETA_USUARIO", 1, "Carpeta"),
        ("AX_CARPETA_TODOS", 2, "Carpeta"),
    ] {
        let firmas: Vec<&String> = busca.iter().filter(|(k, _)| k.starts_with(&format!("{propiedad}/"))).map(|(_, f)| f).collect();
        assert_eq!(firmas.len(), 1, "{propiedad}");
        assert_eq!(raiz[firmas[0]], (rama, valor.to_owned()), "{propiedad}");
    }
    let registro = filas(&mut p, "Registry");
    let producto = registro.iter().find(|f| texto(&f[0]) == "AxRegProducto").expect("AxRegProducto");
    assert_eq!((texto(&producto[3]), texto(&producto[4]), texto(&producto[5])), ("Producto".into(), "[ProductCode]".into(), "AxRegistro".into()));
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
