// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Encuentra la capturadora HDMI (video por Media Foundation) y su entrada de audio (WASAPI).

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS,
};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPROPTYPE};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MFCreateAttributes,
    MFEnumDeviceSources,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantToGUID, PropVariantToStringAlloc};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::core::{GUID, HSTRING, PWSTR};

/// Fabricantes de chips de captura USB (MacroSilicon: MS2130 = 345F, MS2109 = 534D).
const VID_CAPTURADORAS: [&str; 2] = ["vid_345f", "vid_534d"];
const NOMBRES_CAPTURADORA: [&str; 6] = [
    "capture",
    "hdmi",
    "ms2130",
    "ms2109",
    "cam link",
    "game capture",
];

/// Una cámara/capturadora de video que ve Media Foundation.
pub struct Camara {
    pub nombre: String,
    pub enlace: String,
    pub activar: IMFActivate,
}

/// ¿Parece una capturadora HDMI (y no una webcam)?
pub fn es_capturadora(nombre: &str, enlace: &str) -> bool {
    let e = enlace.to_ascii_lowercase();
    let n = nombre.to_ascii_lowercase();
    VID_CAPTURADORAS.iter().any(|v| e.contains(v))
        || NOMBRES_CAPTURADORA.iter().any(|k| n.contains(k))
}

/// `\\?\usb#vid_345f&pid_2130&mi_00#7&2a1f&0&0000#{guid}\global` →
/// `USB\VID_345F&PID_2130&MI_00\7&2A1F&0&0000` (id de instancia del dispositivo).
pub fn instancia_de_enlace(enlace: &str) -> Option<String> {
    let s = enlace.strip_prefix(r"\\?\").unwrap_or(enlace);
    let partes: Vec<&str> = s.split('#').collect();
    if partes.len() < 3 || partes.iter().take(3).any(|p| p.is_empty()) {
        return None;
    }
    Some(partes[..3].join(r"\").to_ascii_uppercase())
}

fn texto_atributo(a: &IMFAttributes, clave: &GUID) -> Option<String> {
    let mut p = PWSTR::null();
    let mut largo = 0u32;
    // SAFETY: Media Foundation reserva la cadena con CoTaskMemAlloc; se libera aquí.
    unsafe {
        a.GetAllocatedString(clave, &mut p, &mut largo).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Todas las fuentes de video (requiere COM y MFStartup en el hilo).
pub fn camaras() -> windows::core::Result<Vec<Camara>> {
    // SAFETY: llamadas COM con punteros válidos; el arreglo devuelto se libera con CoTaskMemFree
    // tras tomar posesión de cada IMFActivate.
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        let mut arr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut n = 0u32;
        MFEnumDeviceSources(&attrs, &mut arr, &mut n)?;
        let mut v = Vec::new();
        if !arr.is_null() {
            for i in 0..n as usize {
                if let Some(a) = (*arr.add(i)).take() {
                    let nombre = texto_atributo(&a, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)
                        .unwrap_or_default();
                    let enlace = texto_atributo(
                        &a,
                        &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                    )
                    .unwrap_or_default();
                    v.push(Camara {
                        nombre,
                        enlace,
                        activar: a,
                    });
                }
            }
            CoTaskMemFree(Some(arr as *const _));
        }
        Ok(v)
    }
}

/// La capturadora: la indicada por nombre, o la primera que parezca capturadora.
pub fn capturadora(preferida: Option<&str>) -> windows::core::Result<Option<Camara>> {
    let todas = camaras()?;
    let pref = preferida.map(str::to_lowercase);
    Ok(todas.into_iter().find(|c| match &pref {
        Some(p) => c.nombre.to_lowercase().contains(p),
        None => es_capturadora(&c.nombre, &c.enlace),
    }))
}

/// Id de contenedor (el «aparato físico») de un dispositivo PnP.
pub fn contenedor_de_instancia(instancia: &str) -> Option<GUID> {
    let id = HSTRING::from(instancia);
    let mut nodo = 0u32;
    // SAFETY: búferes locales del tamaño indicado.
    unsafe {
        if CM_Locate_DevNodeW(&mut nodo, &id, CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
            return None;
        }
        let mut tipo = DEVPROPTYPE::default();
        let mut guid = GUID::zeroed();
        let mut tam = std::mem::size_of::<GUID>() as u32;
        let r = CM_Get_DevNode_PropertyW(
            nodo,
            &DEVPKEY_Device_ContainerId,
            &mut tipo,
            Some((&mut guid as *mut GUID).cast()),
            &mut tam,
            0,
        );
        (r == CR_SUCCESS).then_some(guid)
    }
}

/// Entrada de audio de Windows.
#[derive(Clone, Debug)]
pub struct EntradaAudio {
    pub id: String,
    pub nombre: String,
    pub contenedor: Option<GUID>,
}

const PKEY_CONTENEDOR: PROPERTYKEY = PROPERTYKEY {
    fmtid: DEVPKEY_Device_ContainerId.fmtid,
    pid: DEVPKEY_Device_ContainerId.pid,
};

/// Entradas de audio activas (requiere COM en el hilo).
pub fn entradas_audio() -> windows::core::Result<Vec<EntradaAudio>> {
    // SAFETY: COM inicializado por quien llama; las cadenas se liberan con CoTaskMemFree.
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let col = en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let mut v = Vec::new();
        for i in 0..col.GetCount()? {
            let d = col.Item(i)?;
            let pid = d.GetId()?;
            let id = pid.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pid.0 as *const _));
            let props = d.OpenPropertyStore(STGM_READ)?;
            let nombre = props
                .GetValue(&PKEY_Device_FriendlyName)
                .ok()
                .and_then(|pv| {
                    let p = PropVariantToStringAlloc(&pv).ok()?;
                    let s = p.to_string().ok();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                })
                .unwrap_or_default();
            let contenedor = props
                .GetValue(&PKEY_CONTENEDOR)
                .ok()
                .and_then(|pv| PropVariantToGUID(&pv).ok());
            v.push(EntradaAudio {
                id,
                nombre,
                contenedor,
            });
        }
        Ok(v)
    }
}

/// Elige la entrada de audio de la capturadora: mismo aparato físico (contenedor) o, si no,
/// por nombre.
pub fn audio_de(
    entradas: &[EntradaAudio],
    contenedor: Option<GUID>,
    nombre_video: &str,
) -> Option<EntradaAudio> {
    if let Some(c) = contenedor
        && let Some(e) = entradas.iter().find(|e| e.contenedor == Some(c))
    {
        return Some(e.clone());
    }
    let nv = nombre_video.to_lowercase();
    entradas
        .iter()
        .find(|e| {
            let n = e.nombre.to_lowercase();
            (!nv.is_empty() && n.contains(&nv))
                || n.contains("digital audio interface")
                || n.contains("capture")
                || n.contains("hdmi")
        })
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconoce_capturadoras() {
        let ms2130 = r"\\?\usb#vid_345f&pid_2130&mi_00#7&2a1f3c&0&0000#{e5323777-f976-4f5b-9b55-b94699c46e44}\global";
        assert!(es_capturadora("USB Video", ms2130));
        assert!(es_capturadora(
            "USB3.0 Capture",
            r"\\?\usb#vid_1234&pid_0001"
        ));
        assert!(!es_capturadora(
            "Integrated Webcam",
            r"\\?\usb#vid_0c45&pid_6a10"
        ));
        assert_eq!(
            instancia_de_enlace(ms2130).as_deref(),
            Some(r"USB\VID_345F&PID_2130&MI_00\7&2A1F3C&0&0000")
        );
        assert_eq!(instancia_de_enlace("basura"), None);
    }

    #[test]
    fn elige_audio_de_la_capturadora() {
        let g = GUID::from_u128(0x1234);
        let e = |nombre: &str, c: Option<GUID>| EntradaAudio {
            id: nombre.into(),
            nombre: nombre.into(),
            contenedor: c,
        };
        let lista = [
            e("Micrófono (USB PnP Audio Device)", None),
            e("Digital Audio Interface (USB3.0 Capture)", None),
            e("Entrada (aparato)", Some(g)),
        ];
        assert_eq!(
            audio_de(&lista, Some(g), "USB Video").unwrap().id,
            "Entrada (aparato)"
        );
        assert_eq!(
            audio_de(&lista, None, "USB Video").unwrap().id,
            "Digital Audio Interface (USB3.0 Capture)"
        );
        assert!(audio_de(&lista[..1], None, "USB Video").is_none());
    }
}
