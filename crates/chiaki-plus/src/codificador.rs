// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Con qué GPU codificar los videos que arma Axolot (partida comprimida, versiones TikTok y
//! YouTube, resumen y mejores momentos): el codificador de la GPU en uso.
//!
//! Antes era siempre AMD AMF. En un PC con una NVIDIA y gráficos AMD integrados (Ryzen), AMF
//! corría en la integrada (más lenta, peor calidad y sin AV1 en las RDNA 2) en vez de NVENC.
//! Ahora: NVIDIA → NVENC; AMD → AMF; Intel → Quick Sync (QSV); otra → AMF como antes. Si el
//! de la GPU falla, la CPU (libx264); la partida comprimida prueba AV1 y luego HEVC, y si
//! ninguno va se queda como estaba.

use std::sync::OnceLock;

/// Fabricante de la GPU en uso (la de alto rendimiento, ver `chiaki_nvidia::adaptador`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gpu {
    /// NVENC.
    Nvidia,
    /// AMF.
    Amd,
    /// Quick Sync (QSV), en las Arc y en las integradas.
    Intel,
    /// Sin GPU conocida: se intenta AMF como siempre y, si falla, la CPU.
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
            Some(a) if a.fabricante == chiaki_nvidia::adaptador::INTEL => Gpu::Intel,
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
        Gpu::Intel => vec!["-c:v", "h264_qsv", "-preset", "slow"],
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

/// Códec de la partida comprimida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Av1,
    /// Para las GPU que no codifican AV1 (NVIDIA anteriores a las RTX 40, Radeon anteriores a
    /// las RX 7000, Intel anteriores a las Arc).
    Hevc,
}

impl Codec {
    /// Nombre del codificador de ffmpeg para esa GPU.
    pub fn codificador(self, gpu: Gpu) -> &'static str {
        match (self, gpu) {
            (Codec::Av1, Gpu::Nvidia) => "av1_nvenc",
            (Codec::Hevc, Gpu::Nvidia) => "hevc_nvenc",
            (Codec::Av1, Gpu::Intel) => "av1_qsv",
            (Codec::Hevc, Gpu::Intel) => "hevc_qsv",
            (Codec::Av1, Gpu::Amd | Gpu::Otra) => "av1_amf",
            (Codec::Hevc, Gpu::Amd | Gpu::Otra) => "hevc_amf",
        }
    }
}

/// Lo que se prueba para comprimir la partida, en orden: AV1 y, si la GPU no puede, HEVC.
pub const COMPRESIONES: [Codec; 2] = [Codec::Av1, Codec::Hevc];

/// AV1 por hardware con calidad constante (`nivel` QVBR de AMF) y tope de bitrate, para la
/// partida comprimida.
pub fn av1_calidad(gpu: Gpu, nivel: u32, tope: &str, bufer: &str) -> Vec<String> {
    con_calidad(Codec::Av1, gpu, nivel, tope, bufer)
}

/// Como [`av1_calidad`] con el códec dado. En Intel la calidad constante (ICQ) no admite tope
/// de bitrate: va sin él (la copia solo se queda si ocupa menos, ver `comprimir`).
pub fn con_calidad(codec: Codec, gpu: Gpu, nivel: u32, tope: &str, bufer: &str) -> Vec<String> {
    let s = |x: &str| x.to_owned();
    let c = s(codec.codificador(gpu));
    match gpu {
        Gpu::Intel => vec![
            s("-c:v"),
            c,
            s("-preset"),
            s("slow"),
            s("-global_quality"),
            cq_nvenc(nivel).to_string(),
        ],
        Gpu::Nvidia => vec![
            s("-c:v"),
            c,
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
            c,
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
        let intel = h264(Gpu::Intel, "16M", "24M", None).join(" ");
        assert!(intel.starts_with("-c:v h264_qsv") && intel.ends_with("-b:v 16M -maxrate 24M"));
    }

    #[test]
    fn hevc_si_la_gpu_no_tiene_av1() {
        assert_eq!(COMPRESIONES, [Codec::Av1, Codec::Hevc]);
        let todas = [Gpu::Nvidia, Gpu::Amd, Gpu::Intel, Gpu::Otra];
        for g in todas {
            let av1 = con_calidad(Codec::Av1, g, 20, "9000k", "18000k");
            let hevc = con_calidad(Codec::Hevc, g, 20, "9000k", "18000k");
            assert_eq!(av1[1], Codec::Av1.codificador(g));
            assert_eq!(hevc[1], Codec::Hevc.codificador(g));
            assert!(hevc[1].starts_with("hevc_"), "{g:?}");
            // Mismos ajustes salvo el codificador.
            assert_eq!(av1[2..], hevc[2..], "{g:?}");
        }
        let qsv = con_calidad(Codec::Av1, Gpu::Intel, 20, "9000k", "18000k").join(" ");
        assert_eq!(qsv, "-c:v av1_qsv -preset slow -global_quality 35");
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
