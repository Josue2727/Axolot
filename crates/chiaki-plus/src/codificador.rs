// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Con qué GPU codificar los videos que arma Axolot (partida comprimida, versiones TikTok y
//! YouTube, resumen y mejores momentos): el codificador de la GPU en uso.
//!
//! Antes era siempre AMD AMF. En un PC con una NVIDIA y gráficos AMD integrados (Ryzen), AMF
//! corría en la integrada (más lenta, peor calidad y sin AV1 en las RDNA 2) en vez de NVENC.
//! Ahora: NVIDIA → NVENC; AMD → AMF; otra → AMF como antes (si falla, la CPU).

use std::sync::OnceLock;

/// Fabricante de la GPU en uso (la de alto rendimiento, ver `chiaki_nvidia::adaptador`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gpu {
    /// NVENC.
    Nvidia,
    /// AMF.
    Amd,
    /// Intel o sin GPU: se intenta AMF como siempre y, si falla, la CPU.
    Otra,
}

/// La GPU en uso (se mira una vez por proceso). En las pruebas de este crate, AMD: así sus
/// resultados no dependen de la GPU de la máquina (las de aquí la pasan explícita).
pub fn gpu() -> Gpu {
    if cfg!(test) {
        return Gpu::Amd;
    }
    static G: OnceLock<Gpu> = OnceLock::new();
    *G.get_or_init(|| {
        let g = match chiaki_nvidia::adaptador::preferido() {
            Some(a) if a.es_nvidia() => Gpu::Nvidia,
            Some(a) if a.es_amd() => Gpu::Amd,
            _ => Gpu::Otra,
        };
        tracing::info!("plus: videos con el codificador de la GPU: {g:?}");
        g
    })
}

/// H.264 por hardware a `medio` Mb/s de media, `maximo` de tope y `bufer` de búfer (`None` =
/// sin búfer explícito).
pub fn h264(
    gpu: Gpu,
    medio: &'static str,
    maximo: &'static str,
    bufer: Option<&'static str>,
) -> Vec<&'static str> {
    let mut v = match gpu {
        // P6 + afinado de calidad + AQ espacial: el equivalente de «quality» de AMF.
        Gpu::Nvidia => vec![
            "-c:v",
            "h264_nvenc",
            "-preset",
            "p6",
            "-tune",
            "hq",
            "-rc",
            "vbr",
            "-spatial-aq",
            "1",
        ],
        Gpu::Amd | Gpu::Otra => vec!["-c:v", "h264_amf", "-quality", "quality", "-rc", "vbr_peak"],
    };
    v.extend(["-b:v", medio, "-maxrate", maximo]);
    if let Some(b) = bufer {
        v.extend(["-bufsize", b]);
    }
    v
}

/// Nivel de calidad de NVENC (`-cq`, más bajo = mejor) equivalente a un nivel QVBR de AMF
/// (más alto = mejor). Calibrado en una RTX 5070 Ti: ver `pruebas`.
pub fn cq_nvenc(nivel_qvbr: u32) -> u32 {
    (55u32.saturating_sub(nivel_qvbr)).clamp(18, 45)
}

/// AV1 por hardware con calidad constante (`nivel` QVBR de AMF) y tope de bitrate, para la
/// partida comprimida.
pub fn av1_calidad(gpu: Gpu, nivel: u32, tope: &str, bufer: &str) -> Vec<String> {
    let s = |x: &str| x.to_owned();
    match gpu {
        Gpu::Nvidia => vec![
            s("-c:v"),
            s("av1_nvenc"),
            s("-preset"),
            s("p6"),
            s("-tune"),
            s("hq"),
            s("-rc"),
            s("vbr"),
            s("-cq"),
            cq_nvenc(nivel).to_string(),
            s("-b:v"),
            s("0"),
            s("-spatial-aq"),
            s("1"),
            s("-maxrate"),
            s(tope),
            s("-bufsize"),
            s(bufer),
        ],
        Gpu::Amd | Gpu::Otra => vec![
            s("-c:v"),
            s("av1_amf"),
            s("-usage"),
            s("transcoding"),
            s("-quality"),
            s("quality"),
            s("-rc"),
            s("qvbr"),
            s("-qvbr_quality_level"),
            nivel.to_string(),
            s("-b:v"),
            s("6M"),
            s("-maxrate"),
            s(tope),
            s("-bufsize"),
            s(bufer),
        ],
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn h264_segun_la_gpu() {
        let nv = h264(Gpu::Nvidia, "20M", "30M", Some("40M")).join(" ");
        assert!(nv.starts_with("-c:v h264_nvenc"), "{nv}");
        assert!(nv.ends_with("-b:v 20M -maxrate 30M -bufsize 40M"), "{nv}");
        let amd = h264(Gpu::Amd, "16M", "24M", None).join(" ");
        assert_eq!(
            amd,
            "-c:v h264_amf -quality quality -rc vbr_peak -b:v 16M -maxrate 24M"
        );
        assert!(h264(Gpu::Otra, "1M", "2M", None).contains(&"h264_amf"));
    }

    #[test]
    fn av1_segun_la_gpu() {
        let nv = av1_calidad(Gpu::Nvidia, 20, "9000k", "18000k").join(" ");
        assert!(nv.contains("-c:v av1_nvenc") && nv.contains("-cq 35") && nv.contains("-b:v 0"));
        assert!(nv.contains("-maxrate 9000k -bufsize 18000k"));
        let amd = av1_calidad(Gpu::Amd, 24, "9000k", "18000k").join(" ");
        assert!(amd.contains("-c:v av1_amf") && amd.contains("-qvbr_quality_level 24"));
    }

    #[test]
    fn cq_mas_bajo_es_mejor() {
        // Más calidad en AMF (nivel alto) = cq más bajo en NVENC, dentro de 18..45.
        assert!(cq_nvenc(28) < cq_nvenc(24) && cq_nvenc(24) < cq_nvenc(20));
        assert_eq!(cq_nvenc(0), 45);
        assert_eq!(cq_nvenc(60), 18);
    }
}
