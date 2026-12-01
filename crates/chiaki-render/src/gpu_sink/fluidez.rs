// SPDX-License-Identifier: AGPL-3.0-only
//! Fluidez AMD (AMF FRC) para el sink de Remote Play: imágenes intermedias entre fotogramas,
//! como la del visor de la capturadora (F6 en los dos).
//!
//! - Cada fotograma distinto se copia a una textura propia por turnos (FRC sigue leyendo la
//!   anterior) y se envía a FRC en NV12, tal como llega del decodificador. La intermedia entre
//!   el anterior y este se muestra al llegar; este, medio intervalo después
//!   ([`chiaki_amf::Ritmo`]), con un temporizador de alta resolución ([`esperar`]).
//! - Los juegos a 30 fps llegan en un stream a 60 con cada imagen dos veces. La repetida se
//!   reconoce en la GPU (una pasada cuenta con una consulta de oclusión los puntos de la luma,
//!   1 de cada 4×4, que cambiaron más que el ruido) y no se interpola.
//! - Solo si el monitor tiene Hz para el doble de imágenes distintas: 60 fps distintos en un
//!   monitor de 60 Hz no se verían más fluidos y sumarían retraso. Así, a 60 Hz se interpolan los
//!   juegos a 30 fps, y a 120 Hz o más, también los de 60.
//! - No con HDR10 (P010/PQ) ni con la salida RGBA de NVIDIA VSR: FRC va en NV12 SDR.
//! - El primer FRC de cada versión del exe puede hacer que el driver compile shaders
//!   (segundos): un hilo aparte lo crea antes en su propio dispositivo del mismo adaptador;
//!   mientras, el video sigue sin intermedias.
//! - Cualquier error la apaga hasta la próxima sesión; el video sigue por el camino normal.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chiaki_amf::{Amf, Formato, Frc, Paso, Ritmo, Textura};
use windows::core::{Interface as _, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, ID3DInclude, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11ClassLinkage, ID3D11DepthStencilView, ID3D11Device, ID3D11DeviceContext,
    ID3D11InputLayout, ID3D11PixelShader, ID3D11Query, ID3D11RasterizerState,
    ID3D11RenderTargetView, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    D3D11_BIND_RENDER_TARGET, D3D11_BOX, D3D11_CULL_NONE, D3D11_FILL_SOLID, D3D11_QUERY_DESC,
    D3D11_QUERY_OCCLUSION, D3D11_RASTERIZER_DESC, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_VIEWPORT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, GetMonitorInfoW, MonitorFromWindow, DEVMODEW, ENUM_CURRENT_SETTINGS,
    HMONITOR, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
    TIMER_ALL_ACCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MsgWaitForMultipleObjectsEx, PeekMessageW, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
    WM_QUIT,
};

use super::amd_sr;
use super::sys::{self, DrawSource, Nv12Texture};

/// Paso de la muestra de luma: 1 de cada 4 píxeles en horizontal y en vertical (también en
/// [`PS_DIFERENCIA`]).
const PASO: u32 = 4;
/// Texturas propias por turnos: FRC sigue leyendo la anterior mientras llega la nueva.
const TURNOS: usize = 3;
/// Lo más que se espera a la GPU para saber si un fotograma es repetido (si no, es distinto).
const ESPERA_GPU: Duration = Duration::from_millis(20);
/// Cada cuánto se vuelven a mirar los Hz del monitor.
const REPASO_HZ: Duration = Duration::from_secs(2);

/// Cuenta los puntos de la muestra en que la luma de `a` y `b` difiere más que el ruido del
/// códec (3 niveles de 255): los demás se descartan y la consulta de oclusión cuenta el resto.
const PS_DIFERENCIA: &str = r#"
Texture2D<float> a : register(t0);
Texture2D<float> b : register(t1);

struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

float4 main(VSOut i) : SV_Target {
    int3 p = int3(int2(i.pos.xy) * 4, 0);
    if (abs(a.Load(p) - b.Load(p)) * 255.0 <= 3.5) {
        discard;
    }
    return 1.0;
}
"#;

/// Estado para el HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum EstadoFluidez {
    /// Ajuste apagado (o HDR10, o la salida de NVIDIA VSR).
    #[default]
    Apagada = 0,
    /// Compilando shaders del driver la primera vez.
    Preparando = 1,
    /// Mostrando intermedias.
    Activa = 2,
    /// El monitor no tiene Hz para el doble de imágenes: se muestra sin intermedias.
    SinMargen = 3,
    /// No es una GPU AMD, falta el runtime o algo falló: apagada hasta la próxima sesión.
    NoDisponible = 4,
}

impl EstadoFluidez {
    pub fn desde_u8(v: u8) -> EstadoFluidez {
        match v {
            1 => EstadoFluidez::Preparando,
            2 => EstadoFluidez::Activa,
            3 => EstadoFluidez::SinMargen,
            4 => EstadoFluidez::NoDisponible,
            _ => EstadoFluidez::Apagada,
        }
    }
}

/// Qué mostrar con el fotograma que acaba de llegar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mostrar {
    /// El fotograma tal cual (sin fluidez, un corte o aún sin intermedias).
    Real,
    /// La intermedia ya ([`Fluidez::fuente`]) y el fotograma a la hora de [`Fluidez::proximo`].
    Intermedia,
    /// Es igual al último distinto y el fotograma pendiente se mostrará igual: nada.
    Nada,
}

/// Puntos de la muestra que pueden cambiar sin que deje de ser «la misma imagen»: 1 de cada
/// 5000 (25 en 1080p) y al menos 8, como en el visor.
pub fn tolerancia(muestras: u64) -> u64 {
    (muestras / 5000).max(8)
}

/// ¿Tiene el monitor (`hz`) lugar para el doble de imágenes que `fps`? Sin datos, sí. La
/// comparte con la fluidez del visor de la capturadora.
pub use chiaki_amf::ritmo::cabe;

/// FRC y sus texturas para un tamaño de video.
struct Trabajo {
    frc: Frc,
    tam: (u32, u32),
    /// Copias propias de los fotogramas distintos, por turnos.
    turnos: Vec<Nv12Texture>,
    /// Copia de la última intermedia (la de AMF se recicla al soltarla).
    medio: Nv12Texture,
    comparador: Comparador,
}

impl Trabajo {
    fn nuevo(amf: &Amf, device: &ID3D11Device, tam: (u32, u32)) -> Result<Trabajo, String> {
        let frc = Frc::nuevo(amf, Formato::Nv12, tam)
            .map_err(|e| format!("FRC {}×{}: {e}", tam.0, tam.1))?;
        let textura = || {
            sys::create_nv12_texture(device, tam.0, tam.1)
                .map_err(|e| format!("NV12 texture {tam:?}: {e}"))
        };
        let turnos = (0..TURNOS)
            .map(|_| textura())
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Trabajo {
            frc,
            tam,
            turnos,
            medio: textura()?,
            comparador: Comparador::nuevo(device, tam)?,
        })
    }
}

/// Fluidez del sink: vive en el hilo de render.
pub(crate) struct Fluidez {
    estado: EstadoFluidez,
    amf: Option<Amf>,
    /// `Some` desde que se lanzó el calentamiento; `true` cuando terminó.
    preparado: Option<Arc<AtomicBool>>,
    trabajo: Option<Trabajo>,
    ritmo: Ritmo,
    /// Extra: «caben las intermedias» firme (ver `chiaki_amf::ritmo::Histeresis`).
    caben: chiaki_amf::ritmo::Histeresis,
    /// Turno del último fotograma distinto (con el que se compara el siguiente).
    ultimo: Option<usize>,
    siguiente: usize,
    /// Se está mostrando la intermedia; el fotograma real va a la hora de `pendiente`.
    mostrando: bool,
    pendiente: Option<Instant>,
    /// Monitor de la ventana, sus Hz y cuándo se miraron.
    monitor: (isize, Option<u32>, Option<Instant>),
    intermedias: u64,
    repetidos: u64,
}

impl Fluidez {
    pub fn new() -> Fluidez {
        Fluidez {
            estado: EstadoFluidez::Apagada,
            amf: None,
            preparado: None,
            trabajo: None,
            ritmo: Ritmo::default(),
            caben: Default::default(),
            ultimo: None,
            siguiente: 0,
            mostrando: false,
            pendiente: None,
            monitor: (0, None, None),
            intermedias: 0,
            repetidos: 0,
        }
    }

    pub fn estado(&self) -> EstadoFluidez {
        self.estado
    }

    /// Imágenes distintas por segundo que llegan (redondeado; 0 si aún no se sabe).
    pub fn fps(&self) -> u32 {
        self.ritmo.fps().map_or(0, |f| f.round() as u32)
    }

    /// Hora a la que hay que mostrar el fotograma real tras la intermedia.
    pub fn proximo(&self) -> Option<Instant> {
        self.pendiente
    }

    /// Llegó la hora del fotograma real: deja de mostrarse la intermedia.
    pub fn toca(&mut self) {
        self.pendiente = None;
        self.mostrando = false;
    }

    /// Lo que hay que dibujar mientras se muestra la intermedia: la textura y su tamaño.
    pub fn fuente(&self) -> Option<(DrawSource<'_>, (u32, u32))> {
        let t = self.trabajo.as_ref().filter(|_| self.mostrando)?;
        Some((DrawSource::Nv12(&t.medio.srv_y, &t.medio.srv_uv), t.tam))
    }

    /// La intermedia que se está mostrando (para la superresolución AMD).
    pub fn medio(&self) -> Option<&Nv12Texture> {
        self.trabajo
            .as_ref()
            .filter(|_| self.mostrando)
            .map(|t| &t.medio)
    }

    /// El ajuste está apagado (o no aplica: HDR10, salida RGBA): libera FRC (AMF queda cargado
    /// por si se vuelve a encender).
    pub fn apagar(&mut self) {
        if self.trabajo.take().is_some() {
            self.resumen();
        }
        self.reiniciar();
        if self.estado != EstadoFluidez::NoDisponible {
            self.estado = EstadoFluidez::Apagada;
        }
    }

    /// Hz del monitor donde está la ventana (se vuelven a mirar cada [`REPASO_HZ`] o al cambiar
    /// de monitor).
    pub fn hz_monitor(&mut self, hwnd: HWND) -> Option<u32> {
        // SAFETY: MonitorFromWindow acepta cualquier HWND (con uno inválido da el más cercano).
        let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let (m, hz, desde) = self.monitor;
        if m == mon.0 as isize && desde.is_some_and(|d| d.elapsed() < REPASO_HZ) {
            return hz;
        }
        let hz = hz_de(mon);
        self.monitor = (mon.0 as isize, hz, Some(Instant::now()));
        hz
    }

    /// Procesa el fotograma NV12 nuevo que acaba de copiarse en `fuente` (de `video` píxeles) y
    /// dice qué mostrar. `vs` es el sombreador de vértices del sink (triángulo de pantalla
    /// completa) y `hz`, los del monitor.
    pub fn llega(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        vs: &ID3D11VertexShader,
        fuente: &Nv12Texture,
        video: (u32, u32),
        hz: Option<u32>,
    ) -> Mostrar {
        let llegada = Instant::now();
        if self.estado == EstadoFluidez::NoDisponible {
            return self.sin_intermedia();
        }

        // 1. Que el driver ya haya compilado sus shaders (hilo aparte).
        let listo = match &self.preparado {
            Some(p) => p.load(Ordering::Acquire),
            None => {
                self.preparado = Some(calentar(device));
                false
            }
        };
        if !listo {
            self.estado = EstadoFluidez::Preparando;
            return self.sin_intermedia();
        }

        // 2. AMF sobre el dispositivo del sink.
        if self.amf.is_none() {
            // SAFETY: `device` es un ID3D11Device válido que vive más que `self.amf`
            // (RenderState suelta `fluidez` antes que `d3d`).
            match unsafe { Amf::cargar(device.as_raw()) } {
                Ok(amf) => self.amf = Some(amf),
                Err(err) => return self.fallar(format!("AMF: {err}")),
            }
        }

        // 3. FRC y texturas para este tamaño.
        if self.trabajo.as_ref().map(|t| t.tam) != Some(video) {
            self.apagar();
            let amf = self.amf.as_ref().expect("loaded above");
            let t0 = Instant::now();
            match Trabajo::nuevo(amf, device, video) {
                Ok(t) => {
                    tracing::info!(
                        "GPU-Sink: AMD frame interpolation ready for {}×{} ({:.0} ms)",
                        video.0,
                        video.1,
                        t0.elapsed().as_secs_f64() * 1000.0
                    );
                    self.trabajo = Some(t);
                }
                Err(err) => return self.fallar(err),
            }
        }
        let Some(t) = self.trabajo.as_mut() else {
            return Mostrar::Real;
        };

        // 4. ¿El mismo que el último distinto, salvo ruido? No va a FRC ni cuenta en el ritmo.
        if let Some(u) = self.ultimo {
            let distintos = t
                .comparador
                .distintos(context, vs, &fuente.srv_y, &t.turnos[u].srv_y);
            if distintos.is_some_and(|n| n <= tolerancia(t.comparador.muestras())) {
                self.repetidos += 1;
                // Si hay un fotograma pendiente, se mostrará con esta misma imagen.
                return if self.pendiente.is_some() {
                    Mostrar::Nada
                } else {
                    self.sin_intermedia()
                };
            }
        }

        // 5. Distinto: copia propia por turnos y a FRC.
        let paso = self.ritmo.llega(llegada);
        self.pendiente = None;
        self.mostrando = false;
        let i = self.siguiente;
        self.siguiente = (i + 1) % TURNOS;
        self.ultimo = Some(i);
        // SAFETY: las dos son NV12 del mismo dispositivo y del mismo tamaño (`video`).
        unsafe { context.CopyResource(&t.turnos[i].texture, &fuente.texture) };
        if paso == Paso::Reinicio {
            t.frc.reiniciar();
        }
        // SAFETY: textura NV12 propia del mismo dispositivo y del tamaño de FRC; el contexto
        // inmediato lo usa este hilo (FFmpeg solo decodifica, con la protección multihilo).
        let enviado = unsafe { t.frc.enviar(t.turnos[i].texture.as_raw()) };
        // Se recoge siempre la salida (si no, la cola de AMF se llena).
        let salida = enviado
            .and_then(|()| t.frc.intermedio())
            .map_err(|e| e.to_string());
        let hay_lugar = self.caben.decidir(cabe(hz, self.ritmo.fps()), Instant::now());
        let mut mostrar = Mostrar::Real;
        match (salida, paso) {
            (Err(err), _) => {
                // AMF deja su estado en el contexto inmediato; `draw_and_present` parte de cero.
                unsafe { context.ClearState() };
                return self.fallar(format!("FRC: {err}"));
            }
            (Ok(Some(tex)), Paso::Interpolar { mitad })
                if hay_lugar && copiar(context, &tex, &t.medio.texture, video) =>
            {
                self.mostrando = true;
                self.pendiente = Some(llegada + mitad);
                self.intermedias += 1;
                mostrar = Mostrar::Intermedia;
            }
            _ => {}
        }
        unsafe { context.ClearState() };
        self.estado = if hay_lugar {
            EstadoFluidez::Activa
        } else {
            EstadoFluidez::SinMargen
        };
        mostrar
    }

    fn sin_intermedia(&mut self) -> Mostrar {
        self.pendiente = None;
        self.mostrando = false;
        Mostrar::Real
    }

    /// Corte: lo siguiente no se interpola con lo anterior.
    fn reiniciar(&mut self) {
        self.ritmo.reiniciar();
        self.ultimo = None;
        self.siguiente = 0;
        self.sin_intermedia();
    }

    fn fallar(&mut self, motivo: String) -> Mostrar {
        tracing::warn!("GPU-Sink: AMD frame interpolation off until the next session: {motivo}");
        self.estado = EstadoFluidez::NoDisponible;
        if self.trabajo.take().is_some() {
            self.resumen();
        }
        self.amf = None;
        self.reiniciar();
        Mostrar::Real
    }

    fn resumen(&mut self) {
        if self.intermedias + self.repetidos > 0 {
            tracing::info!(
                "GPU-Sink: AMD frame interpolation: {} in-between frames shown, {} repeated frames \
                 skipped",
                self.intermedias,
                self.repetidos
            );
        }
        self.intermedias = 0;
        self.repetidos = 0;
    }
}

impl Drop for Fluidez {
    fn drop(&mut self) {
        self.resumen();
    }
}

/// Copia la intermedia de AMF (puede medir más, alineada) a una textura propia.
fn copiar(
    context: &ID3D11DeviceContext,
    tex: &Textura,
    destino: &ID3D11Texture2D,
    tam: (u32, u32),
) -> bool {
    let raw = tex.as_raw();
    // SAFETY: `tex` vive durante la llamada y su textura es NV12 del mismo dispositivo, al menos
    // del tamaño del video.
    let Some(origen) = (unsafe { ID3D11Texture2D::from_raw_borrowed(&raw) }) else {
        return false;
    };
    let caja = D3D11_BOX {
        left: 0,
        top: 0,
        front: 0,
        right: tam.0,
        bottom: tam.1,
        back: 1,
    };
    // SAFETY: mismo dispositivo y formato; la caja cabe en las dos.
    unsafe { context.CopySubresourceRegion(destino, 0, 0, 0, 0, origen, 0, Some(&caja)) };
    true
}

/// Compara la luma de dos fotogramas en la GPU (ver [`PS_DIFERENCIA`]).
struct Comparador {
    ps: ID3D11PixelShader,
    raster: ID3D11RasterizerState,
    consulta: ID3D11Query,
    destino: ID3D11RenderTargetView,
    /// Tamaño de la muestra (el destino).
    tam: (u32, u32),
}

impl Comparador {
    fn nuevo(device: &ID3D11Device, video: (u32, u32)) -> Result<Comparador, String> {
        let tam = ((video.0 / PASO).max(1), (video.1 / PASO).max(1));
        // SAFETY: llamadas D3D11 con descripciones válidas.
        unsafe {
            let ps = compilar_ps(device, PS_DIFERENCIA)?;
            let desc = D3D11_TEXTURE2D_DESC {
                Width: tam.0,
                Height: tam.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut tex = None;
            device
                .CreateTexture2D(&desc, None, Some(&mut tex))
                .map_err(|e| format!("comparison texture: {e}"))?;
            let tex = tex.ok_or("comparison texture: null")?;
            let mut destino = None;
            device
                .CreateRenderTargetView(&tex, None, Some(&mut destino))
                .map_err(|e| format!("comparison RTV: {e}"))?;
            let mut consulta = None;
            device
                .CreateQuery(
                    &D3D11_QUERY_DESC {
                        Query: D3D11_QUERY_OCCLUSION,
                        MiscFlags: 0,
                    },
                    Some(&mut consulta),
                )
                .map_err(|e| format!("occlusion query: {e}"))?;
            let mut raster = None;
            device
                .CreateRasterizerState(
                    &D3D11_RASTERIZER_DESC {
                        FillMode: D3D11_FILL_SOLID,
                        CullMode: D3D11_CULL_NONE,
                        DepthClipEnable: true.into(),
                        ..Default::default()
                    },
                    Some(&mut raster),
                )
                .map_err(|e| format!("rasterizer state: {e}"))?;
            Ok(Comparador {
                ps,
                raster: raster.ok_or("rasterizer state: null")?,
                consulta: consulta.ok_or("occlusion query: null")?,
                destino: destino.ok_or("comparison RTV: null")?,
                tam,
            })
        }
    }

    fn muestras(&self) -> u64 {
        u64::from(self.tam.0) * u64::from(self.tam.1)
    }

    /// Puntos de la muestra en que `a` y `b` (lumas del mismo tamaño) difieren, o `None` si la
    /// GPU no respondió a tiempo. Espera a la GPU: lo encolado antes (la copia del fotograma) y
    /// esta pasada, que es mínima.
    fn distintos(
        &self,
        context: &ID3D11DeviceContext,
        vs: &ID3D11VertexShader,
        a: &ID3D11ShaderResourceView,
        b: &ID3D11ShaderResourceView,
    ) -> Option<u64> {
        // SAFETY: objetos vivos del mismo dispositivo; contexto inmediato de este hilo.
        unsafe {
            context.OMSetRenderTargets(
                Some(&[Some(self.destino.clone())]),
                None::<&ID3D11DepthStencilView>,
            );
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: self.tam.0 as f32,
                Height: self.tam.1 as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            context.RSSetState(&self.raster);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.IASetInputLayout(None::<&ID3D11InputLayout>);
            context.VSSetShader(vs, None);
            context.PSSetShader(&self.ps, None);
            context.PSSetShaderResources(0, Some(&[Some(a.clone()), Some(b.clone())]));
            context.Begin(&self.consulta);
            context.Draw(3, 0);
            context.End(&self.consulta);
            context.ClearState();
            let desde = Instant::now();
            loop {
                // `GetData` da S_FALSE (Ok sin escribir) hasta que la GPU termina.
                let mut n = u64::MAX;
                let r = context.GetData(
                    &self.consulta,
                    Some((&mut n as *mut u64).cast()),
                    std::mem::size_of::<u64>() as u32,
                    0,
                );
                if r.is_ok() && n != u64::MAX {
                    return Some(n);
                }
                if r.is_err() || desde.elapsed() > ESPERA_GPU {
                    return None;
                }
                std::thread::yield_now();
            }
        }
    }
}

/// Compila un sombreador de píxeles (`main`, ps_5_0).
fn compilar_ps(device: &ID3D11Device, src: &str) -> Result<ID3D11PixelShader, String> {
    let mut blob: Option<ID3DBlob> = None;
    let mut err: Option<ID3DBlob> = None;
    // SAFETY: fuente y punteros de salida válidos durante la llamada.
    unsafe {
        let r = D3DCompile(
            src.as_ptr().cast(),
            src.len(),
            PCSTR::null(),
            None,
            None::<&ID3DInclude>,
            PCSTR(c"main".as_ptr().cast()),
            PCSTR(c"ps_5_0".as_ptr().cast()),
            0,
            0,
            &mut blob,
            Some(&mut err),
        );
        if r.is_err() {
            let msg = err
                .map(|e| {
                    let p = e.GetBufferPointer() as *const u8;
                    String::from_utf8_lossy(std::slice::from_raw_parts(p, e.GetBufferSize()))
                        .into_owned()
                })
                .unwrap_or_default();
            return Err(format!("comparison shader: {msg}"));
        }
        let blob = blob.ok_or("comparison shader: no blob")?;
        let mut ps = None;
        device
            .CreatePixelShader(
                std::slice::from_raw_parts(
                    blob.GetBufferPointer() as *const u8,
                    blob.GetBufferSize(),
                ),
                None::<&ID3D11ClassLinkage>,
                Some(&mut ps),
            )
            .map_err(|e| format!("comparison shader: {e}"))?;
        ps.ok_or_else(|| "comparison shader: null".to_owned())
    }
}

/// Hz del modo actual de un monitor (`None` si Windows no lo dice).
fn hz_de(mon: HMONITOR) -> Option<u32> {
    // SAFETY: estructuras propias con su tamaño puesto; el nombre del dispositivo termina en 0.
    unsafe {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(
            mon,
            (&mut info as *mut MONITORINFOEXW).cast::<MONITORINFO>(),
        )
        .as_bool()
        {
            return None;
        }
        let mut modo = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if !EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut modo,
        )
        .as_bool()
        {
            return None;
        }
        // 0 y 1 significan «el predeterminado del hardware».
        (modo.dmDisplayFrequency > 1).then_some(modo.dmDisplayFrequency)
    }
}

/// Lanza el hilo que crea un FRC de prueba en un dispositivo propio del mismo adaptador, para
/// que el driver compile y guarde sus shaders sin frenar el video. La bandera se pone en `true`
/// al terminar, también si falló (la creación real dirá por qué).
fn calentar(device: &ID3D11Device) -> Arc<AtomicBool> {
    let listo = Arc::new(AtomicBool::new(false));
    let luid = amd_sr::luid_de(device);
    let bandera = Arc::clone(&listo);
    let hilo = std::thread::Builder::new()
        .name("fluidez-amd".into())
        .spawn(move || {
            let t = Instant::now();
            let r = (|| -> Result<(), String> {
                let (dev, _ctx) = amd_sr::dispositivo(luid)?;
                // SAFETY: dispositivo propio de este hilo, vivo durante el bloque.
                let amf = unsafe { Amf::cargar(dev.as_raw()) }.map_err(|e| e.to_string())?;
                Frc::nuevo(&amf, Formato::Nv12, (1920, 1080)).map_err(|e| e.to_string())?;
                Ok(())
            })();
            match r {
                Ok(()) => tracing::info!(
                    "GPU-Sink: AMD frame interpolation prepared in {:.0} ms",
                    t.elapsed().as_secs_f64() * 1000.0
                ),
                Err(e) => tracing::info!("GPU-Sink: could not prepare AMD FRC: {e}"),
            }
            bandera.store(true, Ordering::Release);
        });
    if hilo.is_err() {
        listo.store(true, Ordering::Release);
    }
    listo
}

/// Temporizador de alta resolución (el de los mensajes de Windows va de 15 ms en 15 ms).
pub(crate) struct Reloj(HANDLE);

impl Reloj {
    pub fn nuevo() -> Option<Reloj> {
        // SAFETY: crea un temporizador propio sin nombre.
        unsafe {
            CreateWaitableTimerExW(
                None,
                PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
        }
        .map(Reloj)
        .map_err(|e| tracing::warn!("GPU-Sink: no high-resolution timer ({e})"))
        .ok()
    }

    /// Se señala dentro de `d`.
    fn armar(&self, d: Duration) {
        // Negativo = relativo, en unidades de 100 ns.
        let t = -((d.as_nanos() / 100).max(1) as i64);
        // SAFETY: temporizador propio y vivo.
        let _ = unsafe { SetWaitableTimer(self.0, &t, 0, None, None, false) };
    }
}

impl Drop for Reloj {
    fn drop(&mut self) {
        // SAFETY: handle propio.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Qué despertó al hilo de render.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Espera {
    /// Hay un mensaje en `msg`.
    Mensaje,
    /// Llegó la hora del fotograma pendiente.
    Plazo,
    /// `WM_QUIT`.
    Salir,
}

/// Como `GetMessageW`, pero sin pasar de `plazo` (si hay plazo y reloj).
pub(crate) fn esperar(msg: &mut MSG, plazo: Option<Instant>, reloj: Option<&Reloj>) -> Espera {
    let (Some(plazo), Some(reloj)) = (plazo, reloj) else {
        return if sys::get_message(msg) {
            Espera::Mensaje
        } else {
            Espera::Salir
        };
    };
    let ahora = Instant::now();
    if plazo <= ahora {
        return Espera::Plazo;
    }
    reloj.armar(plazo - ahora);
    loop {
        // SAFETY: `msg` es válido; mensajes de este hilo.
        if unsafe { PeekMessageW(msg, HWND::default(), 0, 0, PM_REMOVE) }.as_bool() {
            return if msg.message == WM_QUIT {
                Espera::Salir
            } else {
                Espera::Mensaje
            };
        }
        // SAFETY: handle propio y vivo.
        let r = unsafe {
            MsgWaitForMultipleObjectsEx(
                Some(&[reloj.0]),
                INFINITE,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if r.0 != WAIT_OBJECT_0.0 + 1 {
            // El reloj (o un fallo: mejor mostrarlo antes que colgarse).
            return Espera::Plazo;
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use windows::Win32::Foundation::LUID;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

    #[test]
    fn estado_ida_y_vuelta() {
        for e in [
            EstadoFluidez::Apagada,
            EstadoFluidez::Preparando,
            EstadoFluidez::Activa,
            EstadoFluidez::SinMargen,
            EstadoFluidez::NoDisponible,
        ] {
            assert_eq!(EstadoFluidez::desde_u8(e as u8), e);
        }
    }

    #[test]
    fn el_monitor_tiene_que_tener_lugar() {
        // 30 → 60 cabe en 60 Hz; 60 → 120 no, pero sí en 120, 144 y 165 Hz.
        assert!(cabe(Some(60), Some(30.0)));
        assert!(!cabe(Some(60), Some(60.0)));
        assert!(!cabe(Some(100), Some(60.0)));
        assert!(cabe(Some(120), Some(60.0)));
        assert!(cabe(Some(144), Some(60.0)));
        assert!(cabe(Some(165), Some(60.0)));
        // Sin saber los Hz o el ritmo: sí.
        assert!(cabe(None, Some(60.0)));
        assert!(cabe(Some(60), None));
    }

    #[test]
    fn tolerancia_segun_la_muestra() {
        assert_eq!(tolerancia(480 * 270), 25); // 1080p
        assert_eq!(tolerancia(320 * 180), 11); // 720p
        assert_eq!(tolerancia(160 * 90), 8); // 360p
    }

    #[test]
    fn esperar_hasta_el_plazo_sin_mensajes() {
        let reloj = Reloj::nuevo().expect("reloj");
        let mut msg = MSG::default();
        let t0 = Instant::now();
        let r = esperar(&mut msg, Some(t0 + Duration::from_millis(5)), Some(&reloj));
        let d = t0.elapsed();
        assert_eq!(r, Espera::Plazo);
        assert!(d >= Duration::from_millis(4), "{d:?}");
        assert!(d < Duration::from_millis(50), "{d:?}");
        // Un plazo pasado vuelve enseguida.
        assert_eq!(esperar(&mut msg, Some(t0), Some(&reloj)), Espera::Plazo);
    }

    /// LUID de la primera GPU AMD (id PCI 0x1002).
    fn luid_amd() -> Option<LUID> {
        unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let mut i = 0;
            while let Ok(a) = f.EnumAdapters1(i) {
                let d = a.GetDesc1().ok()?;
                if d.VendorId == 0x1002 {
                    return Some(d.AdapterLuid);
                }
                i += 1;
            }
            None
        }
    }

    /// NV12 1920×1080 con un cuadrado blanco de 100×100 en (x0, 490) sobre negro.
    fn cuadro(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, x0: u32) -> Nv12Texture {
        let (w, h) = (1920u32, 1080u32);
        let tex = sys::create_nv12_texture(dev, w, h).unwrap();
        let y: Vec<u8> = (0..h)
            .flat_map(|y| {
                (0..w).map(move |x| {
                    if (x0..x0 + 100).contains(&x) && (490..590).contains(&y) {
                        235
                    } else {
                        16
                    }
                })
            })
            .collect();
        let uv = vec![128u8; (w * h / 2) as usize];
        unsafe { sys::update_nv12(ctx, &tex.texture, &y, w as usize, &uv, w as usize, w, h) }
            .unwrap();
        tex
    }

    /// Centroide x de lo claro en la luma de una textura NV12.
    fn centroide_x(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, tex: &ID3D11Texture2D) -> f64 {
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_USAGE_STAGING,
        };
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut lectura = None;
            dev.CreateTexture2D(&desc, None, Some(&mut lectura))
                .unwrap();
            let lectura = lectura.unwrap();
            ctx.CopyResource(&lectura, tex);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&lectura, 0, D3D11_MAP_READ, 0, Some(&mut m))
                .unwrap();
            let (mut sx, mut s) = (0.0f64, 0.0f64);
            for y in 0..desc.Height as usize {
                let fila = std::slice::from_raw_parts(
                    m.pData.cast::<u8>().add(m.RowPitch as usize * y),
                    desc.Width as usize,
                );
                for (x, &v) in fila.iter().enumerate() {
                    if v > 60 {
                        sx += x as f64 * v as f64;
                        s += v as f64;
                    }
                }
            }
            ctx.Unmap(&lectura, 0);
            sx / s.max(1.0)
        }
    }

    /// Un juego a 30 fps en un stream a 60: cada imagen llega dos veces. Las repetidas no se
    /// interpolan y, entre las distintas, la intermedia queda a mitad de camino.
    #[test]
    #[ignore = "necesita una GPU AMD con el driver Adrenalin"]
    fn fluidez_nv12_en_la_gpu() {
        let luid = luid_amd().expect("sin GPU AMD");
        let (dev, ctx) = amd_sr::dispositivo(Some(luid)).unwrap();
        let shaders = sys::create_shaders(&dev).unwrap();
        let video = (1920u32, 1080u32);
        let xs = [
            300u32, 300, 400, 400, 500, 500, 600, 600, 700, 700, 800, 800,
        ];
        let cuadros: Vec<Nv12Texture> = xs.iter().map(|&x| cuadro(&dev, &ctx, x)).collect();
        let fuente = sys::create_nv12_texture(&dev, video.0, video.1).unwrap();
        let mut f = Fluidez::new();
        let llega = |f: &mut Fluidez, i: usize| {
            unsafe { ctx.CopyResource(&fuente.texture, &cuadros[i].texture) };
            f.llega(&dev, &ctx, &shaders.vs, &fuente, video, Some(165))
        };

        // Mientras el driver compila: sin intermedias.
        let t0 = Instant::now();
        while llega(&mut f, 0) == Mostrar::Real && f.estado() == EstadoFluidez::Preparando {
            assert!(
                t0.elapsed() < Duration::from_secs(60),
                "no se preparó en 60 s"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        eprintln!(
            "preparada a los {:.0} ms",
            t0.elapsed().as_secs_f64() * 1000.0
        );
        assert_ne!(
            f.estado(),
            EstadoFluidez::NoDisponible,
            "falló; mira el log"
        );

        let mut intermedias = Vec::new();
        for (i, &x) in xs.iter().enumerate() {
            std::thread::sleep(Duration::from_millis(16));
            let t = Instant::now();
            let m = llega(&mut f, i);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            eprintln!("x={x}: {m:?} ({ms:.2} ms)");
            if i % 2 == 1 {
                assert_ne!(m, Mostrar::Intermedia, "interpoló una repetida");
            }
            if m == Mostrar::Intermedia {
                let plazo = f.proximo().expect("sin plazo para el real");
                assert!(plazo > Instant::now());
                let medio = &f.trabajo.as_ref().unwrap().medio.texture;
                let izquierda = centroide_x(&dev, &ctx, medio) - 49.5;
                eprintln!(
                    "  intermedia en x ≈ {izquierda:.1} (entre {} y {x})",
                    x - 100
                );
                intermedias.push((x, izquierda));
            }
        }
        assert!(intermedias.len() >= 3, "pocas intermedias: {intermedias:?}");
        for (x, izquierda) in intermedias {
            let ideal = (x - 50) as f64;
            assert!(
                (izquierda - ideal).abs() <= 25.0,
                "la intermedia de {x} quedó en {izquierda:.1} (ideal {ideal})"
            );
        }
        assert_eq!(f.estado(), EstadoFluidez::Activa);
        assert!(f.repetidos >= 5, "repetidos: {}", f.repetidos);
        assert!((15..=40).contains(&f.fps()), "fps distintos: {}", f.fps());

        // Corte de tamaño y apagado: sin restos.
        f.apagar();
        assert_eq!(f.estado(), EstadoFluidez::Apagada);
        assert!(f.fuente().is_none() && f.proximo().is_none());
    }
}
