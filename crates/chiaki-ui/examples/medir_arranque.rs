//! Extra: mide por partes lo que hace Axolot al arrancar, sin abrir ventanas, sin conectarse a
//! ninguna consola y sin tocar los datos del usuario (usa un `settings.ini` inventado en una
//! carpeta temporal).
//!
//! Cada línea sale como `fase<TAB>ms` para poder juntar varias corridas. Lo que se calcula una
//! vez por proceso (traducciones, resumen de la GPU) solo se puede medir una vez por corrida:
//! para estadísticas, correr el ejemplo varias veces.
//!
//! Uso: `cargo run --release -p chiaki-ui --example medir_arranque`

use std::path::{Path, PathBuf};
use std::time::Instant;

use gpui::AssetSource as _;

fn main() {
    let carpeta = std::env::temp_dir().join(format!("axolot-medir-{}", std::process::id()));
    std::fs::create_dir_all(&carpeta).expect("carpeta temporal");
    escribir_ajustes_de_prueba(&carpeta);
    // Antes de cualquier `base_path()`: así nada lee ni escribe los datos de verdad.
    chiaki_settings::app_paths::set_base_override(Some(carpeta.clone()));

    let mut m = Medidas::default();

    // --- Lo que hace `main` y `chiaki_ui::run` antes de la ventana, en el mismo orden ---
    let idioma = m.medir("settings: open (main, language)", || {
        chiaki_settings::Settings::open(None)
            .map(|s| s.plus_idioma())
            .unwrap_or_default()
    });
    m.medir("i18n: first use (parse translations)", || {
        chiaki_i18n::usar(&idioma)
    });
    m.medir("i18n: t!() after load", || {
        std::hint::black_box(chiaki_i18n::t!("home.title"));
    });
    m.medir("i18n: all languages listed", || {
        std::hint::black_box(chiaki_i18n::idiomas().len());
    });
    m.medir("settings: peek log_verbose", || {
        chiaki_settings::Settings::peek_log_verbose(None)
    });
    m.medir("tracing: init", || chiaki_ui::init_tracing(false));
    let mut ajustes = m.medir("settings: open (run)", || {
        chiaki_settings::Settings::open(None).expect("ajustes de prueba")
    });
    m.medir("gpu: summary (DXGI + RTX probe)", || {
        std::hint::black_box(chiaki_nvidia::resumen::resumen());
    });
    m.medir("gpu: one more DXGI adapter list", || {
        std::hint::black_box(chiaki_nvidia::adaptador::adaptadores());
    });
    m.medir("pc: detect (D3D11 video device, display, network)", || {
        std::hint::black_box(chiaki_equipo::detectar());
    });
    m.medir("pc: detect again (GPU cached)", || {
        std::hint::black_box(chiaki_equipo::detectar());
    });
    m.medir("whisper: available? (opens settings again)", || {
        std::hint::black_box(chiaki_plus::subtitulos::disponible());
    });
    m.medir("pc: recommend + apply", || {
        let e = chiaki_equipo::detectar();
        let r = chiaki_equipo::recomendar(&e, &chiaki_equipo::Actual::de(&ajustes));
        chiaki_equipo::aplicar(&mut ajustes, &r, false);
    });
    m.medir("performance: apply (EcoQoS, CPU sets, timer)", || {
        std::hint::black_box(chiaki_plus::rendimiento::aplicar());
    });

    // --- Lo que pide Ajustes › Extras cada vez que se dibuja ---
    m.medir("obs: installed? (registry + files)", || {
        std::hint::black_box(chiaki_plus::obs::instalado());
    });
    m.medir("obs: profile (reads basic.ini)", || {
        std::hint::black_box(chiaki_plus::obs::perfil().is_some());
    });
    m.medir("ffmpeg.exe: search PATH", || {
        std::hint::black_box(chiaki_plus::vertical::ffmpeg());
    });
    // --- Lo que pide Ajustes › Video cada vez que se dibuja ---
    m.medir("nvcuda.dll: load + unload (VSR status)", || {
        std::hint::black_box(chiaki_media::vsr::cuda_available());
    });
    m.medir("nvcuda.dll: load + unload again", || {
        std::hint::black_box(chiaki_media::vsr::cuda_available());
    });
    m.medir("VSR SDK folder: search", || {
        std::hint::black_box(chiaki_media::vsr::sdk_dir_resolvable(None));
    });

    // --- Imágenes: gpui las decodifica en su ejecutor de fondo ---
    let mut total_png = 0.0;
    for (ruta, bytes) in chiaki_ui::icons::IMAGES {
        let nombre = Path::new(ruta)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        total_png += m.medir_ms(&format!("png: decode {nombre}"), || decodificar_png(bytes));
    }
    m.anotar("png: all, one after another", total_png);
    m.medir("png: all, in parallel threads", || {
        std::thread::scope(|s| {
            for (_, bytes) in chiaki_ui::icons::IMAGES {
                s.spawn(move || decodificar_png(bytes));
            }
        });
    });

    let tema = &chiaki_settings::temas::TEMAS[0];
    let pelaje = &chiaki_ui::mascota::PELAJES[0];
    for (pose, ancho, alto, que) in [
        (chiaki_ui::mascota::Pose::Cabeza, 64, 42, "sidebar head"),
        (chiaki_ui::mascota::Pose::Cuerpo, 190, 170, "home hero"),
    ] {
        let svg = m.medir(&format!("svg: build axolotl {que}"), || {
            chiaki_ui::mascota::svg(pose, tema, pelaje, ancho, alto)
        });
        m.medir(&format!("svg: rasterize axolotl {que} (x2)"), || {
            rasterizar(&svg, 2.0)
        });
    }
    let consola = m.medir("svg: build console tile", || {
        chiaki_ui::icons::IconAssets
            .load(&format!("consolas/ps5/{}/78x112.svg", tema.id))
            .ok()
            .flatten()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    });
    if !consola.is_empty() {
        m.medir("svg: rasterize console tile (x2)", || {
            rasterizar(&consola, 2.0)
        });
    }

    // --- «Jugar PS5» (`--jugar`): ¿hay capturadora? Solo la busca, no la abre ---
    #[cfg(windows)]
    m.medir("capture card: look for one (Media Foundation)", || {
        std::hint::black_box(chiaki_captura::hay_capturadora());
    });

    // --- Al empezar una sesión (no al abrir la app) ---
    if std::env::var_os("CHIAKI_FFMPEG_DIR").is_some() {
        m.medir("ffmpeg: load DLLs", || {
            std::hint::black_box(chiaki_media::ffmpeg::init().is_ok());
        });
    }
    if std::env::var_os("CHIAKI_OPUS_DIR").is_some() {
        m.medir("opus: load DLL", || {
            std::hint::black_box(chiaki_media::opus::init().is_ok());
        });
    }

    m.imprimir();
    let _ = std::fs::remove_dir_all(&carpeta);
}

#[derive(Default)]
struct Medidas(Vec<(String, f64)>);

impl Medidas {
    fn medir<T>(&mut self, nombre: &str, f: impl FnOnce() -> T) -> T {
        let t = Instant::now();
        let r = f();
        self.anotar(nombre, t.elapsed().as_secs_f64() * 1000.0);
        r
    }

    fn medir_ms<T>(&mut self, nombre: &str, f: impl FnOnce() -> T) -> f64 {
        let t = Instant::now();
        std::hint::black_box(f());
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        self.anotar(nombre, ms);
        ms
    }

    fn anotar(&mut self, nombre: &str, ms: f64) {
        self.0.push((nombre.to_owned(), ms));
    }

    fn imprimir(&self) {
        for (n, ms) in &self.0 {
            println!("{n}\t{ms:.2}");
        }
    }
}

/// PNG → RGBA8 → BGRA, como hace gpui con `img()`.
fn decodificar_png(bytes: &[u8]) -> usize {
    let mut d = png::Decoder::new(bytes);
    d.set_transformations(png::Transformations::EXPAND);
    let mut lector = d.read_info().expect("PNG válido");
    let mut buf = vec![0; lector.output_buffer_size()];
    let info = lector.next_frame(&mut buf).expect("cuadro PNG");
    for px in buf[..info.buffer_size()].as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    info.buffer_size()
}

/// SVG → mapa de píxeles con resvg, a `escala` × su tamaño (gpui usa 2).
fn rasterizar(svg: &str, escala: f32) -> usize {
    let arbol =
        resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).expect("SVG válido");
    let t = arbol.size();
    let mut px =
        resvg::tiny_skia::Pixmap::new((t.width() * escala) as u32, (t.height() * escala) as u32)
            .expect("tamaño válido");
    resvg::render(
        &arbol,
        resvg::tiny_skia::Transform::from_scale(escala, escala),
        &mut px.as_mut(),
    );
    px.data().len()
}

/// Un `settings.ini` inventado del tamaño de uno usado de verdad (ajustes, dos consolas
/// registradas con claves al azar y un mapa de mando). Ningún valor es real.
fn escribir_ajustes_de_prueba(carpeta: &Path) {
    use std::fmt::Write as _;
    let mut s = String::from("[General]\nversion=2\n\n[settings]\n");
    for (k, v) in [
        ("auto_discovery", "false"),
        ("log_verbose", "false"),
        ("resolution", "1080"),
        ("fps", "60"),
        ("codec", "h265"),
        ("bitrate_local", "0"),
        ("window_type", "1"),
        ("nv_rtx_vsr", "false"),
        ("nv_rtx_hdr", "false"),
        ("amd_vsr", "false"),
    ] {
        let _ = writeln!(s, "{k}={v}");
    }
    for i in 0..120 {
        let _ = writeln!(s, "relleno_{i}=valor-inventado-{i}");
    }
    s.push_str("\n[plus]\nidioma=es-419\ntema=vice\nfondo=swoosh\n");
    s.push_str("\n[registered_hosts]\n");
    for n in 1..=2 {
        for (k, v) in [
            ("server_nickname", format!("PS5-{n}23")),
            ("server_mac", "@ByteArray(\\0\\x11\\\"3DU)".to_owned()),
            ("target", "1000100".to_owned()),
            (
                "rp_regist_key",
                "@ByteArray(00000000000000000000000000000000)".to_owned(),
            ),
            ("rp_key", "@ByteArray(0123456789abcdef)".to_owned()),
        ] {
            let _ = writeln!(s, "{n}\\{k}={v}");
        }
    }
    s.push_str("size=2\n");
    std::fs::write(carpeta.join("settings.ini"), s).expect("settings.ini de prueba");
    let _ = std::fs::create_dir_all(PathBuf::from(carpeta).join("log"));
}
