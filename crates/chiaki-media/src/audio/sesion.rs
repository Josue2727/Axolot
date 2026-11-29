// SPDX-License-Identifier: AGPL-3.0-only
//! Extra: nombre e icono de Axolot en el mezclador de volumen de Windows.
//!
//! Windows muestra cada programa que suena (en el mezclador y en la salida de sonido de la
//! configuración rápida) con el nombre y el icono de su sesión de audio. Si el programa no los
//! pone, Windows los adivina y a veces deja el icono en blanco. Aquí se ponen a mano
//! (`IAudioSessionControl::SetDisplayName` y `SetIconPath`), solo en las sesiones de este
//! proceso que ya existen (las que abrió cpal o WASAPI al empezar a sonar), así no aparecen
//! sesiones vacías en otros dispositivos.
//!
//! Se llama justo después de empezar a sonar ([`nombrar`]); corre en un hilo aparte con su
//! propio COM, así no toca el estado COM del que llama ni lo demora.

/// Pone «Axolot» y el icono del exe a las sesiones de audio de este proceso. No bloquea.
pub fn nombrar() {
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new()
            .name("audio-sesion".into())
            .spawn(|| match windows_impl::nombrar_ya() {
                Ok(n) => tracing::debug!("audio session name and icon set on {n} session(s)"),
                Err(e) => tracing::debug!("audio session name and icon not set: {e}"),
            });
    }
}

#[cfg(windows)]
pub(crate) mod windows_impl {
    use windows::Win32::Media::Audio::{
        eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
        MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };
    use windows::core::{Interface, HSTRING};

    /// El nombre que se ve en el mezclador.
    pub const NOMBRE: &str = "Axolot";

    /// `ruta\axolot.exe,0`: el primer icono del exe (el mismo del Explorador).
    pub fn ruta_icono() -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        Some(format!("{},0", exe.display()))
    }

    /// Lo hace en este hilo (que no debe tener COM iniciado en otro modo). Devuelve cuántas
    /// sesiones de este proceso tocó.
    pub fn nombrar_ya() -> windows::core::Result<usize> {
        // SAFETY: COM se inicia y se cierra en este mismo hilo; las interfaces se sueltan antes
        // de CoUninitialize (al salir de `trabajo`).
        unsafe {
            let iniciado = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let r = trabajo();
            if iniciado {
                CoUninitialize();
            }
            r
        }
    }

    unsafe fn trabajo() -> windows::core::Result<usize> {
        let pid = std::process::id();
        let nombre = HSTRING::from(NOMBRE);
        let icono = HSTRING::from(ruta_icono().unwrap_or_default());
        let enumerador: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let salidas = enumerador.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut tocadas = 0;
        for i in 0..salidas.GetCount()? {
            let Ok(dispositivo) = salidas.Item(i) else { continue };
            let Ok(gestor) = dispositivo.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(sesiones) = gestor.GetSessionEnumerator() else { continue };
            for j in 0..sesiones.GetCount().unwrap_or(0) {
                let Ok(control) = sesiones.GetSession(j) else { continue };
                let Ok(control2) = control.cast::<IAudioSessionControl2>() else { continue };
                if control2.GetProcessId().ok() != Some(pid) {
                    continue;
                }
                // Sin pisar lo que ya tenga la sesión, por si alguien la nombró a propósito.
                if vacio(control.GetDisplayName()) {
                    let _ = control.SetDisplayName(&nombre, std::ptr::null());
                }
                if !icono.is_empty() && vacio(control.GetIconPath()) {
                    let _ = control.SetIconPath(&icono, std::ptr::null());
                }
                tocadas += 1;
            }
        }
        Ok(tocadas)
    }

    /// ¿La cadena que devolvió COM está vacía? (y la libera).
    unsafe fn vacio(r: windows::core::Result<windows::core::PWSTR>) -> bool {
        match r {
            Ok(p) if !p.is_null() => {
                let lleno = !p.as_wide().is_empty();
                CoTaskMemFree(Some(p.as_ptr() as *const _));
                !lleno
            }
            _ => true,
        }
    }
}
