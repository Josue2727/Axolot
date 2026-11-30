// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Flujo óptico en D3D11 (compute shaders propios, `flujo.hlsl`): de dos cuadros RGB
//! consecutivos, un vector por píxel (en píxeles, `anterior = actual + v`) en una textura
//! `R16G16_FLOAT`, que es lo que FSR espera como vectores de movimiento.
//!
//! Corre en el mismo dispositivo y contexto inmediato que el visor, antes de pasarle el turno a
//! D3D12. Ver el shader para el algoritmo.

use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::{D3D_SHADER_MACRO, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R16_FLOAT, DXGI_FORMAT_R32G32_FLOAT, DXGI_SAMPLE_DESC,
};
use windows::core::{PCSTR, Result, s};

const SHADER: &str = include_str!("flujo.hlsl");

/// Niveles de la pirámide como mucho (1080p: 1920 → 120 de ancho en el más grueso).
const NIVELES: usize = 5;
/// El nivel más grueso no baja de esto (ancho y alto).
const MINIMO: u32 = 32;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Constantes {
    tam: [u32; 2],
    bloques: [u32; 2],
    tam_padre: [u32; 2],
    radio: i32,
    hay_padre: u32,
    subpixel: u32,
    lambda: f32,
    sesgo_cero: f32,
    margen: f32,
}

/// Una textura con su vista de lectura y de escritura.
struct Nivel {
    _tex: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    uav: ID3D11UnorderedAccessView,
    ancho: u32,
    alto: u32,
}

/// Cuántos niveles para un video de `ancho`×`alto`.
pub fn niveles(ancho: u32, alto: u32) -> usize {
    let mut n = 1;
    let (mut w, mut h) = (ancho, alto);
    while n < NIVELES && w / 2 >= MINIMO && h / 2 >= MINIMO {
        w = w.div_ceil(2);
        h = h.div_ceil(2);
        n += 1;
    }
    n
}

/// Radio de búsqueda de un nivel: amplio en el más grueso, ±1 en el fino (más los candidatos de
/// arriba). Así caben en los 64 hilos del grupo: (2r + 1)² + 5.
pub fn radio(nivel: usize, niveles: usize) -> i32 {
    if nivel + 1 == niveles {
        3
    } else if nivel == 0 {
        1
    } else {
        2
    }
}

pub struct Flujo {
    disp: ID3D11Device,
    ctx: ID3D11DeviceContext,
    cs_luma: ID3D11ComputeShader,
    cs_reducir: ID3D11ComputeShader,
    cs_bloques: ID3D11ComputeShader,
    cs_pixeles: ID3D11ComputeShader,
    cb: ID3D11Buffer,
    lineal: ID3D11SamplerState,
    /// Dos pirámides de luma: la del cuadro actual y la del anterior (se turnan).
    piramides: [Vec<Nivel>; 2],
    /// Vectores por bloque de cada nivel.
    vectores: Vec<Nivel>,
    actual: usize,
    hay_anterior: bool,
    pub ancho: u32,
    pub alto: u32,
}

fn compilar(entrada: PCSTR, macro_: PCSTR) -> Result<Vec<u8>> {
    let macros = [
        D3D_SHADER_MACRO {
            Name: macro_,
            Definition: s!("1"),
        },
        D3D_SHADER_MACRO::default(),
    ];
    let mut codigo: Option<ID3DBlob> = None;
    let mut errores: Option<ID3DBlob> = None;
    // SAFETY: el texto y las macros viven durante la llamada; los blobs se leen en su tamaño.
    unsafe {
        let r = D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            s!("flujo.hlsl"),
            Some(macros.as_ptr()),
            None,
            entrada,
            s!("cs_5_0"),
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut codigo,
            Some(&mut errores),
        );
        if let Err(e) = r {
            let detalle = errores
                .map(|b| {
                    String::from_utf8_lossy(std::slice::from_raw_parts(
                        b.GetBufferPointer().cast::<u8>(),
                        b.GetBufferSize(),
                    ))
                    .into_owned()
                })
                .unwrap_or_default();
            return Err(windows::core::Error::new(e.code(), detalle));
        }
        let b = codigo.ok_or_else(windows::core::Error::empty)?;
        Ok(std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize()).to_vec())
    }
}

fn sombreador(disp: &ID3D11Device, entrada: PCSTR, macro_: PCSTR) -> Result<ID3D11ComputeShader> {
    let codigo = compilar(entrada, macro_)?;
    let mut cs = None;
    // SAFETY: bytecode recién compilado.
    unsafe { disp.CreateComputeShader(&codigo, None, Some(&mut cs))? };
    cs.ok_or_else(windows::core::Error::empty)
}

fn nivel(disp: &ID3D11Device, ancho: u32, alto: u32, formato: DXGI_FORMAT) -> Result<Nivel> {
    // SAFETY: descripción válida; textura de la GPU para leer y escribir desde compute.
    unsafe {
        let mut tex = None;
        disp.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: ancho,
                Height: alto,
                MipLevels: 1,
                ArraySize: 1,
                Format: formato,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_UNORDERED_ACCESS.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            },
            None,
            Some(&mut tex),
        )?;
        let tex: ID3D11Texture2D = tex.ok_or_else(windows::core::Error::empty)?;
        let (mut srv, mut uav) = (None, None);
        disp.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
        disp.CreateUnorderedAccessView(&tex, None, Some(&mut uav))?;
        Ok(Nivel {
            _tex: tex,
            srv: srv.ok_or_else(windows::core::Error::empty)?,
            uav: uav.ok_or_else(windows::core::Error::empty)?,
            ancho,
            alto,
        })
    }
}

impl Flujo {
    /// Para cuadros de `ancho`×`alto`.
    pub fn nuevo(disp: &ID3D11Device, ancho: u32, alto: u32) -> Result<Flujo> {
        let n = niveles(ancho, alto);
        let piramide = || -> Result<Vec<Nivel>> {
            let (mut w, mut h) = (ancho, alto);
            let mut v = Vec::with_capacity(n);
            for _ in 0..n {
                v.push(nivel(disp, w, h, DXGI_FORMAT_R16_FLOAT)?);
                w = w.div_ceil(2);
                h = h.div_ceil(2);
            }
            Ok(v)
        };
        let piramides = [piramide()?, piramide()?];
        let vectores = piramides[0]
            .iter()
            .map(|l| {
                nivel(
                    disp,
                    l.ancho.div_ceil(8),
                    l.alto.div_ceil(8),
                    DXGI_FORMAT_R32G32_FLOAT,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        // SAFETY: creación de estados y búfer con descripciones válidas.
        unsafe {
            let mut cb = None;
            disp.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: std::mem::size_of::<Constantes>().next_multiple_of(16) as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut cb),
            )?;
            let mut lineal = None;
            disp.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut lineal),
            )?;
            Ok(Flujo {
                disp: disp.clone(),
                ctx: disp.GetImmediateContext()?,
                cs_luma: sombreador(disp, s!("cs_luma"), s!("ETAPA_LUMA"))?,
                cs_reducir: sombreador(disp, s!("cs_reducir"), s!("ETAPA_REDUCIR"))?,
                cs_bloques: sombreador(disp, s!("cs_bloques"), s!("ETAPA_BLOQUES"))?,
                cs_pixeles: sombreador(disp, s!("cs_pixeles"), s!("ETAPA_PIXELES"))?,
                cb: cb.ok_or_else(windows::core::Error::empty)?,
                lineal: lineal.ok_or_else(windows::core::Error::empty)?,
                piramides,
                vectores,
                actual: 0,
                hay_anterior: false,
                ancho,
                alto,
            })
        }
    }

    /// Dispositivo en el que corre.
    pub fn dispositivo(&self) -> &ID3D11Device {
        &self.disp
    }

    /// Bytes de memoria de la GPU que usa (pirámides y vectores por bloque).
    pub fn memoria(&self) -> u64 {
        let luma: u64 = self.piramides[0]
            .iter()
            .map(|l| u64::from(l.ancho) * u64::from(l.alto) * 2)
            .sum();
        let vectores: u64 = self
            .vectores
            .iter()
            .map(|l| u64::from(l.ancho) * u64::from(l.alto) * 8)
            .sum();
        2 * luma + vectores
    }

    fn constantes(&self, c: &Constantes) {
        // SAFETY: búfer propio del tamaño de `Constantes` (redondeado a 16).
        unsafe {
            self.ctx
                .UpdateSubresource(&self.cb, 0, None, (c as *const Constantes).cast(), 0, 0)
        };
    }

    #[allow(clippy::too_many_arguments)]
    fn despachar(
        &self,
        cs: &ID3D11ComputeShader,
        srvs: &[Option<ID3D11ShaderResourceView>],
        uav: &ID3D11UnorderedAccessView,
        c: &Constantes,
        x: u32,
        y: u32,
    ) {
        self.constantes(c);
        // SAFETY: recursos del mismo dispositivo; se desenlazan al terminar para que la próxima
        // pasada pueda leer lo que esta escribió.
        unsafe {
            self.ctx.CSSetShader(cs, None);
            self.ctx.CSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            self.ctx.CSSetShaderResources(0, Some(srvs));
            self.ctx
                .CSSetUnorderedAccessViews(0, 1, Some(&Some(uav.clone())), None);
            self.ctx.CSSetSamplers(0, Some(&[Some(self.lineal.clone())]));
            self.ctx.Dispatch(x, y, 1);
            self.ctx.CSSetShaderResources(0, Some(&[None, None, None]));
            self.ctx.CSSetUnorderedAccessViews(0, 1, Some(&None), None);
        }
    }

    /// Vectores de movimiento de `color` (el cuadro nuevo, RGB) respecto del anterior, en
    /// `salida` (`R16G16_FLOAT` del tamaño del video). Con `reiniciar` (o sin cuadro anterior)
    /// salen en cero.
    pub fn calcular(
        &mut self,
        color: &ID3D11ShaderResourceView,
        salida: &ID3D11UnorderedAccessView,
        reiniciar: bool,
    ) {
        self.actual ^= 1;
        let cur = &self.piramides[self.actual];
        let ant = &self.piramides[self.actual ^ 1];
        let grupos = |v: u32| v.div_ceil(8);
        // 1 y 2: pirámide del cuadro nuevo.
        let c = Constantes {
            tam: [self.ancho, self.alto],
            ..Default::default()
        };
        self.despachar(
            &self.cs_luma,
            &[Some(color.clone())],
            &cur[0].uav,
            &c,
            grupos(self.ancho),
            grupos(self.alto),
        );
        for k in 1..cur.len() {
            let c = Constantes {
                tam: [cur[k].ancho, cur[k].alto],
                tam_padre: [cur[k - 1].ancho, cur[k - 1].alto],
                ..Default::default()
            };
            self.despachar(
                &self.cs_reducir,
                &[Some(cur[k - 1].srv.clone())],
                &cur[k].uav,
                &c,
                grupos(cur[k].ancho),
                grupos(cur[k].alto),
            );
        }
        if reiniciar || !self.hay_anterior {
            self.hay_anterior = true;
            // SAFETY: UAV propia de la salida; cero = sin movimiento.
            unsafe {
                self.ctx
                    .ClearUnorderedAccessViewFloat(salida, &[0.0, 0.0, 0.0, 0.0])
            };
            return;
        }
        // 3: bloques, del nivel más grueso al más fino.
        let n = cur.len();
        for k in (0..n).rev() {
            let v = &self.vectores[k];
            let padre = self.vectores.get(k + 1);
            let c = Constantes {
                tam: [cur[k].ancho, cur[k].alto],
                bloques: [v.ancho, v.alto],
                tam_padre: padre.map_or([1, 1], |p| [p.ancho, p.alto]),
                radio: radio(k, n),
                hay_padre: u32::from(padre.is_some()),
                subpixel: u32::from(k == 0),
                // En luma 0–1 por píxel de distancia: casi nada, desempata.
                lambda: 0.0005,
                sesgo_cero: 0.0015,
                margen: 0.0,
            };
            self.despachar(
                &self.cs_bloques,
                &[
                    Some(cur[k].srv.clone()),
                    Some(ant[k].srv.clone()),
                    padre.map(|p| p.srv.clone()),
                ],
                &v.uav,
                &c,
                v.ancho,
                v.alto,
            );
        }
        // 4: por píxel.
        let v0 = &self.vectores[0];
        let c = Constantes {
            tam: [self.ancho, self.alto],
            bloques: [v0.ancho, v0.alto],
            // Suma de 9 píxeles: el bloque tiene que ganar por ~0,3 % de luma por píxel.
            margen: 0.025,
            ..Default::default()
        };
        self.despachar(
            &self.cs_pixeles,
            &[
                Some(cur[0].srv.clone()),
                Some(ant[0].srv.clone()),
                Some(v0.srv.clone()),
            ],
            salida,
            &c,
            grupos(self.ancho),
            grupos(self.alto),
        );
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn niveles_y_radios() {
        assert_eq!(niveles(1920, 1080), 5);
        assert_eq!(niveles(1280, 720), 5);
        assert_eq!(niveles(64, 64), 2);
        assert_eq!(niveles(8, 4), 1);
        // (2r + 1)² + 5 candidatos tienen que caber en 64 hilos.
        for n in 1..=NIVELES {
            for k in 0..n {
                let r = radio(k, n);
                assert!((2 * r + 1).pow(2) + 5 <= 64, "nivel {k} de {n}: r = {r}");
            }
        }
        assert_eq!(radio(0, 5), 1);
        assert_eq!(radio(4, 5), 3);
        assert_eq!(radio(0, 1), 3);
    }
}
