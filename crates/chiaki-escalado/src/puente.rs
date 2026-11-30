// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Puente D3D11 ↔ D3D12 sin copias: un `ID3D12Device` en el **mismo adaptador** que el
//! `ID3D11Device` del visor, texturas creadas en D3D12 con `D3D12_HEAP_FLAG_SHARED` y abiertas en
//! D3D11 (`OpenSharedResource1`), y una fence compartida (`D3D12_FENCE_FLAG_SHARED` +
//! `OpenSharedFence`) para que cada lado espere al otro **en la GPU**, sin parar la CPU.
//!
//! Orden de un cuadro: D3D11 dibuja/calcula en las texturas compartidas → `Signal(n)` en D3D11 →
//! la cola de D3D12 `Wait(n)` → D3D12 graba y ejecuta → `Signal(n + 1)` → D3D11 `Wait(n + 1)` →
//! D3D11 lee la salida. Las texturas compartidas quedan en `COMMON` entre un lado y el otro.

use std::mem::ManuallyDrop;

use windows::Win32::Foundation::{CloseHandle, GENERIC_ALL, HANDLE};
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_12_0};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11Device1, ID3D11Device5, ID3D11DeviceContext, ID3D11DeviceContext4,
    ID3D11Fence, ID3D11Texture2D,
};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIAdapter, IDXGIDevice};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::{Interface, Result};

/// Listas de comandos en vuelo a la vez (antes de esperar a la GPU para reusar una).
const EN_VUELO: usize = 3;

/// Una textura que ven los dos dispositivos.
pub struct Compartida {
    pub d3d12: ID3D12Resource,
    pub d3d11: ID3D11Texture2D,
    pub ancho: u32,
    pub alto: u32,
    pub formato: DXGI_FORMAT,
}

/// El dispositivo D3D12 junto al D3D11 del visor.
pub struct Puente {
    pub disp12: ID3D12Device,
    pub cola: ID3D12CommandQueue,
    pub disp11: ID3D11Device,
    pub ctx11: ID3D11DeviceContext,
    ctx11_4: ID3D11DeviceContext4,
    valla12: ID3D12Fence,
    valla11: ID3D11Fence,
    valor: u64,
    asignadores: Vec<(ID3D12CommandAllocator, u64)>,
    turno: usize,
    lista: ID3D12GraphicsCommandList,
    evento: HANDLE,
}

impl Puente {
    /// D3D12 en el adaptador de `disp11`.
    pub fn nuevo(disp11: &ID3D11Device) -> Result<Puente> {
        // SAFETY: llamadas COM sobre objetos vivos; los handles compartidos se cierran tras
        // abrirlos (los objetos abiertos guardan su propia referencia).
        unsafe {
            let adaptador: IDXGIAdapter = disp11.cast::<IDXGIDevice>()?.GetAdapter()?;
            let mut disp12: Option<ID3D12Device> = None;
            if D3D12CreateDevice(&adaptador, D3D_FEATURE_LEVEL_12_0, &mut disp12).is_err() {
                D3D12CreateDevice(&adaptador, D3D_FEATURE_LEVEL_11_0, &mut disp12)?;
            }
            let disp12 = disp12.ok_or_else(windows::core::Error::empty)?;
            let cola: ID3D12CommandQueue =
                disp12.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    Priority: D3D12_COMMAND_QUEUE_PRIORITY_HIGH.0,
                    Flags: D3D12_COMMAND_QUEUE_FLAG_NONE,
                    NodeMask: 0,
                })?;
            let valla12: ID3D12Fence = disp12.CreateFence(0, D3D12_FENCE_FLAG_SHARED)?;
            let h = disp12.CreateSharedHandle(&valla12, None, GENERIC_ALL.0, None)?;
            let mut valla11: Option<ID3D11Fence> = None;
            let r = disp11
                .cast::<ID3D11Device5>()
                .and_then(|d| d.OpenSharedFence(h, &mut valla11));
            let _ = CloseHandle(h);
            r?;
            let valla11 = valla11.ok_or_else(windows::core::Error::empty)?;
            let ctx11 = disp11.GetImmediateContext()?;
            let ctx11_4: ID3D11DeviceContext4 = ctx11.cast()?;
            let asignadores = (0..EN_VUELO)
                .map(|_| {
                    disp12
                        .CreateCommandAllocator::<ID3D12CommandAllocator>(
                            D3D12_COMMAND_LIST_TYPE_DIRECT,
                        )
                        .map(|a| (a, 0))
                })
                .collect::<Result<Vec<_>>>()?;
            let lista: ID3D12GraphicsCommandList = disp12.CreateCommandList(
                0,
                D3D12_COMMAND_LIST_TYPE_DIRECT,
                &asignadores[0].0,
                None,
            )?;
            lista.Close()?;
            let evento = CreateEventW(None, false, false, None)?;
            Ok(Puente {
                disp12,
                cola,
                disp11: disp11.clone(),
                ctx11,
                ctx11_4,
                valla12,
                valla11,
                valor: 0,
                asignadores,
                turno: 0,
                lista,
                evento,
            })
        }
    }

    /// Textura `ancho`×`alto` en memoria de la GPU, compartida con D3D11.
    ///
    /// D3D11 solo abre (`OpenSharedResource1`) texturas de D3D12 con `ALLOW_RENDER_TARGET`, y si
    /// además llevan `ALLOW_UNORDERED_ACCESS` (o son de formatos como `R16G16_FLOAT` o
    /// `R32_FLOAT`), solo con `ALLOW_SIMULTANEOUS_ACCESS`; si no, `E_INVALIDARG` (probado en una
    /// RX 9060 XT con el driver 26.11.2). Así que siempre van con el primero, y con el segundo si
    /// llevan UAV. Las de acceso simultáneo no se comprimen y no necesitan barreras de estado.
    pub fn textura(
        &self,
        ancho: u32,
        alto: u32,
        formato: DXGI_FORMAT,
        banderas: D3D12_RESOURCE_FLAGS,
    ) -> std::result::Result<Compartida, String> {
        let monton = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Alignment: 0,
            Width: u64::from(ancho),
            Height: alto,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: formato,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: if banderas.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) {
                banderas | D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS
            } else {
                banderas
            } | D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
        };
        // SAFETY: descripción válida; el handle compartido se cierra tras abrirlo en D3D11.
        unsafe {
            let mut r: Option<ID3D12Resource> = None;
            self.disp12.CreateCommittedResource(
                &monton,
                D3D12_HEAP_FLAG_SHARED,
                &desc,
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut r,
            )
            .map_err(|e| format!("CreateCommittedResource: {e}"))?;
            let d3d12 = r.ok_or("null resource")?;
            let h = self
                .disp12
                .CreateSharedHandle(&d3d12, None, GENERIC_ALL.0, None)
                .map_err(|e| format!("CreateSharedHandle: {e}"))?;
            let abierta = self
                .disp11
                .cast::<ID3D11Device1>()
                .and_then(|d| d.OpenSharedResource1::<ID3D11Texture2D>(h));
            let _ = CloseHandle(h);
            Ok(Compartida {
                d3d12,
                d3d11: abierta.map_err(|e| format!("OpenSharedResource1: {e}"))?,
                ancho,
                alto,
                formato,
            })
        }
    }

    /// Lo encolado en D3D11 hasta ahora pasa a D3D12: la cola de D3D12 espera (en la GPU) a que
    /// termine.
    pub fn de_d3d11_a_d3d12(&mut self) -> Result<()> {
        self.valor += 1;
        // SAFETY: fences del mismo par de dispositivos; el contexto inmediato es de este hilo.
        unsafe {
            self.ctx11_4.Signal(&self.valla11, self.valor)?;
            self.ctx11.Flush();
            self.cola.Wait(&self.valla12, self.valor)
        }
    }

    /// Lista de comandos lista para grabar (reusa un asignador cuando la GPU ya lo soltó).
    pub fn empezar(&mut self) -> Result<&ID3D12GraphicsCommandList> {
        self.turno = (self.turno + 1) % self.asignadores.len();
        let (asignador, usado) = self.asignadores[self.turno].clone();
        self.esperar_cpu(usado)?;
        // SAFETY: la GPU terminó con este asignador (se esperó arriba).
        unsafe {
            asignador.Reset()?;
            self.lista.Reset(&asignador, None)?;
        }
        Ok(&self.lista)
    }

    /// Ejecuta lo grabado y hace que D3D11 espere (en la GPU) a que termine.
    pub fn enviar(&mut self) -> Result<()> {
        // SAFETY: lista grabada en este hilo; fences del par.
        unsafe {
            self.lista.Close()?;
            let l: ID3D12CommandList = self.lista.cast()?;
            self.cola.ExecuteCommandLists(&[Some(l)]);
            self.valor += 1;
            self.cola.Signal(&self.valla12, self.valor)?;
            self.asignadores[self.turno].1 = self.valor;
            self.ctx11_4.Wait(&self.valla11, self.valor)
        }
    }

    /// Espera en la CPU a que la GPU llegue a `valor` de la fence.
    pub fn esperar_cpu(&self, valor: u64) -> Result<()> {
        // SAFETY: fence y evento propios.
        unsafe {
            if self.valla12.GetCompletedValue() >= valor {
                return Ok(());
            }
            self.valla12.SetEventOnCompletion(valor, self.evento)?;
            WaitForSingleObject(self.evento, INFINITE);
        }
        Ok(())
    }

    /// Espera en la CPU a que la GPU termine todo lo enviado por los dos lados.
    pub fn esperar_todo(&mut self) -> Result<()> {
        self.de_d3d11_a_d3d12()?;
        self.valor += 1;
        // SAFETY: cola y fence propias.
        unsafe { self.cola.Signal(&self.valla12, self.valor)? };
        self.esperar_cpu(self.valor)
    }

    /// Último valor señalado por D3D12.
    pub fn valor(&self) -> u64 {
        self.valor
    }
}

impl Drop for Puente {
    fn drop(&mut self) {
        // Que la GPU no siga usando nada de lo que se suelta.
        if let Err(e) = self.esperar_todo() {
            tracing::warn!("upscale: waiting for the GPU on drop: {e}");
        }
        // SAFETY: evento propio, se cierra una vez.
        let _ = unsafe { CloseHandle(self.evento) };
    }
}

/// Barrera de transición de todo `r` de `antes` a `despues`.
pub fn transicion(
    r: &ID3D12Resource,
    antes: D3D12_RESOURCE_STATES,
    despues: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: se copia el puntero sin sumar referencia; la barrera vive menos que
                // `r` y `ManuallyDrop` evita soltarla de más.
                pResource: unsafe { std::mem::transmute_copy(r) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: antes,
                StateAfter: despues,
            }),
        },
    }
}
