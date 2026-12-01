// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Capa privada encima del visor: avisos y menú rápido. Es una ventana aparte, transparente
//! al ratón y marcada con `WDA_EXCLUDEFROMCAPTURE`: tú la ves, pero no sale en la grabación de
//! OBS (que captura la cadena del visor), ni al compartir la ventana o la pantalla en Discord.
//! Solo existe mientras hay algo que mostrar; el resto del tiempo el visor sigue en
//! «Independent Flip» sin nada encima.

use chiaki_settings::temas::{self, Tema};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, ClientToScreen,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, HDC,
    HGDIOBJ, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowDisplayAffinity,
    HTTRANSPARENT, IsIconic, IsWindow, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE,
    SetWindowDisplayAffinity, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE,
    WDA_MONITOR, WM_NCHITTEST, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, PCWSTR, Result, w};

use chiaki_i18n::t;

use crate::menu::{self, Fila, Forma, Pagina, Rect};
use crate::pantalla::Aviso;

/// Fuente de los íconos del menú: la de Windows 11 y, si no está, la de Windows 10 (los
/// códigos que usa el menú son los mismos en las dos).
const ICONOS_11: PCWSTR = w!("Segoe Fluent Icons");
const ICONOS_10: PCWSTR = w!("Segoe MDL2 Assets");

/// Columna del ícono dentro de cada fila (unidades de referencia).
const ICONO_X: f32 = 16.0;
const ICONO_ANCHO: f32 = 36.0;
/// Hueco entre el ícono y el texto.
const ICONO_HUECO: f32 = 12.0;

/// ¿Está instalada esta familia de fuentes?
fn hay_fuente(dw: &IDWriteFactory, familia: PCWSTR) -> bool {
    let mut coleccion: Option<IDWriteFontCollection> = None;
    let (mut indice, mut existe) = (0u32, BOOL(0));
    // SAFETY: fábrica DirectWrite válida; los punteros son variables locales.
    unsafe {
        dw.GetSystemFontCollection(&mut coleccion, false).is_ok()
            && coleccion.is_some_and(|c| {
                c.FindFamilyName(familia, &mut indice, &mut existe).is_ok() && existe.as_bool()
            })
    }
}

fn fuente_iconos(dw: &IDWriteFactory) -> PCWSTR {
    if hay_fuente(dw, ICONOS_11) {
        ICONOS_11
    } else {
        ICONOS_10
    }
}

/// Lo que hay que mostrar en la capa.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contenido {
    pub aviso: Option<Aviso>,
    /// Filas, fila elegida y página.
    pub menu: Option<(Vec<Fila>, usize, Pagina)>,
    /// Extra: dónde va el menú si se movió.
    pub menu_pos: menu::Posicion,
    /// Estadísticas (F4): esquina de arriba a la derecha, una cosa por línea.
    pub stats: Option<String>,
    /// Directo en marcha («● En directo · 12:34»): píldora roja arriba a la izquierda.
    pub directo: Option<String>,
}

impl Contenido {
    pub fn vacio(&self) -> bool {
        self.aviso.is_none()
            && self.menu.is_none()
            && self.stats.is_none()
            && self.directo.is_none()
    }
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn rect(r: Rect, e: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x * e,
        top: r.y * e,
        right: (r.x + r.w) * e,
        bottom: (r.y + r.h) * e,
    }
}

struct Formatos {
    escala: f32,
    titulo: IDWriteTextFormat,
    privado: IDWriteTextFormat,
    fila: IDWriteTextFormat,
    icono: IDWriteTextFormat,
    valor: IDWriteTextFormat,
    /// Extra: el valor debajo del nombre, cuando no cabe a su lado.
    valor_chico: IDWriteTextFormat,
    tecla: IDWriteTextFormat,
    /// Extra: mosaicos: nombre (hasta dos líneas), lo de debajo e ícono grande.
    mosaico: IDWriteTextFormat,
    mosaico_sub: IDWriteTextFormat,
    icono_grande: IDWriteTextFormat,
    /// Extra: el nombre de la fila de niveles y sus botones.
    nombre_chico: IDWriteTextFormat,
    segmento: IDWriteTextFormat,
    pie: IDWriteTextFormat,
    aviso_grande: IDWriteTextFormat,
    aviso_chico: IDWriteTextFormat,
}

struct Pinceles {
    blanco: ID2D1SolidColorBrush,
    gris: ID2D1SolidColorBrush,
    valor: ID2D1SolidColorBrush,
    panel: ID2D1SolidColorBrush,
    elegida: ID2D1SolidColorBrush,
    /// Texto e íconos de la fila elegida, sobre el acento.
    sobre_acento: ID2D1SolidColorBrush,
    aviso: ID2D1SolidColorBrush,
    directo: ID2D1SolidColorBrush,
    /// Extra: riel de la barra del volumen (se ve sobre el panel y sobre el acento).
    riel: ID2D1SolidColorBrush,
    /// Extra: fondo de los botones de la cuadrícula (mosaicos, chips…).
    boton: ID2D1SolidColorBrush,
    /// Extra: fondo de los niveles no elegidos (se ve sobre el botón y sobre el acento).
    segmento: ID2D1SolidColorBrush,
}

/// Mapa de bits en memoria donde se dibuja la capa (sin ventana: también sirve en pruebas).
pub struct Lienzo {
    dw: IDWriteFactory,
    /// Familia de los íconos del menú ([`ICONOS_11`] o [`ICONOS_10`]).
    iconos: PCWSTR,
    rt: ID2D1DCRenderTarget,
    pinceles: Pinceles,
    formatos: Option<Formatos>,
    dc: HDC,
    dib: Option<(HBITMAP, HGDIOBJ, *mut u8)>,
    tam: (i32, i32),
}

impl Lienzo {
    /// Lienzo con los colores de `tema` (el de la app: Ajustes → Extras → Apariencia).
    pub fn nuevo(tema: &Tema) -> Result<Lienzo> {
        // SAFETY: fábricas COM y un DC de memoria propios.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = d2d.CreateDCRenderTarget(&props)?;
            let pincel = |c: D2D1_COLOR_F| rt.CreateSolidColorBrush(&c, None);
            let de = |v: u32, a: f32| {
                let [r, g, b] = temas::rgb(v);
                color(r, g, b, a)
            };
            let pinceles = Pinceles {
                blanco: pincel(de(tema.text_primary, 1.0))?,
                gris: pincel(de(tema.text_secondary, 1.0))?,
                valor: pincel(de(tema.accent_soft, 1.0))?,
                panel: pincel(de(tema.surface, 0.94))?,
                elegida: pincel(de(tema.accent, 0.95))?,
                sobre_acento: pincel(de(tema.accent_text, 1.0))?,
                aviso: pincel(color(0.0, 0.0, 0.0, 0.78))?,
                directo: pincel(color(0.86, 0.11, 0.16, 0.92))?,
                riel: pincel(color(1.0, 1.0, 1.0, 0.28))?,
                boton: pincel(de(tema.surface2, 1.0))?,
                segmento: pincel(color(1.0, 1.0, 1.0, 0.09))?,
            };
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let iconos = fuente_iconos(&dw);
            let dc = CreateCompatibleDC(None);
            Ok(Lienzo {
                dw,
                iconos,
                rt,
                pinceles,
                formatos: None,
                dc,
                dib: None,
                tam: (0, 0),
            })
        }
    }

    fn formato(
        &self,
        tam: f32,
        peso: DWRITE_FONT_WEIGHT,
        h: DWRITE_TEXT_ALIGNMENT,
        v: DWRITE_PARAGRAPH_ALIGNMENT,
    ) -> Result<IDWriteTextFormat> {
        self.formato_de(w!("Segoe UI"), tam, peso, h, v)
    }

    fn formato_de(
        &self,
        familia: PCWSTR,
        tam: f32,
        peso: DWRITE_FONT_WEIGHT,
        h: DWRITE_TEXT_ALIGNMENT,
        v: DWRITE_PARAGRAPH_ALIGNMENT,
    ) -> Result<IDWriteTextFormat> {
        // SAFETY: fábrica DirectWrite válida; `familia` es una cadena estática.
        unsafe {
            let f = self.dw.CreateTextFormat(
                familia,
                None,
                peso,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                tam,
                w!("es-es"),
            )?;
            f.SetTextAlignment(h)?;
            f.SetParagraphAlignment(v)?;
            Ok(f)
        }
    }

    /// Extra: en una sola línea y con «…» si no cabe: nada se sale de su sitio ni pisa lo de
    /// al lado.
    fn recortado(&self, f: IDWriteTextFormat) -> Result<IDWriteTextFormat> {
        self.recortado_en(f, DWRITE_WORD_WRAPPING_NO_WRAP)
    }

    /// Extra: como [`Self::recortado`], pero en varias líneas (las que quepan; la última
    /// acaba en «…»).
    fn recortado_en(
        &self,
        f: IDWriteTextFormat,
        envoltura: DWRITE_WORD_WRAPPING,
    ) -> Result<IDWriteTextFormat> {
        // SAFETY: fábrica DirectWrite y formato válidos.
        unsafe {
            f.SetWordWrapping(envoltura)?;
            let signo = self.dw.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                },
                &signo,
            )?;
        }
        Ok(f)
    }

    fn asegurar_formatos(&mut self, e: f32) -> Result<()> {
        if self.formatos.as_ref().is_some_and(|f| f.escala == e) {
            return Ok(());
        }
        let (n, sb) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        let (izq, der, centro) = (
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_TEXT_ALIGNMENT_CENTER,
        );
        let (medio, arriba) = (
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
        );
        self.formatos = Some(Formatos {
            escala: e,
            titulo: self.formato(30.0 * e, sb, izq, medio)?,
            privado: self.formato(16.0 * e, n, der, medio)?,
            fila: self.recortado(self.formato(23.0 * e, n, izq, medio)?)?,
            icono: self.formato_de(self.iconos, 22.0 * e, n, centro, medio)?,
            valor: self.recortado(self.formato(23.0 * e, sb, der, medio)?)?,
            valor_chico: self.recortado(self.formato(17.0 * e, sb, izq, medio)?)?,
            tecla: self.formato(17.0 * e, n, der, medio)?,
            mosaico: self.recortado_en(
                self.formato(21.0 * e, sb, izq, arriba)?,
                DWRITE_WORD_WRAPPING_WRAP,
            )?,
            mosaico_sub: self.recortado_en(
                self.formato(15.0 * e, n, izq, arriba)?,
                DWRITE_WORD_WRAPPING_WRAP,
            )?,
            icono_grande: self.formato_de(self.iconos, 28.0 * e, n, izq, medio)?,
            nombre_chico: self.recortado(self.formato(19.0 * e, sb, izq, medio)?)?,
            segmento: self.recortado(self.formato(17.0 * e, sb, centro, medio)?)?,
            pie: self.formato(17.0 * e, n, izq, arriba)?,
            aviso_grande: self.formato(30.0 * e, sb, centro, medio)?,
            aviso_chico: self.formato(20.0 * e, sb, centro, medio)?,
        });
        Ok(())
    }

    fn asegurar_dib(&mut self, w: i32, h: i32) -> Result<()> {
        if self.tam == (w, h) && self.dib.is_some() {
            return Ok(());
        }
        self.soltar_dib();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // Negativo = de arriba abajo.
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: DIB de 32 bpp seleccionado en nuestro DC de memoria.
        unsafe {
            let bmp = CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let previo = SelectObject(self.dc, bmp.into());
            self.dib = Some((bmp, previo, bits.cast()));
        }
        self.tam = (w, h);
        Ok(())
    }

    fn soltar_dib(&mut self) {
        if let Some((bmp, previo, _)) = self.dib.take() {
            // SAFETY: se devuelve el objeto original al DC antes de borrar el nuestro.
            unsafe {
                SelectObject(self.dc, previo);
                let _ = DeleteObject(bmp.into());
            }
        }
    }

    /// Píxeles BGRA premultiplicados del último dibujo (de arriba abajo).
    pub fn pixeles(&self) -> &[u8] {
        match self.dib {
            // SAFETY: el DIB vive mientras `self.dib` y mide ancho × alto × 4.
            Some((_, _, p)) => unsafe {
                std::slice::from_raw_parts(p, (self.tam.0 * self.tam.1 * 4) as usize)
            },
            None => &[],
        }
    }

    /// Dibuja el contenido en un lienzo de `w`×`h` píxeles.
    pub fn pintar(&mut self, c: &Contenido, w: i32, h: i32) -> Result<()> {
        self.asegurar_dib(w, h)?;
        let e = menu::escala(w as f32, h as f32);
        self.asegurar_formatos(e)?;
        let (wr, hr) = (w as f32 / e, h as f32 / e);
        let caja = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        // SAFETY: el DC tiene seleccionado nuestro DIB; BeginDraw/EndDraw emparejados.
        unsafe {
            self.rt.BindDC(self.dc, &caja)?;
            self.rt.BeginDraw();
            self.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
            // Extra: el menú se puede mover; lo que quedaría debajo (se ve a través del panel)
            // no se dibuja mientras está abierto.
            let panel = c
                .menu
                .as_ref()
                .map(|(filas, _, _)| menu::disponer(wr, hr, filas, c.menu_pos).panel);
            if let Some(s) = &c.stats {
                self.dibujar_stats(s, wr, e, panel);
            }
            if let Some(d) = &c.directo {
                self.dibujar_directo(d, e, panel);
            }
            if let Some((filas, sel, pagina)) = &c.menu {
                self.dibujar_menu(filas, *sel, *pagina, c.menu_pos, wr, hr, e);
            }
            if let Some(a) = &c.aviso {
                // Extra: con el menú abierto, el aviso va a su lado (ver `menu::sitio_aviso`).
                self.dibujar_aviso(a, wr, hr, e, panel);
            }
            self.rt.EndDraw(None, None)?;
        }
        Ok(())
    }

    fn texto(&self, t: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, p: &ID2D1SolidColorBrush) {
        let t: Vec<u16> = t.encode_utf16().collect();
        self.texto_utf16(&t, f, r, p);
    }

    fn texto_utf16(
        &self,
        t: &[u16],
        f: &IDWriteTextFormat,
        r: D2D_RECT_F,
        p: &ID2D1SolidColorBrush,
    ) {
        // SAFETY: dentro de BeginDraw.
        unsafe {
            self.rt.DrawText(
                t,
                f,
                &r,
                p,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// Ancho en píxeles de `t` con el formato `f` (0 si DirectWrite falla).
    fn ancho(&self, t: &str, f: &IDWriteTextFormat) -> f32 {
        let t: Vec<u16> = t.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: fábrica DirectWrite válida; `m` es una variable local.
        unsafe {
            self.dw
                .CreateTextLayout(&t, f, 10_000.0, 1_000.0)
                .and_then(|l| l.GetMetrics(&mut m))
                .map_or(0.0, |()| m.widthIncludingTrailingWhitespace)
        }
    }

    fn redondeado(&self, r: D2D_RECT_F, radio: f32, p: &ID2D1SolidColorBrush) {
        // SAFETY: dentro de BeginDraw.
        unsafe {
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: radio,
                    radiusY: radio,
                },
                p,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dibujar_menu(
        &self,
        filas: &[Fila],
        sel: usize,
        pagina: Pagina,
        pos: menu::Posicion,
        wr: f32,
        hr: f32,
        e: f32,
    ) {
        let Some(f) = &self.formatos else { return };
        let p = &self.pinceles;
        let d = menu::disponer(wr, hr, filas, pos);
        self.redondeado(rect(d.panel, e), 18.0 * e, &p.panel);
        self.texto(
            menu::titulo(pagina),
            &f.titulo,
            rect(d.titulo, e),
            &p.blanco,
        );
        self.texto(
            t!("capture.menu.privado"),
            &f.privado,
            rect(d.titulo, e),
            &p.gris,
        );
        let mut icono = [0u16; 2];
        // Botón ✕ (cierra el menú, igual que Tab, Esc, B o el clic derecho).
        self.redondeado(rect(d.cerrar, e), 10.0 * e, &p.aviso);
        self.texto_utf16(
            menu::icono::CERRAR.encode_utf16(&mut icono),
            &f.icono,
            rect(d.cerrar, e),
            &p.blanco,
        );
        for (i, (fila, r)) in filas.iter().zip(&d.filas).enumerate() {
            let elegida = i == sel;
            match fila.forma {
                Forma::Mosaico => self.dibujar_mosaico(fila, *r, elegida, e),
                Forma::Niveles => self.dibujar_niveles(fila, *r, elegida, e),
                forma => self.dibujar_fila(fila, *r, elegida, forma, e),
            }
        }
        self.texto(menu::pie(pagina), &f.pie, rect(d.pie, e), &p.gris);
    }

    /// Una fila de la lista, o un botón de la cuadrícula con ícono, nombre y valor (chip,
    /// volumen, «Más ajustes», «Salir»).
    fn dibujar_fila(&self, fila: &Fila, r: Rect, elegida: bool, forma: Forma, e: f32) {
        let Some(f) = &self.formatos else { return };
        let p = &self.pinceles;
        if elegida {
            self.redondeado(rect(r, e), 10.0 * e, &p.elegida);
        } else if forma != Forma::Lista {
            self.redondeado(rect(r, e), 12.0 * e, &p.boton);
        }
        let mut icono = [0u16; 2];
        // Ícono a la izquierda, centrado en su columna y en el alto de la fila.
        let columna = Rect {
            x: r.x + ICONO_X,
            w: ICONO_ANCHO,
            ..r
        };
        self.texto_utf16(
            fila.icono.encode_utf16(&mut icono),
            &f.icono,
            rect(columna, e),
            if elegida { &p.sobre_acento } else { &p.gris },
        );
        let x = ICONO_X + ICONO_ANCHO + ICONO_HUECO;
        let dentro = Rect {
            x: r.x + x,
            w: r.w - x - 18.0,
            ..r
        };
        let tinta = if elegida { &p.sobre_acento } else { &p.blanco };
        let tinta_valor = if elegida { &p.sobre_acento } else { &p.valor };
        // Extra: en los chips la tecla va tras el nombre («Estadísticas · F4»), si cabe.
        let tecla_aparte = forma != Forma::Chip;
        let con_tecla = tecla_aparte && !fila.tecla.is_empty();
        if con_tecla {
            self.texto(
                fila.tecla,
                &f.tecla,
                rect(dentro, e),
                if elegida { &p.sobre_acento } else { &p.gris },
            );
        }
        // El valor acaba antes de la tecla, con aire («F5 · ← →» es más ancha que «F2»).
        let reserva = if con_tecla {
            (self.ancho(fila.tecla, &f.tecla) / e + 20.0).max(72.0)
        } else {
            0.0
        };
        // Nombre y valor, sin pisar la tecla.
        let sitio = Rect {
            w: dentro.w - reserva,
            ..dentro
        };
        let ancho_valor = self.ancho(&fila.valor, &f.valor) / e;
        let al_lado = |nombre: &str| {
            fila.valor.is_empty() || self.ancho(nombre, &f.fila) / e + 24.0 + ancho_valor <= sitio.w
        };
        let con_su_tecla = format!("{} · {}", fila.texto, fila.tecla);
        let nombre: &str = if tecla_aparte || fila.tecla.is_empty() {
            fila.texto
        } else if al_lado(&con_su_tecla)
            || (!al_lado(fila.texto) && self.ancho(&con_su_tecla, &f.fila) / e <= sitio.w)
        {
            &con_su_tecla
        } else {
            fila.texto
        };
        if let Some(v) = fila.barra {
            // Extra: el volumen: nombre, barra deslizante y valor en la misma línea.
            self.texto(nombre, &f.fila, rect(sitio, e), tinta);
            self.dibujar_barra(menu::barra(r), v, elegida, e);
            self.texto(&fila.valor, &f.valor, rect(sitio, e), tinta_valor);
        } else if al_lado(nombre) {
            self.texto(nombre, &f.fila, rect(sitio, e), tinta);
            self.texto(&fila.valor, &f.valor, rect(sitio, e), tinta_valor);
        } else {
            // Extra: el valor no cabe al lado del nombre: va debajo, más chico (antes se
            // pisaban, como «AMD FSR 4 (ampliar)» con «Activo (ventana no más grande)»).
            let arriba = Rect {
                y: r.y + 2.0,
                h: 30.0,
                ..sitio
            };
            let abajo = Rect {
                y: r.y + 29.0,
                h: 23.0,
                ..sitio
            };
            self.texto(nombre, &f.fila, rect(arriba, e), tinta);
            self.texto(&fila.valor, &f.valor_chico, rect(abajo, e), tinta_valor);
        }
    }

    /// Extra: mosaico grande (clip, captura, grabar, directo): ícono arriba, el nombre y debajo
    /// la tecla y el estado. Un nombre largo usa dos líneas y deja una al estado.
    fn dibujar_mosaico(&self, fila: &Fila, r: Rect, elegida: bool, e: f32) {
        let Some(f) = &self.formatos else { return };
        let p = &self.pinceles;
        self.redondeado(
            rect(r, e),
            16.0 * e,
            if elegida { &p.elegida } else { &p.boton },
        );
        let tinta = if elegida { &p.sobre_acento } else { &p.blanco };
        let mut icono = [0u16; 2];
        let sitio_icono = Rect {
            x: r.x + 16.0,
            y: r.y + 12.0,
            w: 40.0,
            h: 36.0,
        };
        self.texto_utf16(
            fila.icono.encode_utf16(&mut icono),
            &f.icono_grande,
            rect(sitio_icono, e),
            tinta,
        );
        let debajo = [fila.tecla, fila.valor.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        // El nombre y lo de debajo, abajo del todo (como en la maqueta): cada uno en una
        // línea o, si no cabe, en dos.
        let (x, w) = (r.x + 16.0, r.w - 30.0);
        let lineas = |texto: &str, formato: &IDWriteTextFormat| match texto {
            "" => 0.0,
            t if self.ancho(t, formato) / e <= w => 1.0,
            _ => 2.0,
        };
        let alto_resto = 20.0 * lineas(&debajo, &f.mosaico_sub);
        let alto_nombre = 28.0 * lineas(fila.texto, &f.mosaico);
        let resto = Rect {
            x,
            y: r.y + r.h - 8.0 - alto_resto,
            w,
            h: alto_resto + 2.0,
        };
        let nombre = Rect {
            x,
            y: resto.y - alto_nombre,
            w,
            h: alto_nombre + 2.0,
        };
        self.texto(fila.texto, &f.mosaico, rect(nombre, e), tinta);
        let tinta_resto = match (elegida, fila.valor.is_empty()) {
            (true, _) => &p.sobre_acento,
            (false, true) => &p.gris,
            (false, false) => &p.valor,
        };
        self.texto(&debajo, &f.mosaico_sub, rect(resto, e), tinta_resto);
    }

    /// Extra: fila con un botón por nivel (la nitidez): el nombre y la tecla a la izquierda,
    /// el nivel elegido resaltado.
    fn dibujar_niveles(&self, fila: &Fila, r: Rect, elegida: bool, e: f32) {
        let Some(f) = &self.formatos else { return };
        let p = &self.pinceles;
        self.redondeado(
            rect(r, e),
            12.0 * e,
            if elegida { &p.elegida } else { &p.boton },
        );
        let mut icono = [0u16; 2];
        let columna = Rect {
            x: r.x + ICONO_X,
            w: ICONO_ANCHO,
            ..r
        };
        self.texto_utf16(
            fila.icono.encode_utf16(&mut icono),
            &f.icono,
            rect(columna, e),
            if elegida { &p.sobre_acento } else { &p.gris },
        );
        let segmentos = menu::segmentos(r, fila.niveles.len());
        let x = r.x + ICONO_X + ICONO_ANCHO + ICONO_HUECO;
        let fin = segmentos.first().map_or(r.x + r.w, |s| s.x) - 10.0;
        let nombre = Rect {
            x,
            y: r.y + 5.0,
            w: fin - x,
            h: 28.0,
        };
        let tecla = Rect {
            x,
            y: r.y + 32.0,
            w: fin - x,
            h: 22.0,
        };
        let tinta = if elegida { &p.sobre_acento } else { &p.blanco };
        self.texto(fila.texto, &f.nombre_chico, rect(nombre, e), tinta);
        self.texto(
            fila.tecla,
            &f.valor_chico,
            rect(tecla, e),
            if elegida { &p.sobre_acento } else { &p.gris },
        );
        for (k, (s, texto)) in segmentos.iter().zip(&fila.niveles).enumerate() {
            let (fondo, letra) = match (k == fila.nivel, elegida) {
                (true, true) => (&p.sobre_acento, &p.elegida),
                (true, false) => (&p.elegida, &p.sobre_acento),
                (false, true) => (&p.segmento, &p.sobre_acento),
                (false, false) => (&p.segmento, &p.blanco),
            };
            self.redondeado(rect(*s, e), 9.0 * e, fondo);
            let dentro = Rect {
                x: s.x + 4.0,
                w: s.w - 8.0,
                ..*s
            };
            self.texto(texto, &f.segmento, rect(dentro, e), letra);
        }
    }

    /// Extra: barra deslizante (el volumen): riel, la parte llena y la perilla.
    fn dibujar_barra(&self, b: Rect, valor: u32, elegida: bool, e: f32) {
        let p = &self.pinceles;
        let medio = b.y + b.h / 2.0;
        let riel = Rect {
            x: b.x,
            y: medio - 3.0,
            w: b.w,
            h: 6.0,
        };
        let lleno = Rect {
            w: b.w * valor.min(100) as f32 / 100.0,
            ..riel
        };
        let tinta = if elegida { &p.sobre_acento } else { &p.valor };
        self.redondeado(rect(riel, e), 3.0 * e, &p.riel);
        self.redondeado(rect(lleno, e), 3.0 * e, tinta);
        let perilla = Rect {
            x: lleno.x + lleno.w - 9.0,
            y: medio - 9.0,
            w: 18.0,
            h: 18.0,
        };
        self.redondeado(
            rect(perilla, e),
            9.0 * e,
            if elegida { &p.sobre_acento } else { &p.blanco },
        );
    }

    fn dibujar_directo(&self, t: &str, e: f32, panel: Option<Rect>) {
        let Some(f) = &self.formatos else { return };
        let r = Rect {
            x: 24.0,
            y: 24.0,
            w: 36.0 + 10.5 * t.chars().count() as f32,
            h: 38.0,
        };
        if panel.is_some_and(|p| p.se_cruza(&r)) {
            return;
        }
        self.redondeado(rect(r, e), 19.0 * e, &self.pinceles.directo);
        let dentro = Rect {
            x: r.x + 18.0,
            y: r.y + 9.0,
            w: r.w - 24.0,
            h: r.h - 12.0,
        };
        self.texto(t, &f.pie, rect(dentro, e), &self.pinceles.blanco);
    }

    fn dibujar_stats(&self, t: &str, wr: f32, e: f32, panel: Option<Rect>) {
        let Some(f) = &self.formatos else { return };
        let lineas = t.lines().count().max(1) as f32;
        // Extra: del ancho de la línea más larga (en alemán no cabía en 380: una línea saltaba a
        // la siguiente y la última quedaba fuera del cuadro).
        let mas_larga = t
            .lines()
            .map(|l| self.ancho(l, &f.pie) / e)
            .fold(0.0f32, f32::max);
        let ancho = (mas_larga + 36.0)
            .clamp(240.0, (wr * 0.45).max(240.0))
            .min(wr - 16.0);
        let r = Rect {
            x: wr - ancho - 24.0,
            y: 24.0,
            w: ancho,
            h: 20.0 + 24.0 * lineas,
        };
        if panel.is_some_and(|p| p.se_cruza(&r)) {
            return;
        }
        self.redondeado(rect(r, e), 10.0 * e, &self.pinceles.aviso);
        let dentro = Rect {
            x: r.x + 16.0,
            y: r.y + 10.0,
            w: r.w - 32.0,
            h: r.h - 20.0,
        };
        self.texto(t, &f.pie, rect(dentro, e), &self.pinceles.blanco);
    }

    fn dibujar_aviso(&self, a: &Aviso, wr: f32, hr: f32, e: f32, panel: Option<Rect>) {
        let Some(f) = &self.formatos else { return };
        let formato = if a.centrado {
            &f.aviso_grande
        } else {
            &f.aviso_chico
        };
        // Extra: del ancho del texto y, con el menú abierto, a su lado.
        let r = menu::sitio_aviso(wr, hr, panel, self.ancho(&a.texto, formato) / e, a.centrado);
        self.redondeado(rect(r, e), 14.0 * e, &self.pinceles.aviso);
        let dentro = Rect {
            x: r.x + 24.0,
            w: r.w - 48.0,
            ..r
        };
        self.texto(&a.texto, formato, rect(dentro, e), &self.pinceles.blanco);
    }
}

impl Drop for Lienzo {
    fn drop(&mut self) {
        self.soltar_dib();
        // SAFETY: DC de memoria propio.
        unsafe {
            let _ = DeleteDC(self.dc);
        }
    }
}

extern "system" fn proc_capa(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        // El ratón pasa al visor (allí se resuelven los clics del menú).
        return LRESULT(HTTRANSPARENT as isize);
    }
    // SAFETY: procedimiento por defecto con los argumentos recibidos.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// Qué cambió de lo que va dentro de la imagen (ver [`Capa::para_la_imagen`]).
pub enum Encima<'a> {
    /// Lo mismo que en el cuadro anterior.
    Igual,
    /// Ya no hay nada encima de la imagen.
    Nada,
    /// Dibujo nuevo: BGRA premultiplicado de `w` × `h`, de arriba abajo.
    Nuevo { pixeles: &'a [u8], w: i32, h: i32 },
}

/// La ventana de la capa, pegada al área de cliente del visor.
pub struct Capa {
    hwnd: HWND,
    dueno: HWND,
    lienzo: Lienzo,
    visible: bool,
    ultimo: Option<(Contenido, POINT, i32, i32)>,
    /// Extra: lo que está dibujado dentro de la imagen del visor (pantalla completa).
    imagen: Option<(Contenido, i32, i32)>,
    /// ¿Windows la excluye de las capturas? (Windows 10 2004 o posterior).
    pub privada: bool,
}

impl Capa {
    pub fn nueva(dueno: HWND, tema: &Tema) -> Result<Capa> {
        // SAFETY: registro de clase y ventana emergente propiedad del visor.
        unsafe {
            let instancia = GetModuleHandleW(None)?;
            let clase = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc_capa),
                hInstance: instancia.into(),
                lpszClassName: w!("ChiakiCapturaCapa"),
                ..Default::default()
            };
            RegisterClassExW(&clase);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("ChiakiCapturaCapa"),
                w!("chiaki capa privada"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                Some(dueno),
                None,
                Some(instancia.into()),
                None,
            )?;
            let privada = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok() && {
                let mut a = 0u32;
                GetWindowDisplayAffinity(hwnd, &mut a).is_ok() && a == WDA_EXCLUDEFROMCAPTURE.0
            };
            if !privada {
                // Windows antiguo: al menos que salga negra en las capturas.
                let _ = SetWindowDisplayAffinity(hwnd, WDA_MONITOR);
            }
            tracing::info!(
                "capture: notice overlay {}",
                if privada {
                    "private (hidden from screenshots and Discord)"
                } else {
                    "NOT excluded from captures (old Windows)"
                }
            );
            Ok(Capa {
                hwnd,
                dueno,
                lienzo: Lienzo::nuevo(tema)?,
                visible: false,
                ultimo: None,
                imagen: None,
                privada,
            })
        }
    }

    fn esconder(&mut self) {
        if self.visible {
            // SAFETY: ventana propia.
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
        self.ultimo = None;
    }

    /// Extra: en pantalla completa la ventana de la capa no siempre se ve. Desde el 30/11
    /// (Windows 26300 recién instalado y el driver de AMD) el menú de Tab se abría sin verse:
    /// Windows manda el visor directo a la pantalla (independent flip) y la capa salía recién al
    /// abrir Inicio. Ahí el contenido va dentro de la imagen del visor: la ventana se esconde y el
    /// mismo dibujo queda para `Pantalla::poner_encima`. Lo de la imagen sí sale en las capturas
    /// de la ventana (Discord, OBS). Solo redibuja si cambió algo.
    pub fn para_la_imagen(&mut self, c: &Contenido) -> Result<Encima<'_>> {
        self.esconder();
        // Cerrando el visor: no es un fallo (como en `mostrar`).
        // SAFETY: solo consulta si el handle sigue siendo una ventana.
        if !unsafe { IsWindow(Some(self.dueno)) }.as_bool() {
            return Ok(Encima::Igual);
        }
        // SAFETY: consulta del área de cliente del visor (0 × 0 si está minimizado).
        let (w, h) = unsafe {
            let mut r = RECT::default();
            GetClientRect(self.dueno, &mut r)?;
            (r.right - r.left, r.bottom - r.top)
        };
        if c.vacio() || w <= 0 || h <= 0 {
            return Ok(if self.imagen.take().is_some() {
                Encima::Nada
            } else {
                Encima::Igual
            });
        }
        let clave = (c.clone(), w, h);
        if self.imagen.as_ref() == Some(&clave) {
            return Ok(Encima::Igual);
        }
        self.lienzo.pintar(c, w, h)?;
        self.imagen = Some(clave);
        Ok(Encima::Nuevo {
            pixeles: self.lienzo.pixeles(),
            w,
            h,
        })
    }

    /// Muestra el contenido (o esconde la capa si no hay nada). Solo redibuja si cambió algo.
    pub fn mostrar(&mut self, c: &Contenido) -> Result<()> {
        // De vuelta en ventana: lo de la imagen se quita (ver `para_la_imagen`).
        self.imagen = None;
        // Cerrando el visor: su ventana (y con ella esta, que es suya) ya no existe. No es un
        // fallo de la capa (salía «private overlay failed» en el log al cerrar).
        // SAFETY: solo consulta si el handle sigue siendo una ventana.
        if !unsafe { IsWindow(Some(self.dueno)) }.as_bool() {
            self.visible = false;
            self.ultimo = None;
            return Ok(());
        }
        // SAFETY: consultas sobre la ventana del visor.
        let (origen, w, h, minimizada) = unsafe {
            let mut r = RECT::default();
            GetClientRect(self.dueno, &mut r)?;
            let mut p = POINT::default();
            let _ = ClientToScreen(self.dueno, &mut p);
            (
                p,
                r.right - r.left,
                r.bottom - r.top,
                IsIconic(self.dueno).as_bool(),
            )
        };
        if c.vacio() || minimizada || w <= 0 || h <= 0 {
            self.esconder();
            return Ok(());
        }
        let clave = (c.clone(), origen, w, h);
        if self.visible && self.ultimo.as_ref() == Some(&clave) {
            return Ok(());
        }
        self.lienzo.pintar(c, w, h)?;
        let mezcla = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: DC de memoria con el DIB del tamaño indicado; ventana propia.
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&origen),
                Some(&SIZE { cx: w, cy: h }),
                Some(self.lienzo.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&mezcla),
                ULW_ALPHA,
            )?;
            if !self.visible {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.visible = true;
            }
        }
        self.ultimo = Some(clave);
        Ok(())
    }
}

impl Drop for Capa {
    fn drop(&mut self) {
        // SAFETY: ventana propia.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{Datos, EstadoMando, filas};

    /// Datos con los valores más largos de cada fila (confirmar el directo, fluidez activa).
    fn datos_muestra() -> Datos {
        Datos {
            clips: true,
            grabando: Some(true),
            directo: None,
            confirmar_directo: true,
            carpeta: "Videos".into(),
            streamer: true,
            mando: EstadoMando::Conectado,
            remote_play: true,
            colores: t!("capture.colores.bt709_limitado").into(),
            nitidez: t!("capture.nitidez.media").into(),
            nitidez_nivel: 2,
            fluidez: t!("capture.fluidez.ritmo", de = 30, a = 60),
            afmf: Some(t!("capture.afmf.adrenalin").into()),
            rtx_vsr: "Apagada".into(),
            rtx_hdr: "Apagada".into(),
            fsr: t!("capture.fsr.sin_ampliar").into(),
            xess: false,
            nvidia: false,
            silencio: false,
            volumen: 80,
            estadisticas: true,
            completa: true,
            informe: Some("1:23 de 5:00".into()),
            hdr: "HDR de 10 bits · HDR10 (PQ)".into(),
        }
    }

    /// Muestra con el menú, un aviso, las estadísticas y el directo.
    fn contenido() -> Contenido {
        let d = datos_muestra();
        let stats = [
            t!("capture.stats.pantalla", fps = 60, ms = "0.5"),
            t!("capture.stats.capturadora", fps = 60),
            "USB3.0 Video, 1920x1080 60 fps YUY2".to_owned(),
            t!("capture.stats.grabando_tiempo", tiempo = "0:34:12"),
            t!(
                "capture.stats.mando",
                estado = t!("capture.stats.mando_conectado")
            ),
        ];
        Contenido {
            aviso: Some(Aviso {
                texto: t!("capture.mando.conectado").into(),
                centrado: false,
            }),
            menu: Some((filas(&d), 1, Pagina::Principal)),
            menu_pos: None,
            stats: Some(stats.join("\n")),
            directo: Some("● En directo · 12:34".into()),
        }
    }

    fn alfa(l: &Lienzo, x: i32, y: i32) -> u8 {
        l.pixeles()[((y * l.tam.0 + x) * 4 + 3) as usize]
    }

    #[test]
    fn dibuja_menu_y_aviso_y_deja_el_resto_transparente() {
        let mut l = Lienzo::nuevo(temas::buscar("")).unwrap();
        let c = contenido();
        l.pintar(&c, 1920, 1080).unwrap();
        let d = menu::disponer(1920.0, 1080.0, &c.menu.as_ref().unwrap().0, None);
        let dentro = (d.panel.x + 10.0, d.panel.y + 10.0);
        assert!(
            alfa(&l, dentro.0 as i32, dentro.1 as i32) > 200,
            "panel opaco"
        );
        assert_eq!(alfa(&l, 1500, 700), 0, "fuera del menú no se tapa el juego");
        assert!(alfa(&l, 1800, 60) > 150, "estadísticas arriba a la derecha");
        assert!(alfa(&l, 40, 43) > 150, "directo arriba a la izquierda");
        // Extra: el aviso va abajo, en el espacio libre a la derecha del menú.
        let libre = d.panel.x + d.panel.w + 24.0;
        let centro = (libre + 1920.0 - 24.0) / 2.0;
        assert!(alfa(&l, centro as i32, 1080 - 40 - 32) > 150, "aviso abajo");
        assert_eq!(
            alfa(&l, (libre - 12.0) as i32, 1080 - 40 - 32),
            0,
            "entre el menú y el aviso"
        );
        // Vacío: todo transparente.
        l.pintar(&Contenido::default(), 640, 360).unwrap();
        assert!(l.pixeles().chunks(4).all(|p| p[3] == 0));
    }

    /// Pantalla completa: el dibujo para la imagen sale una vez, no se repite si nada cambió y se
    /// quita al vaciarse; la ventana de la capa no se muestra. Dueño oculto (nada en pantalla).
    #[test]
    fn para_la_imagen_solo_cuando_cambia() {
        // SAFETY: ventana oculta propia (sin WS_VISIBLE), destruida al final.
        let dueno = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("prueba capa"),
                WS_POPUP,
                0,
                0,
                640,
                360,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let mut k = Capa::nueva(dueno, temas::buscar("")).unwrap();
        let c = contenido();
        match k.para_la_imagen(&c).unwrap() {
            Encima::Nuevo { pixeles, w, h } => {
                assert_eq!((w, h), (640, 360));
                assert_eq!(pixeles.len(), 640 * 360 * 4);
                assert!(pixeles.chunks(4).any(|p| p[3] > 200), "con el menú dibujado");
            }
            _ => panic!("el primero se dibuja"),
        }
        assert!(matches!(k.para_la_imagen(&c).unwrap(), Encima::Igual));
        assert!(!k.visible, "la ventana de la capa queda escondida");
        assert!(matches!(
            k.para_la_imagen(&Contenido::default()).unwrap(),
            Encima::Nada
        ));
        assert!(matches!(
            k.para_la_imagen(&Contenido::default()).unwrap(),
            Encima::Igual
        ));
        // De vuelta en ventana y otra vez a pantalla completa: se dibuja de nuevo.
        assert!(matches!(k.para_la_imagen(&c).unwrap(), Encima::Nuevo { .. }));
        k.imagen = None;
        assert!(matches!(k.para_la_imagen(&c).unwrap(), Encima::Nuevo { .. }));
        drop(k);
        // SAFETY: ventana propia.
        let _ = unsafe { DestroyWindow(dueno) };
    }

    /// Guarda el dibujo en BMP para mirarlo: `CHIAKI_PRUEBA_CAPA=ruta.bmp` (y, si se quiere,
    /// `CHIAKI_PRUEBA_IDIOMA=es-419`). Sin la ruta no hace nada.
    #[test]
    #[ignore]
    fn guarda_bmp_de_muestra() {
        let Ok(ruta) = std::env::var("CHIAKI_PRUEBA_CAPA") else {
            eprintln!("sin CHIAKI_PRUEBA_CAPA: no se guarda nada");
            return;
        };
        if let Ok(idioma) = std::env::var("CHIAKI_PRUEBA_IDIOMA") {
            // Prueba ignorada: cambiar el idioma global no estorba a las demás.
            chiaki_i18n::usar(&idioma);
        }
        let mut l = Lienzo::nuevo(temas::buscar("")).unwrap();
        let (w, h) = (1920, 1080);
        let mut c = contenido();
        // Extra: `CHIAKI_PRUEBA_PAGINA=mas|clip|informe` para mirar las otras páginas, y
        // `CHIAKI_PRUEBA_ELEGIDA=n` para resaltar otra opción.
        if let Some((filas, sel, pagina)) = c.menu.as_mut() {
            match std::env::var("CHIAKI_PRUEBA_PAGINA").as_deref() {
                Ok("mas") => {
                    *filas = menu::filas_mas(&datos_muestra());
                    *pagina = Pagina::Mas;
                }
                Ok("clip") => {
                    *filas = menu::filas_clip();
                    *pagina = Pagina::Clip;
                }
                Ok("informe") => {
                    *filas = menu::filas_informe();
                    *pagina = Pagina::Informe;
                }
                _ => {}
            }
            if let Some(n) = std::env::var("CHIAKI_PRUEBA_ELEGIDA")
                .ok()
                .and_then(|n| n.parse().ok())
            {
                *sel = n;
            }
        }
        l.pintar(&c, w, h).unwrap();
        // Sobre gris medio, para ver la transparencia.
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for p in l.pixeles().chunks(4) {
            let a = u32::from(p[3]);
            for &c in &p[..3] {
                px.push((u32::from(c) + 90 * (255 - a) / 255) as u8);
            }
            px.push(255);
        }
        let mut f = Vec::new();
        let tam = 54 + px.len() as u32;
        f.extend(b"BM");
        f.extend(tam.to_le_bytes());
        f.extend([0u8; 4]);
        f.extend(54u32.to_le_bytes());
        f.extend(40u32.to_le_bytes());
        f.extend(w.to_le_bytes());
        f.extend((-h).to_le_bytes());
        f.extend(1u16.to_le_bytes());
        f.extend(32u16.to_le_bytes());
        f.extend([0u8; 24]);
        f.extend(px);
        std::fs::write(ruta, f).unwrap();
    }
}
