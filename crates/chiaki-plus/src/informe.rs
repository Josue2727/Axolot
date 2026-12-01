// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: informe de rendimiento (menú rápido → «Informe de rendimiento», 3, 5 o 10 minutos):
//! con lo que anotó [`chiaki_media::medicion`] arma una página HTML suelta (sin scripts ni nada
//! de internet) con los FPS, el 1 % y el 0,1 % más lentos, el tiempo entre imágenes, los
//! tirones, la espera hasta mostrarse, dos gráficos y las marcas de F10. Se guarda en
//! `…\Informes`, al lado de TikTok y YouTube (ver [`crate::carpetas`]).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chiaki_i18n::t;
use chiaki_media::medicion::{reloj, Medicion};

/// Un tirón: el intervalo pasa del doble de la mediana (y de la mediana + 4 ms).
const TIRON_VECES: f64 = 2.0;
const TIRON_MINIMO_MS: f64 = 4.0;
/// Cuántos tirones se listan.
const PEORES: usize = 10;
/// Columnas del gráfico de tiempos (cada una muestra el peor intervalo de su tramo).
const COLUMNAS: usize = 600;

/// Promedio, mediana, P95, P99 y máximo, en milisegundos.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cifras {
    pub medio: f64,
    pub mediana: f64,
    pub p95: f64,
    pub p99: f64,
    pub maximo: f64,
}

impl Cifras {
    fn de(v: &mut [f64]) -> Option<Cifras> {
        if v.is_empty() {
            return None;
        }
        v.sort_by(f64::total_cmp);
        let p = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
        Some(Cifras {
            medio: v.iter().sum::<f64>() / v.len() as f64,
            mediana: p(0.5),
            p95: p(0.95),
            p99: p(0.99),
            maximo: v[v.len() - 1],
        })
    }
}

/// Lo que dice el informe.
#[derive(Debug, Clone, PartialEq)]
pub struct Resumen {
    pub imagenes: usize,
    pub fps_medio: f64,
    /// FPS del 1 % de los intervalos más largos (promedio de esos intervalos).
    pub fps_bajo_1: f64,
    pub fps_bajo_01: f64,
    /// Tiempo entre imágenes.
    pub ms: Cifras,
    /// Espera desde que llegó hasta que se mostró (si el visor la sabe).
    pub espera: Option<Cifras>,
    pub tirones: usize,
    /// Los tirones más largos: (cuándo, ms), del más largo al más corto.
    pub peores: Vec<(Duration, f64)>,
}

/// `None` si hubo menos de 2 imágenes.
pub fn resumir(m: &Medicion) -> Option<Resumen> {
    let c = &m.cuadros;
    if c.len() < 2 {
        return None;
    }
    let intervalos: Vec<(u32, f64)> = c
        .windows(2)
        .map(|w| (w[1].t_us, f64::from(w[1].t_us.saturating_sub(w[0].t_us)) / 1000.0))
        .collect();
    let mut ms: Vec<f64> = intervalos.iter().map(|&(_, d)| d).collect();
    let cifras = Cifras::de(&mut ms)?;
    // `ms` quedó ordenado: los más largos al final.
    let bajo = |fraccion: f64| {
        let n = ((ms.len() as f64 * fraccion).ceil() as usize).clamp(1, ms.len());
        let medio = ms[ms.len() - n..].iter().sum::<f64>() / n as f64;
        if medio > 0.0 { 1000.0 / medio } else { 0.0 }
    };
    let total_s = f64::from(c[c.len() - 1].t_us.saturating_sub(c[0].t_us)) / 1e6;
    let umbral = (cifras.mediana * TIRON_VECES).max(cifras.mediana + TIRON_MINIMO_MS);
    let mut tirones: Vec<(Duration, f64)> = intervalos
        .iter()
        .filter(|&&(_, d)| d > umbral)
        .map(|&(t, d)| (Duration::from_micros(u64::from(t)), d))
        .collect();
    let n_tirones = tirones.len();
    tirones.sort_by(|a, b| b.1.total_cmp(&a.1));
    tirones.truncate(PEORES);
    let mut espera: Vec<f64> = c
        .iter()
        .filter_map(|x| x.espera_us)
        .map(|e| f64::from(e) / 1000.0)
        .collect();
    Some(Resumen {
        imagenes: c.len(),
        fps_medio: if total_s > 0.0 {
            (c.len() - 1) as f64 / total_s
        } else {
            0.0
        },
        fps_bajo_1: bajo(0.01),
        fps_bajo_01: bajo(0.001),
        ms: cifras,
        espera: Cifras::de(&mut espera),
        tirones: n_tirones,
        peores: tirones,
    })
}

/// Texto seguro dentro del HTML.
fn escapar(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(ch),
        }
    }
    o
}

fn uno(v: f64) -> String {
    format!("{v:.1}")
}

/// Un tope «redondo» para el eje (10, 20, 25, 50, 100…).
fn tope_redondo(v: f64) -> f64 {
    let mut base = 1.0;
    while base * 10.0 < v {
        base *= 10.0;
    }
    [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .map(|k| k * base)
        .find(|x| *x >= v)
        .unwrap_or(base * 10.0)
}

const ANCHO: f64 = 1000.0;
const ALTO: f64 = 220.0;
const MARGEN_IZQ: f64 = 44.0;
const MARGEN_ABAJO: f64 = 22.0;

/// Ejes, líneas guía y marcas de un gráfico; `y_max` en las unidades de `y`.
fn marco(svg: &mut String, y_max: f64, duracion: f64, marcas: &[Duration]) {
    let alto = ALTO - MARGEN_ABAJO;
    for i in 0..=4 {
        let v = y_max * f64::from(i) / 4.0;
        let y = alto - alto * f64::from(i) / 4.0;
        let _ = write!(
            svg,
            "<line class=\"guia\" x1=\"{MARGEN_IZQ}\" x2=\"{ANCHO}\" y1=\"{y:.1}\" y2=\"{y:.1}\"/>\
             <text class=\"eje\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            MARGEN_IZQ - 6.0,
            y + 4.0,
            if y_max >= 20.0 { format!("{v:.0}") } else { uno(v) }
        );
    }
    let pasos = 5;
    for i in 0..=pasos {
        let s = duracion * f64::from(i) / f64::from(pasos);
        let x = MARGEN_IZQ + (ANCHO - MARGEN_IZQ) * f64::from(i) / f64::from(pasos);
        let ancla = match i {
            0 => "start",
            i if i == pasos => "end",
            _ => "middle",
        };
        let _ = write!(
            svg,
            "<text class=\"eje\" x=\"{x:.1}\" y=\"{:.1}\" text-anchor=\"{ancla}\">{}</text>",
            ALTO - 4.0,
            reloj(Duration::from_secs_f64(s))
        );
    }
    for (i, m) in marcas.iter().enumerate() {
        let x = MARGEN_IZQ + (ANCHO - MARGEN_IZQ) * (m.as_secs_f64() / duracion).min(1.0);
        let _ = write!(
            svg,
            "<line class=\"marca\" x1=\"{x:.1}\" x2=\"{x:.1}\" y1=\"0\" y2=\"{alto:.1}\"/>\
             <text class=\"marca-n\" x=\"{:.1}\" y=\"12\">{}</text>",
            x + 3.0,
            i + 1
        );
    }
}

fn svg_abrir(titulo: &str) -> String {
    format!(
        "<svg viewBox=\"0 0 {ANCHO} {ALTO}\" role=\"img\" aria-label=\"{}\">",
        escapar(titulo)
    )
}

/// Tiempo entre imágenes: el peor intervalo de cada columna (así no se esconde ningún tirón).
fn grafico_tiempos(m: &Medicion, r: &Resumen) -> String {
    let titulo = t!("informe.grafico_tiempos");
    let duracion = m.duracion.as_secs_f64().max(1.0);
    let y_max = tope_redondo((r.ms.p99 * 1.5).max(r.ms.mediana * 2.5).min(250.0));
    let mut col = vec![None::<f64>; COLUMNAS];
    for w in m.cuadros.windows(2) {
        let t = f64::from(w[1].t_us) / 1e6;
        let i = ((t / duracion) * COLUMNAS as f64) as usize;
        let d = f64::from(w[1].t_us.saturating_sub(w[0].t_us)) / 1000.0;
        if let Some(c) = col.get_mut(i.min(COLUMNAS - 1)) {
            *c = Some(c.map_or(d, |x: f64| x.max(d)));
        }
    }
    let alto = ALTO - MARGEN_ABAJO;
    let mut svg = svg_abrir(titulo);
    marco(&mut svg, y_max, duracion, &m.marcas);
    let y_med = alto - alto * (r.ms.mediana / y_max).min(1.0);
    let _ = write!(
        svg,
        "<line class=\"mediana\" x1=\"{MARGEN_IZQ}\" x2=\"{ANCHO}\" y1=\"{y_med:.1}\" \
         y2=\"{y_med:.1}\"/><polyline class=\"serie\" points=\""
    );
    for (i, c) in col.iter().enumerate() {
        if let Some(d) = c {
            let x = MARGEN_IZQ + (ANCHO - MARGEN_IZQ) * (i as f64 + 0.5) / COLUMNAS as f64;
            let y = alto - alto * (d / y_max).min(1.0);
            let _ = write!(svg, "{x:.1},{y:.1} ");
        }
    }
    svg.push_str("\"/></svg>");
    svg
}

/// FPS de cada segundo.
fn grafico_fps(m: &Medicion) -> String {
    let titulo = t!("informe.grafico_fps");
    let segundos = m.duracion.as_secs().max(1) as usize;
    let mut por_segundo = vec![0u32; segundos];
    for c in &m.cuadros {
        let s = (c.t_us / 1_000_000) as usize;
        if let Some(n) = por_segundo.get_mut(s) {
            *n += 1;
        }
    }
    let y_max = tope_redondo(f64::from(*por_segundo.iter().max().unwrap_or(&1)).max(30.0) * 1.1);
    let alto = ALTO - MARGEN_ABAJO;
    let mut svg = svg_abrir(titulo);
    marco(&mut svg, y_max, segundos as f64, &m.marcas);
    svg.push_str("<polyline class=\"serie\" points=\"");
    for (i, n) in por_segundo.iter().enumerate() {
        let x = MARGEN_IZQ + (ANCHO - MARGEN_IZQ) * (i as f64 + 0.5) / segundos as f64;
        let y = alto - alto * (f64::from(*n) / y_max).min(1.0);
        let _ = write!(svg, "{x:.1},{y:.1} ");
    }
    svg.push_str("\"/></svg>");
    svg
}

fn tabla_cifras(svg: &mut String, c: &Cifras) {
    let _ = write!(
        svg,
        "<table><tr><th>{}</th><th>{}</th><th>P95</th><th>P99</th><th>{}</th></tr>\
         <tr><td>{} ms</td><td>{} ms</td><td>{} ms</td><td>{} ms</td><td>{} ms</td></tr></table>",
        t!("informe.promedio"),
        t!("informe.mediana"),
        t!("informe.maximo"),
        uno(c.medio),
        uno(c.mediana),
        uno(c.p95),
        uno(c.p99),
        uno(c.maximo)
    );
}

const ESTILO: &str = "\
:root{--fondo:#f6f7f9;--tarjeta:#fff;--texto:#1d2330;--suave:#5b6474;--linea:#d9dde4;\
--serie:#2f6fde;--marca:#d9480f;--mediana:#2b8a3e}\
@media (prefers-color-scheme:dark){:root{--fondo:#14171c;--tarjeta:#1d2129;--texto:#e7eaf0;\
--suave:#9aa3b2;--linea:#323846;--serie:#6ea8ff;--marca:#ff8a4c;--mediana:#69db7c}}\
*{box-sizing:border-box}body{margin:0;padding:24px 16px;background:var(--fondo);\
color:var(--texto);font:15px/1.5 system-ui,-apple-system,'Segoe UI',sans-serif}\
main{max-width:1040px;margin:0 auto}h1{font-size:24px;margin:0 0 4px}\
h2{font-size:16px;margin:0 0 10px}p.sub{color:var(--suave);margin:0 0 20px}\
section{background:var(--tarjeta);border:1px solid var(--linea);border-radius:10px;\
padding:16px;margin:0 0 16px}.cifras{display:grid;\
grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:12px;background:none;border:0;\
padding:0}.cifra{background:var(--tarjeta);border:1px solid var(--linea);border-radius:10px;\
padding:12px 14px}.cifra b{display:block;font-size:24px;font-variant-numeric:tabular-nums}\
.cifra span{color:var(--suave);font-size:13px}svg{width:100%;height:auto;display:block}\
.guia{stroke:var(--linea);stroke-width:1}.eje{fill:var(--suave);font-size:11px}\
.serie{fill:none;stroke:var(--serie);stroke-width:1.5;vector-effect:non-scaling-stroke}\
.mediana{stroke:var(--mediana);stroke-dasharray:4 4;vector-effect:non-scaling-stroke}\
.marca{stroke:var(--marca);stroke-width:1.5;vector-effect:non-scaling-stroke}\
.marca-n{fill:var(--marca);font-size:12px;font-weight:600}\
table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}\
th,td{text-align:left;padding:6px 8px;border-bottom:1px solid var(--linea)}\
th{color:var(--suave);font-weight:600;font-size:13px}p.nota{color:var(--suave);margin:8px 0 0;\
font-size:13px}footer{color:var(--suave);font-size:13px;text-align:center;margin-top:20px}";

/// La página entera. `fecha` ya formateada («2026-12-01 14:03»).
pub fn html(m: &Medicion, fecha: &str) -> String {
    let idioma = chiaki_i18n::actual();
    let dir = if chiaki_i18n::es_rtl(idioma.id) {
        "rtl"
    } else {
        "ltr"
    };
    let titulo = t!("informe.titulo");
    let mut h = format!(
        "<!doctype html><html lang=\"{}\" dir=\"{dir}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>{} · {}</title><style>{ESTILO}</style></head><body><main>\
         <h1>{}</h1><p class=\"sub\">{} · {} · {}</p>",
        escapar(idioma.id),
        escapar(titulo),
        escapar(fecha),
        escapar(titulo),
        escapar(&m.origen),
        escapar(fecha),
        reloj(m.duracion)
    );
    let Some(r) = resumir(m) else {
        let _ = write!(
            h,
            "<section><p>{}</p></section></main></body></html>",
            escapar(t!("informe.sin_datos"))
        );
        return h;
    };
    let cifra = |h: &mut String, valor: String, texto: &str| {
        let _ = write!(
            h,
            "<div class=\"cifra\"><b>{valor}</b><span>{}</span></div>",
            escapar(texto)
        );
    };
    h.push_str("<section class=\"cifras\">");
    cifra(&mut h, uno(r.fps_medio), t!("informe.fps_medio"));
    cifra(&mut h, uno(r.fps_bajo_1), t!("informe.fps_bajo_1"));
    cifra(&mut h, uno(r.fps_bajo_01), t!("informe.fps_bajo_01"));
    cifra(&mut h, r.tirones.to_string(), t!("informe.tirones"));
    if let Some(e) = &r.espera {
        cifra(&mut h, format!("{} ms", uno(e.medio)), t!("informe.espera"));
    }
    cifra(&mut h, r.imagenes.to_string(), t!("informe.imagenes"));
    h.push_str("</section>");

    let _ = write!(
        h,
        "<section><h2>{}</h2>{}<p class=\"nota\">{}</p></section>",
        escapar(t!("informe.grafico_tiempos")),
        grafico_tiempos(m, &r),
        escapar(t!("informe.grafico_tiempos_nota"))
    );
    let _ = write!(
        h,
        "<section><h2>{}</h2>{}</section>",
        escapar(t!("informe.grafico_fps")),
        grafico_fps(m)
    );
    let _ = write!(h, "<section><h2>{}</h2>", escapar(t!("informe.entre_imagenes")));
    tabla_cifras(&mut h, &r.ms);
    let _ = write!(
        h,
        "<p class=\"nota\">{}</p></section>",
        escapar(t!("informe.tirones_desc"))
    );
    if let Some(e) = &r.espera {
        let _ = write!(h, "<section><h2>{}</h2>", escapar(t!("informe.espera")));
        tabla_cifras(&mut h, e);
        let _ = write!(
            h,
            "<p class=\"nota\">{}</p></section>",
            escapar(t!("informe.espera_desc"))
        );
    }
    if !r.peores.is_empty() {
        let _ = write!(
            h,
            "<section><h2>{}</h2><table><tr><th>{}</th><th>ms</th></tr>",
            escapar(t!("informe.peores")),
            escapar(t!("informe.momento"))
        );
        for (t, d) in &r.peores {
            let _ = write!(h, "<tr><td>{}</td><td>{}</td></tr>", reloj(*t), uno(*d));
        }
        h.push_str("</table></section>");
    }
    let _ = write!(h, "<section><h2>{}</h2>", escapar(t!("informe.marcas")));
    if m.marcas.is_empty() {
        let _ = write!(h, "<p class=\"nota\">{}</p>", escapar(t!("informe.sin_marcas")));
    } else {
        h.push_str("<table>");
        for (i, t) in m.marcas.iter().enumerate() {
            let _ = write!(
                h,
                "<tr><td>{}</td><td>{}</td></tr>",
                escapar(&t!("informe.marca_n", n = i + 1)),
                reloj(*t)
            );
        }
        h.push_str("</table>");
    }
    let _ = write!(
        h,
        "</section><footer>{}</footer></main></body></html>",
        escapar(t!("informe.pie"))
    );
    h
}

/// Carpeta de los informes: `Informes`, al lado de TikTok y YouTube.
pub fn carpeta() -> PathBuf {
    crate::carpetas::base().join("Informes")
}

/// Escribe el informe en `carpeta` (la crea si falta) y devuelve la ruta.
pub fn guardar(m: &Medicion, carpeta: &Path) -> std::io::Result<PathBuf> {
    let (anio, mes, dia, h, mi, s) = crate::clips::ahora_local();
    let fecha = format!("{anio:04}-{mes:02}-{dia:02} {h:02}:{mi:02}");
    std::fs::create_dir_all(carpeta)?;
    let nombre = crate::clips::limpiar_nombre(t!("informe.titulo"));
    let ruta = crate::clips::ruta_libre(carpeta.join(format!(
        "{nombre} {anio:04}-{mes:02}-{dia:02} {h:02}-{mi:02}-{s:02}.html"
    )));
    std::fs::write(&ruta, html(m, &fecha))?;
    tracing::info!(
        "informe: saved ({} frames, {} s)",
        m.cuadros.len(),
        m.duracion.as_secs()
    );
    Ok(ruta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chiaki_media::medicion::Cuadro;
    use std::time::SystemTime;

    /// 60 fps durante 10 s con un tirón de 100 ms a los 5 s y la espera conocida.
    fn medicion() -> Medicion {
        let mut cuadros = Vec::new();
        let mut t = 0u32;
        while t < 10_000_000 {
            cuadros.push(Cuadro {
                t_us: t,
                espera_us: Some(4_000),
            });
            t += if (5_000_000..5_016_667).contains(&t) {
                100_000
            } else {
                16_667
            };
        }
        Medicion {
            comienzo: SystemTime::now(),
            duracion: Duration::from_secs(10),
            pedida: Duration::from_secs(10),
            origen: "Capturadora · <PS5> & \"60\"".into(),
            cuadros,
            marcas: vec![Duration::from_secs(5)],
        }
    }

    #[test]
    fn resume() {
        let r = resumir(&medicion()).unwrap();
        assert!((r.fps_medio - 59.5).abs() < 1.0, "{}", r.fps_medio);
        assert!((r.ms.mediana - 16.667).abs() < 0.01);
        assert!((r.ms.maximo - 100.0).abs() < 0.01);
        assert_eq!(r.tirones, 1);
        assert_eq!(r.peores.len(), 1);
        assert_eq!(r.peores[0].0.as_secs(), 5);
        // El 0,1 % más lento es el tirón (10 fps); el 1 %, un promedio con él.
        assert!((r.fps_bajo_01 - 10.0).abs() < 0.1, "{}", r.fps_bajo_01);
        assert!(r.fps_bajo_1 < 59.0 && r.fps_bajo_1 > 10.0, "{}", r.fps_bajo_1);
        assert!((r.espera.unwrap().medio - 4.0).abs() < 1e-9);
        let mut m = medicion();
        m.cuadros.truncate(1);
        assert_eq!(resumir(&m), None);
    }

    #[test]
    fn pagina() {
        let m = medicion();
        let h = html(&m, "2026-12-01 14:03");
        assert!(h.starts_with("<!doctype html>"));
        assert!(h.contains("Capturadora · &lt;PS5&gt; &amp; &quot;60&quot;"));
        assert!(!h.contains("<PS5>"));
        assert!(!h.contains("<script"));
        assert!(!h.contains("http"), "nada de internet");
        assert_eq!(h.matches("<svg").count(), 2);
        assert_eq!(h.matches("class=\"marca\"").count(), 2);
        assert!(h.ends_with("</html>"));
        let mut vacia = medicion();
        vacia.cuadros.clear();
        assert!(html(&vacia, "x").contains(&escapar(t!("informe.sin_datos"))));
    }

    #[test]
    fn guarda_sin_pisar() {
        let dir = std::env::temp_dir().join(format!("axolot-informe-{}", std::process::id()));
        let m = medicion();
        let a = guardar(&m, &dir).unwrap();
        let b = guardar(&m, &dir).unwrap();
        assert_ne!(a, b);
        assert!(std::fs::read_to_string(&a).unwrap().contains("<svg"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Guarda un informe de muestra para mirarlo: `CHIAKI_PRUEBA_INFORME=carpeta` (y, si se
    /// quiere, `CHIAKI_PRUEBA_IDIOMA=es-419`). Sin la carpeta no hace nada.
    #[test]
    #[ignore]
    fn guarda_muestra() {
        let Ok(carpeta) = std::env::var("CHIAKI_PRUEBA_INFORME") else {
            eprintln!("sin CHIAKI_PRUEBA_INFORME: no se guarda nada");
            return;
        };
        if let Ok(idioma) = std::env::var("CHIAKI_PRUEBA_IDIOMA") {
            chiaki_i18n::usar(&idioma);
        }
        let mut m = medicion();
        m.origen = "Capturadora · PS5 · 1920x1080 60 fps".into();
        m.marcas.push(Duration::from_secs(8));
        eprintln!("{}", guardar(&m, Path::new(&carpeta)).unwrap().display());
    }

    #[test]
    fn topes() {
        assert_eq!(tope_redondo(17.0), 20.0);
        assert_eq!(tope_redondo(33.4), 50.0);
        assert_eq!(tope_redondo(66.0), 100.0);
        assert_eq!(tope_redondo(120.0), 200.0);
        assert_eq!(tope_redondo(5.0), 5.0);
    }
}
