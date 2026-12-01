// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! «Candado del HUD» de la fluidez, en D3D11 con compute shaders propios (`cerrojo.hlsl`).
//!
//! La interpolación (FRC o FSR FG) deforma lo que no se mueve cuando el fondo sí: marcadores,
//! minimapas, letras. Aquí cada píxel lleva cuánto hace que no cambia entre reales; donde hace
//! rato que está quieto y hay bordes marcados, la imagen generada toma el píxel real. Como solo
//! se toca donde el real anterior y el nuevo son iguales, ahí la intermedia correcta es esa
//! misma: no se pierde nada. Idea de PushFPS (`HudLock`; GPL-3.0, el código es propio).
//!
//! Además, toda intermedia pasa por aquí y queda en una textura propia, por turnos: así puede
//! esperar en la cola hasta su hora aunque FRC y FSR FG reusen las suyas en el cuadro siguiente.

use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R32_FLOAT,
    DXGI_SAMPLE_DESC,
};
use windows::core::{PCSTR, Result, s};

const SHADER: &str = include_str!("cerrojo.hlsl");

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Constantes {
    tam: [u32; 2],
    fuerza: f32,
    reiniciar: f32,
}

struct Textura {
    _tex: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    uav: ID3D11UnorderedAccessView,
}

pub struct Cerrojo {
    disp: ID3D11Device,
    ctx: ID3D11DeviceContext,
    cs_quieto: ID3D11ComputeShader,
    cs_cerrar: ID3D11ComputeShader,
    cb: ID3D11Buffer,
    tam: (u32, u32),
    formato: DXGI_FORMAT,
    /// Cuánto hace que no cambia cada píxel (0 a 1).
    quietud: Textura,
    /// Las intermedias ya pasadas, por turnos.
    salidas: Vec<Textura>,
    siguiente: usize,
    reiniciar: bool,
}

fn compilar(entrada: PCSTR) -> Result<Vec<u8>> {
    let mut codigo: Option<ID3DBlob> = None;
    let mut errores: Option<ID3DBlob> = None;
    // SAFETY: el texto vive durante la llamada; los blobs se leen dentro de su tamaño.
    unsafe {
        let r = D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            s!("cerrojo.hlsl"),
            None,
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

fn sombreador(disp: &ID3D11Device, entrada: PCSTR) -> Result<ID3D11ComputeShader> {
    let codigo = compilar(entrada)?;
    let mut cs = None;
    // SAFETY: bytecode recién compilado.
    unsafe { disp.CreateComputeShader(&codigo, None, Some(&mut cs))? };
    cs.ok_or_else(windows::core::Error::empty)
}

fn textura(disp: &ID3D11Device, (w, h): (u32, u32), formato: DXGI_FORMAT) -> Result<Textura> {
    // SAFETY: descripción válida; textura de la GPU para leer y escribir desde compute.
    unsafe {
        let mut tex = None;
        disp.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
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
        Ok(Textura {
            _tex: tex,
            srv: srv.ok_or_else(windows::core::Error::empty)?,
            uav: uav.ok_or_else(windows::core::Error::empty)?,
        })
    }
}

impl Cerrojo {
    /// Para imágenes de `tam` en `disp` (el del visor). Las salidas van en BGRA8 si la tarjeta
    /// puede escribirlo desde compute (casi todas); si no, en RGBA8 (se dibujan igual).
    pub fn nuevo(disp: &ID3D11Device, tam: (u32, u32)) -> Result<Cerrojo> {
        // SAFETY: consulta sin efectos.
        let bgra = unsafe { disp.CheckFormatSupport(DXGI_FORMAT_B8G8R8A8_UNORM) }.is_ok_and(|f| {
            f & D3D11_FORMAT_SUPPORT_TYPED_UNORDERED_ACCESS_VIEW.0 as u32 != 0
        });
        let formato = if bgra {
            DXGI_FORMAT_B8G8R8A8_UNORM
        } else {
            DXGI_FORMAT_R8G8B8A8_UNORM
        };
        // SAFETY: creación de un búfer con una descripción válida.
        let cb = unsafe {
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
            cb.ok_or_else(windows::core::Error::empty)?
        };
        Ok(Cerrojo {
            disp: disp.clone(),
            // SAFETY: el contexto inmediato del dispositivo.
            ctx: unsafe { disp.GetImmediateContext()? },
            cs_quieto: sombreador(disp, s!("cs_quieto"))?,
            cs_cerrar: sombreador(disp, s!("cs_cerrar"))?,
            cb,
            tam,
            formato,
            quietud: textura(disp, tam, DXGI_FORMAT_R32_FLOAT)?,
            salidas: Vec::new(),
            siguiente: 0,
            reiniciar: true,
        })
    }

    pub fn tam(&self) -> (u32, u32) {
        self.tam
    }

    /// Lo que venga después no sigue a lo anterior (corte): la quietud empieza de cero.
    pub fn reiniciar(&mut self) {
        self.reiniciar = true;
    }

    fn constantes(&self, fuerza: f32, reiniciar: bool) {
        let c = Constantes {
            tam: [self.tam.0, self.tam.1],
            fuerza,
            reiniciar: if reiniciar { 1.0 } else { 0.0 },
        };
        // SAFETY: búfer propio del tamaño de `Constantes` (redondeado a 16).
        unsafe {
            self.ctx
                .UpdateSubresource(&self.cb, 0, None, (&c as *const Constantes).cast(), 0, 0);
        }
    }

    fn grupos(&self) -> (u32, u32) {
        (self.tam.0.div_ceil(8), self.tam.1.div_ceil(8))
    }

    /// Par nuevo de reales (`a` el anterior, `b` el nuevo, del tamaño de [`Cerrojo::tam`]):
    /// actualiza la quietud. Una vez por par, antes de [`Cerrojo::aplicar`].
    pub fn par(&mut self, a: &ID3D11ShaderResourceView, b: &ID3D11ShaderResourceView) {
        self.constantes(0.0, self.reiniciar);
        self.reiniciar = false;
        let (x, y) = self.grupos();
        // SAFETY: recursos del mismo dispositivo; se desenlazan al terminar.
        unsafe {
            self.ctx.CSSetShader(&self.cs_quieto, None);
            self.ctx.CSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            self.ctx
                .CSSetShaderResources(0, Some(&[Some(a.clone()), Some(b.clone())]));
            self.ctx.CSSetUnorderedAccessViews(
                0,
                1,
                Some(&Some(self.quietud.uav.clone())),
                None,
            );
            self.ctx.Dispatch(x, y, 1);
            self.ctx.CSSetShaderResources(0, Some(&[None, None]));
            self.ctx.CSSetUnorderedAccessViews(0, 1, Some(&None), None);
        }
    }

    /// Pasa `g` (generada entre el par de [`Cerrojo::par`], que termina en `b`) a la siguiente
    /// salida propia y la devuelve. `fuerza` 0 = copia tal cual (candado apagado). `vivas`:
    /// cuántas salidas tienen que seguir vivas a la vez (las que esperan en la cola).
    pub fn aplicar(
        &mut self,
        g: &ID3D11ShaderResourceView,
        b: &ID3D11ShaderResourceView,
        fuerza: f32,
        vivas: usize,
    ) -> Result<ID3D11ShaderResourceView> {
        while self.salidas.len() < vivas.max(1) {
            self.salidas.push(textura(&self.disp, self.tam, self.formato)?);
        }
        let i = self.siguiente % self.salidas.len();
        self.siguiente = i + 1;
        let o = &self.salidas[i];
        self.constantes(fuerza, false);
        let (x, y) = self.grupos();
        // SAFETY: recursos del mismo dispositivo; se desenlazan al terminar.
        unsafe {
            self.ctx.CSSetShader(&self.cs_cerrar, None);
            self.ctx.CSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            self.ctx.CSSetShaderResources(
                0,
                Some(&[
                    None,
                    Some(b.clone()),
                    Some(g.clone()),
                    Some(self.quietud.srv.clone()),
                ]),
            );
            self.ctx
                .CSSetUnorderedAccessViews(1, 1, Some(&Some(o.uav.clone())), None);
            self.ctx.Dispatch(x, y, 1);
            self.ctx
                .CSSetShaderResources(0, Some(&[None, None, None, None]));
            self.ctx.CSSetUnorderedAccessViews(1, 1, Some(&None), None);
        }
        Ok(o.srv.clone())
    }

    /// Memoria de la GPU que usa (bytes), para el registro.
    pub fn memoria(&self) -> u64 {
        let px = u64::from(self.tam.0) * u64::from(self.tam.1);
        px * 4 * (1 + self.salidas.len() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::HMODULE;
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0};

    const W: u32 = 64;
    const H: u32 = 32;

    /// Dispositivo WARP (en la CPU): la prueba no usa la GPU y corre también en el CI.
    fn warp() -> (ID3D11Device, ID3D11DeviceContext) {
        let (mut d, mut c) = (None, None);
        // SAFETY: parámetros válidos; punteros de salida propios.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut d),
                None,
                Some(&mut c),
            )
            .expect("WARP");
        }
        (d.unwrap(), c.unwrap())
    }

    /// Imagen gris (r = g = b, así da igual BGRA o RGBA) de `W` × `H`.
    fn imagen(d: &ID3D11Device, f: impl Fn(u32, u32) -> u8) -> ID3D11ShaderResourceView {
        let mut px = Vec::with_capacity((W * H * 4) as usize);
        for y in 0..H {
            for x in 0..W {
                let v = f(x, y);
                px.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: W,
            Height: H,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let datos = D3D11_SUBRESOURCE_DATA {
            pSysMem: px.as_ptr().cast(),
            SysMemPitch: W * 4,
            SysMemSlicePitch: 0,
        };
        // SAFETY: descripción y datos válidos (viven durante la llamada).
        unsafe {
            let mut tex = None;
            d.CreateTexture2D(&desc, Some(&datos), Some(&mut tex)).unwrap();
            let mut srv = None;
            d.CreateShaderResourceView(&tex.unwrap(), None, Some(&mut srv))
                .unwrap();
            srv.unwrap()
        }
    }

    /// El canal verde de la imagen de `v` (gris: vale para BGRA y RGBA).
    fn leer(d: &ID3D11Device, c: &ID3D11DeviceContext, v: &ID3D11ShaderResourceView) -> Vec<u8> {
        // SAFETY: recursos de prueba del mismo dispositivo; lectura dentro del mapeo.
        unsafe {
            let tex: ID3D11Texture2D = v.GetResource().unwrap().cast().unwrap();
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);
            let copia_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..desc
            };
            let mut copia = None;
            d.CreateTexture2D(&copia_desc, None, Some(&mut copia)).unwrap();
            let copia = copia.unwrap();
            c.CopyResource(&copia, &tex);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            c.Map(&copia, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
            let mut out = Vec::new();
            for y in 0..H as usize {
                for x in 0..W as usize {
                    out.push(*m.pData.cast::<u8>().add(y * m.RowPitch as usize + x * 4 + 1));
                }
            }
            c.Unmap(&copia, 0);
            out
        }
    }

    /// Fondo que se mueve (ruido desplazado `dx`) con un «marcador» quieto y de mucho contraste
    /// (tablero blanco y negro) en x 8..24, y 8..16.
    fn escena(dx: u32, hud: bool) -> impl Fn(u32, u32) -> u8 {
        move |x, y| {
            if hud && (8..24).contains(&x) && (8..16).contains(&y) {
                return if ((x / 2) + (y / 2)) % 2 == 0 { 250 } else { 10 };
            }
            let h = (x + dx).wrapping_mul(2_654_435_761).wrapping_add(y.wrapping_mul(40_503));
            60 + (h >> 25) as u8 % 120
        }
    }

    /// Donde el marcador lleva rato quieto, la generada (aquí con el marcador borroneado en gris)
    /// toma el píxel real; el fondo que se mueve queda como se generó. Con el candado apagado,
    /// todo como se generó.
    #[test]
    fn el_hud_quieto_queda_como_el_real() {
        let (d, c) = warp();
        let mut k = Cerrojo::nuevo(&d, (W, H)).expect("cerrojo");
        // Pares de reales: el fondo se mueve 3 px por par; el marcador no.
        let mut a = imagen(&d, escena(0, true));
        for i in 1..=16 {
            let b = imagen(&d, escena(3 * i, true));
            k.par(&a, &b);
            a = b;
        }
        let b = a;
        // La generada: el fondo a mitad de camino y el marcador deformado (gris).
        let g = imagen(&d, |x, y| {
            if (8..24).contains(&x) && (8..16).contains(&y) {
                128
            } else {
                escena(3 * 16 - 1, false)(x, y)
            }
        });
        let real = leer(&d, &c, &b);
        let generada = leer(&d, &c, &g);
        let con = leer(&d, &c, &k.aplicar(&g, &b, 1.0, 1).unwrap());
        let sin = leer(&d, &c, &k.aplicar(&g, &b, 0.0, 1).unwrap());
        let i = |x: u32, y: u32| (y * W + x) as usize;
        // Dentro del marcador (sin su borde, que toca el fondo que se mueve): el real.
        for y in 10..14 {
            for x in 10..22 {
                assert_eq!(con[i(x, y)], real[i(x, y)], "marcador ({x}, {y})");
            }
        }
        // El fondo que se mueve: como se generó.
        for y in 20..H {
            for x in 0..W {
                assert_eq!(con[i(x, y)], generada[i(x, y)], "fondo ({x}, {y})");
            }
        }
        // Apagado: todo como se generó.
        assert_eq!(sin, generada);
        // Tras un corte, nada quieto: como se generó.
        k.reiniciar();
        k.par(&b, &b);
        let tras_corte = leer(&d, &c, &k.aplicar(&g, &b, 1.0, 1).unwrap());
        assert_eq!(tras_corte, generada);
        // Las salidas van por turnos y siguen vivas: 3 a la vez.
        let v1 = k.aplicar(&g, &b, 0.0, 3).unwrap();
        let v2 = k.aplicar(&g, &b, 0.0, 3).unwrap();
        let v3 = k.aplicar(&g, &b, 0.0, 3).unwrap();
        assert!(v1 != v2 && v2 != v3 && v1 != v3);
        assert!(k.memoria() > 0);
    }
}
