// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Dibujo con D3D11: sube el fotograma YUV a la GPU y lo convierte a RGB en un shader (sin pasar
//! por la CPU), en una cadena de intercambio flip model con latencia máxima de 1 fotograma y
//! presentación inmediata (VRR/FreeSync). Los avisos se dibujan encima con Direct2D.

use std::mem::ManuallyDrop;

use windows::Win32::Foundation::{HANDLE, HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1Bitmap1,
    ID2D1DeviceContext, ID2D1Factory1, ID2D1Image, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BUFFER_DESC, D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE,
    D3D11_SAMPLER_DESC, D3D11_SDK_VERSION, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT, D3D11CreateDevice, ID3D11Buffer,
    ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView,
    ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE3D_DESC, D3D11_USAGE_IMMUTABLE, ID3D11Texture3D,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_UNSPECIFIED, DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8_UNORM,
    DXGI_FORMAT_R8G8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
    DXGI_FORMAT_R16G16B16A16_UNORM, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16_UNORM,
    DXGI_FORMAT_R16G16_UNORM,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_FEATURE_PRESENT_ALLOW_TEARING, DXGI_MWA_NO_ALT_ENTER, DXGI_PRESENT,
    DXGI_PRESENT_ALLOW_TEARING, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIDevice,
    IDXGIFactory2, IDXGIFactory5, IDXGISurface, IDXGISwapChain2,
};
use windows::Win32::System::Threading::WaitForSingleObjectEx;
use windows::core::{BOOL, Interface, PCSTR, Result, s, w};

use super::Fotograma;
use super::formato::{self, Sub};
use super::hdr::Curva;

const SHADERS: &str = r"
cbuffer C : register(b0) {
    float4 fr; float4 fg; float4 fb; float4 tam; float4 dst;
    // Extra: saturación, temperatura, tamaño de la LUT (0 = sin), fuerza de la LUT; FXAA.
    float4 grado; float4 suave;
    // Extra: HDR de la capturadora (ver senal_hdr).
    float4 hdr;
    // Extra: retro filters (see ps_retro).
    float4 retro; float4 crt; float4 luz;
};
Texture2D<float4> t0 : register(t0);
Texture2D<float4> t1 : register(t1);
SamplerState lin : register(s0);
// Extra: LUT 3D (.cube) de Ajustes.
Texture3D<float4> lut : register(t2);
static const float3 K709 = float3(0.2126, 0.7152, 0.0722);
// Extra: temperatura (como un balance de blancos que conserva la luma), saturación y LUT,
// después del brillo, el contraste y la gamma (lo mismo que en Remote Play).
float3 gradear(float3 c) {
    if (abs(grado.y) > 0.001) {
        float l0 = dot(c, K709);
        c *= float3(1.0 + 0.12 * grado.y, 1.0, 1.0 - 0.12 * grado.y);
        c = saturate(c * (l0 / max(dot(c, K709), 1e-4)));
    }
    if (abs(grado.x - 1.0) > 0.001) c = saturate(lerp(dot(c, K709).xxx, c, grado.x));
    if (grado.z > 1.5) {
        float3 p = saturate(c) * ((grado.z - 1.0) / grado.z) + 0.5 / grado.z;
        c = lerp(c, lut.SampleLevel(lin, p, 0).rgb, grado.w);
    }
    return c;
}
struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
V vs(uint id : SV_VertexID) {
    V o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.uv = uv;
    o.pos = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return o;
}
// Extra: HDR de la capturadora. hdr.x: 0 = SDR, 1 = HDR10 (PQ), 2 = HLG; hdr.y: 1 = la cadena
// está en HDR10 (PQ/BT.2020); hdr.zw: brillo y contraste, que en HDR van después de adaptar los
// tonos. Las mismas cuentas que hdr.rs: SMPTE ST 2084, BT.2100 (HLG y su OOTF a 1000 nits), la
// EETF de BT.2390 y el blanco de referencia de 203 nits de BT.2408.
static const float PQ_M1 = 0.1593017578125, PQ_M2 = 78.84375;
static const float PQ_C1 = 0.8359375, PQ_C2 = 18.8515625, PQ_C3 = 18.6875;
static const float BLANCO = 203.0, PICO = 1000.0;
float pq_a_nits(float e) {
    float p = pow(saturate(e), 1.0 / PQ_M2);
    return 10000.0 * pow(max(p - PQ_C1, 0.0) / (PQ_C2 - PQ_C3 * p), 1.0 / PQ_M1);
}
float nits_a_pq(float l) {
    float y = pow(saturate(l / 10000.0), PQ_M1);
    return pow((PQ_C1 + PQ_C2 * y) / (1.0 + PQ_C3 * y), PQ_M2);
}
float3 hlg_a_nits(float3 e) {
    e = saturate(e);
    float3 alto = (exp((e - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;
    float3 s = lerp(alto, e * e / 3.0, step(e, 0.5));
    float ys = dot(s, float3(0.2627, 0.6780, 0.0593));
    return PICO * pow(max(ys, 1e-6), 0.2) * s;
}
float eetf(float e, float tope) {
    float ks = 1.5 * tope - 0.5;
    if (e < ks) return e;
    float t = (e - ks) / (1.0 - ks);
    float t2 = t * t;
    float t3 = t2 * t;
    return (2.0 * t3 - 3.0 * t2 + 1.0) * ks + (t3 - 2.0 * t2 + t) * (1.0 - ks)
        + (-2.0 * t3 + 3.0 * t2) * tope;
}
// Luz HDR (nits, BT.2020) → SDR con gamma 2,2 (BT.709): la EETF sobre el canal más alto.
float3 a_sdr(float3 n) {
    float3 c = max(float3(
        dot(n, float3(1.6605, -0.5876, -0.0728)),
        dot(n, float3(-0.1246, 1.1329, -0.0083)),
        dot(n, float3(-0.0182, -0.1006, 1.1187))), 0.0);
    float alto = max(c.r, max(c.g, c.b));
    if (alto > 1e-4) {
        float pico = nits_a_pq(PICO);
        float e = min(nits_a_pq(alto) / pico, 1.0);
        c *= pq_a_nits(eetf(e, nits_a_pq(BLANCO) / pico) * pico) / alto;
    }
    return pow(saturate(c / BLANCO), 1.0 / 2.2);
}
float3 senal_hdr(float3 c) {
    c = saturate(c);
    bool hlg = hdr.x > 1.5;
    if (hdr.y > 0.5) {
        if (!hlg) return c;
        float3 h = hlg_a_nits(c);
        return float3(nits_a_pq(h.r), nits_a_pq(h.g), nits_a_pq(h.b));
    }
    float3 n = hlg ? hlg_a_nits(c) : float3(pq_a_nits(c.r), pq_a_nits(c.g), pq_a_nits(c.b));
    return saturate((a_sdr(n) - 0.5) * hdr.w + 0.5 + hdr.z);
}
float4 rgb(float3 yuv) {
    float4 p = float4(yuv, 1);
    float3 c = float3(dot(fr, p), dot(fg, p), dot(fb, p));
    if (hdr.x > 0.5) {
        c = senal_hdr(c);
        // En HDR10 la imagen sale como llega: sin la gamma ni los colores del visor (son para
        // SDR).
        if (hdr.y > 0.5) return float4(c, 1);
    } else {
        c = saturate(c);
    }
    // Extra: gamma del visor (dst.z; 1 = sin cambio). El brillo y el contraste ya vienen
    // dentro de la matriz (en HDR, en senal_hdr).
    if (abs(dst.z - 1.0) > 0.001 && dst.z > 0.0) c = pow(c, 1.0 / dst.z);
    return float4(gradear(c), 1);
}
int2 px(float2 uv) { return int2(min(uint2(uv * tam.xy), uint2(tam.xy) - 1)); }
// Croma 4:2:0 «left» (H.264/MPEG-2): cada muestra va con una columna par de la luma y a mitad
// de camino entre dos filas. Bilineal con esa posición en vez de repetir la más cercana.
float2 croma420(uint2 q) {
    int2 m = int2(tam.xy) / 2 - 1;
    float2 c = float2(float(q.x) * 0.5, (float(q.y) - 0.5) * 0.5);
    int2 i = int2(floor(c));
    float2 f = c - float2(i);
    float2 a = t1.Load(int3(clamp(i, 0, m), 0)).rg;
    float2 b = t1.Load(int3(clamp(i + int2(1, 0), 0, m), 0)).rg;
    float2 d = t1.Load(int3(clamp(i + int2(0, 1), 0, m), 0)).rg;
    float2 e = t1.Load(int3(clamp(i + int2(1, 1), 0, m), 0)).rg;
    return lerp(lerp(a, b, f.x), lerp(d, e, f.x), f.y);
}
// modo: 0 = YUY2, 1 = NV12, 2 = RGB ya convertido (t0).
float3 en(int2 p, uint modo) {
    uint2 q = uint2(clamp(p, int2(0, 0), int2(tam.xy) - 1));
    if (modo == 2) return t0.Load(int3(q, 0)).rgb;
    if (modo == 1) {
        float y = t0.Load(int3(q, 0)).r;
        return rgb(float3(y, croma420(q))).rgb;
    }
    float4 t = t0.Load(int3(q.x >> 1, q.y, 0));
    float2 c = t.yw;
    // 4:2:2 co-situado (YUY2): las columnas impares quedan entre dos muestras de croma.
    if (q.x & 1) {
        uint k = min((q.x >> 1) + 1, (uint(tam.x) >> 1) - 1);
        c = 0.5 * (c + t0.Load(int3(k, q.y, 0)).yw);
    }
    return rgb(float3((q.x & 1) ? t.z : t.x, c)).rgb;
}
// Nitidez: AMD FidelityFX CAS (Contrast Adaptive Sharpening), solo afilado a 1:1.
// Basado en ffx_cas.h — Copyright (c) 2020 Advanced Micro Devices, Inc. Licencia MIT:
// Permission is hereby granted, free of charge, to any person obtaining a copy of this
// software and associated documentation files (the 'Software'), to deal in the Software
// without restriction, including without limitation the rights to use, copy, modify, merge,
// publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
// to whom the Software is furnished to do so, subject to the following conditions: The above
// copyright notice and this permission notice shall be included in all copies or substantial
// portions of the Software. THE SOFTWARE IS PROVIDED 'AS IS', WITHOUT WARRANTY OF ANY KIND,
// EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
// FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT
// HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
// CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE
// USE OR OTHER DEALINGS IN THE SOFTWARE.
// tam.z = 1 activa, tam.w = intensidad 0..1.
float3 cas(int2 p, uint modo) {
    float3 e = en(p, modo);
    if (tam.z < 0.5) return e;
    float3 a = en(p + int2(-1, -1), modo), b = en(p + int2(0, -1), modo), c = en(p + int2(1, -1), modo);
    float3 d = en(p + int2(-1, 0), modo), f = en(p + int2(1, 0), modo);
    float3 g = en(p + int2(-1, 1), modo), h = en(p + int2(0, 1), modo), i = en(p + int2(1, 1), modo);
    // Mínimo y máximo «suaves» (cruz + 3×3), como CAS.
    float3 mn = min(min(min(d, e), min(f, b)), h);
    mn += min(mn, min(min(a, c), min(g, i)));
    float3 mx = max(max(max(d, e), max(f, b)), h);
    mx += max(mx, max(max(a, c), max(g, i)));
    float3 amp = sqrt(saturate(min(mn, 2.0 - mx) / max(mx, 1e-5)));
    float3 w = amp * (-1.0 / lerp(8.0, 5.0, saturate(tam.w)));
    return saturate(((b + d + f + h) * w + e) / (1.0 + 4.0 * w));
}
float4 ps_yuy2(V i) : SV_Target { return float4(cas(px(i.uv), 0), 1); }
float4 ps_nv12(V i) : SV_Target { return float4(cas(px(i.uv), 1), 1); }
// Extra: FXAA (el suavizado de bordes de Timothy Lottes, en su variante rápida) sobre la imagen
// RGB: donde hay un borde con contraste, se mezcla a lo largo del borde. Sin borde, false.
float3 rgb_en(float2 p) { return t0.SampleLevel(lin, p, 0).rgb; }
bool fxaa(float2 p, out float3 o) {
    float2 tx = 1.0 / tam.xy;
    o = rgb_en(p);
    float m = dot(o, K709);
    float nw = dot(rgb_en(p + float2(-0.5, -0.5) * tx), K709);
    float ne = dot(rgb_en(p + float2(0.5, -0.5) * tx), K709);
    float sw = dot(rgb_en(p + float2(-0.5, 0.5) * tx), K709);
    float se = dot(rgb_en(p + float2(0.5, 0.5) * tx), K709);
    float mn = min(m, min(min(nw, ne), min(sw, se)));
    float mx = max(m, max(max(nw, ne), max(sw, se)));
    if (mx - mn < max(0.05, mx * 0.125)) return false;
    float2 d = float2((sw + se) - (nw + ne), (nw + sw) - (ne + se));
    float reduce = max((nw + ne + sw + se) * (0.25 / 8.0), 1.0 / 128.0);
    d = clamp(d / (min(abs(d.x), abs(d.y)) + reduce), -8.0, 8.0) * tx;
    float3 a = 0.5 * (rgb_en(p + d * (1.0 / 3.0 - 0.5)) + rgb_en(p + d * (2.0 / 3.0 - 0.5)));
    float3 b = 0.5 * a + 0.25 * (rgb_en(p - d * 0.5) + rgb_en(p + d * 0.5));
    float lb = dot(b, K709);
    // Si la mezcla ancha se sale del rango de los vecinos, cruzó otro borde: la angosta.
    o = (lb < mn || lb > mx) ? a : b;
    return true;
}
// RGB ya convertido (fluidez AMD o ventana de otro tamaño): a 1:1 con CAS; si se
// amplía o reduce, bilineal en vez del píxel más cercano.
float4 ps_rgb(V i) : SV_Target {
    // Extra: FXAA en los bordes (la nitidez, en el resto). Con escalado entero no: se pidieron
    // los píxeles tal cual.
    float3 f;
    if (suave.x > 0.5 && dst.w < 0.5 && fxaa(i.uv, f)) return float4(f, 1);
    if (abs(dst.x - tam.x) < 0.5 && abs(dst.y - tam.y) < 0.5) return float4(cas(px(i.uv), 2), 1);
    // Extra: escalado entero (dst.w = 1): cada píxel del video, un bloque nítido de píxeles.
    if (dst.w > 0.5) return float4(t0.Load(int3(px(i.uv), 0)).rgb, 1);
    return float4(t0.SampleLevel(lin, i.uv, 0).rgb, 1);
}
// Extra: retro filters (see retro.rs). retro.x: 1 = CRT TV, 2 = CRT monitor (PVM), 3 = scanlines,
// 4 = sharp pixels, 0 = only deinterlacing; retro.y and retro.z: the game's lines and columns;
// retro.w: 1 = deinterlace. crt: curve, mask strength, scanline and pixel hardness. luz.x: the
// brightness boost (scanlines and the mask darken the picture). t0 is the RGB picture at the
// capture's size, with the viewer's color settings already applied.
float3 fuente_retro(float2 uv) {
    float3 c = t0.SampleLevel(lin, uv, 0).rgb;
    if (retro.w > 0.5) {
        // Deinterlacing: each line is blended with the ones above and below (1-2-1), so the two
        // fields of a 480i frame in motion stop showing as comb lines. Filtering bilinear
        // samples one line apart is the same as filtering the lines and then scaling.
        float2 dy = float2(0.0, 1.0 / tam.y);
        c = 0.5 * c + 0.25 * (t0.SampleLevel(lin, uv - dy, 0).rgb
            + t0.SampleLevel(lin, uv + dy, 0).rgb);
    }
    return c;
}
// The CRT filters follow Timothy Lottes' public-domain CRT shader: each game pixel is a Gaussian
// spot, across (pixel hardness) and down (scanline hardness), added up in linear light; then a
// phosphor mask and, on the TV, a curved screen.
float3 a_lineal(float3 c) { return pow(saturate(c), 2.2); }
float3 a_pantalla(float3 c) { return pow(saturate(c), 1.0 / 2.2); }
// The game pixel `off` pixels away from `pos` (0..1), sampled at its center.
float3 juego(float2 pos, float2 off) {
    float2 res = retro.zy;
    pos = clamp((floor(pos * res + off) + 0.5) / res, 0.5 / res, 1.0 - 0.5 / res);
    return a_lineal(fuente_retro(pos));
}
// How far `pos` is from the center of its game pixel, in pixels (-0.5..0.5).
float2 distancia(float2 pos) {
    pos *= retro.zy;
    return -((pos - floor(pos)) - 0.5);
}
float gauss(float x, float dureza) { return exp2(dureza * x * x); }
float3 fila3(float2 pos, float off) {
    float3 b = juego(pos, float2(-1.0, off));
    float3 c = juego(pos, float2(0.0, off));
    float3 d = juego(pos, float2(1.0, off));
    float x = distancia(pos).x;
    float wb = gauss(x - 1.0, crt.w), wc = gauss(x, crt.w), wd = gauss(x + 1.0, crt.w);
    return (b * wb + c * wc + d * wd) / (wb + wc + wd);
}
float3 fila5(float2 pos, float off) {
    float3 a = juego(pos, float2(-2.0, off));
    float3 b = juego(pos, float2(-1.0, off));
    float3 c = juego(pos, float2(0.0, off));
    float3 d = juego(pos, float2(1.0, off));
    float3 e = juego(pos, float2(2.0, off));
    float x = distancia(pos).x;
    float wa = gauss(x - 2.0, crt.w), wb = gauss(x - 1.0, crt.w), wc = gauss(x, crt.w);
    float wd = gauss(x + 1.0, crt.w), we = gauss(x + 2.0, crt.w);
    return (a * wa + b * wb + c * wc + d * wd + e * we) / (wa + wb + wc + wd + we);
}
// The scanline above, this one and the one below, each with its Gaussian weight.
float3 lineas3(float2 pos) {
    float y = distancia(pos).y;
    return fila3(pos, -1.0) * gauss(y - 1.0, crt.z) + fila5(pos, 0.0) * gauss(y, crt.z)
        + fila3(pos, 1.0) * gauss(y + 1.0, crt.z);
}
// The curved screen of a TV (crt.x = 1: Lottes' 1/32 across and 1/24 down).
float2 curvar(float2 pos) {
    pos = pos * 2.0 - 1.0;
    pos *= 1.0 + pos.yx * pos.yx * float2(1.0 / 32.0, 1.0 / 24.0) * crt.x;
    return pos * 0.5 + 0.5;
}
// The phosphor mask at screen pixel `p`: a TV's shadow mask (RGB triads that shift every line)
// or a monitor's aperture grille (RGB columns).
float3 mascara(float2 p, uint modo) {
    float3 m = 1.0 - crt.y;
    float luz_fosforo = 1.0 + crt.y;
    float f = modo == 1 ? frac((p.x + floor(p.y) * 3.0) / 6.0) : frac(p.x / 3.0);
    if (f < 0.333) m.r = luz_fosforo;
    else if (f < 0.666) m.g = luz_fosforo;
    else m.b = luz_fosforo;
    return m;
}
float4 ps_retro(V i) : SV_Target {
    uint modo = uint(retro.x + 0.5);
    float2 uv = i.uv;
    if (modo == 4) {
        // Sharp pixels: sharp-bilinear (public domain, after rsn8887's sharp-bilinear-simple).
        // Each capture pixel is grown by the biggest whole factor that fits and only the seam
        // between two pixels is blended: crisp at any size, without shimmering.
        float2 texel = uv * tam.xy;
        float2 escala = max(floor(dst.xy / tam.xy), 1.0);
        float2 region = 0.5 - 0.5 / escala;
        float2 cd = frac(texel) - 0.5;
        float2 f = (cd - clamp(cd, -region, region)) * escala + 0.5;
        return float4(fuente_retro((floor(texel) + f) / tam.xy), 1);
    }
    if (modo == 0) {
        // Only deinterlacing: smooth scaling, or blocks with integer scaling.
        if (dst.w > 0.5) uv = (floor(uv * tam.xy) + 0.5) / tam.xy;
        return float4(fuente_retro(uv), 1);
    }
    if (crt.x > 0.0) {
        uv = curvar(uv);
        if (any(uv < 0.0) || any(uv > 1.0)) return float4(0, 0, 0, 1);
    }
    float3 c = lineas3(uv) * luz.x;
    if (crt.y > 0.0) c *= mascara(i.pos.xy, modo);
    return float4(a_pantalla(c), 1);
}
";

fn compilar(entrada: PCSTR, perfil: PCSTR) -> Result<Vec<u8>> {
    let mut codigo: Option<ID3DBlob> = None;
    let mut errores: Option<ID3DBlob> = None;
    // SAFETY: el texto vive durante la llamada; los blobs devueltos se leen dentro de su tamaño.
    unsafe {
        let r = D3DCompile(
            SHADERS.as_ptr().cast(),
            SHADERS.len(),
            PCSTR::null(),
            None,
            None,
            entrada,
            perfil,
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
        Ok(
            std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize())
                .to_vec(),
        )
    }
}

struct Plano {
    tex: ID3D11Texture2D,
    vista: ID3D11ShaderResourceView,
    /// Bytes por fila en el fotograma.
    fila: usize,
    filas: usize,
}

struct Texturas {
    sub: Sub,
    ancho: u32,
    alto: u32,
    planos: Vec<Plano>,
    /// Extra: la curva con la que se lee (HDR de la capturadora).
    curva: Curva,
}

/// Extra: brillo, contraste y gamma del visor (solo la pantalla: las capturas F12 quedan
/// como llegan por HDMI).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ajuste {
    /// −0,5 … 0,5 (0 = sin cambio).
    pub brillo: f32,
    /// 0,5 … 1,5 (1 = sin cambio).
    pub contraste: f32,
    /// 0,5 … 2 (1 = sin cambio; más alto aclara los tonos medios).
    pub gamma: f32,
    /// Extra: 0 … 2 (1 = sin cambio; 0 = blanco y negro).
    pub saturacion: f32,
    /// Extra: −1 (fría) … 1 (cálida); 0 = sin cambio.
    pub temperatura: f32,
    /// Extra: cuánto se nota la LUT de Ajustes (0 … 1).
    pub lut_fuerza: f32,
    /// Extra: FXAA (suavizado de bordes).
    pub fxaa: bool,
}

impl Default for Ajuste {
    fn default() -> Ajuste {
        Ajuste {
            brillo: 0.0,
            contraste: 1.0,
            gamma: 1.0,
            saturacion: 1.0,
            temperatura: 0.0,
            lut_fuerza: 1.0,
            fxaa: false,
        }
    }
}

impl Ajuste {
    /// Con los valores fuera de rango (o no numéricos) acotados.
    pub fn nuevo(brillo: f32, contraste: f32, gamma: f32) -> Ajuste {
        let acotar = |v: f32, min: f32, max: f32, si_no: f32| {
            if v.is_finite() {
                v.clamp(min, max)
            } else {
                si_no
            }
        };
        Ajuste {
            brillo: acotar(brillo, -0.5, 0.5, 0.0),
            contraste: acotar(contraste, 0.5, 1.5, 1.0),
            gamma: acotar(gamma, 0.5, 2.0, 1.0),
            ..Ajuste::default()
        }
    }

    /// Extra: con la saturación, la temperatura, la fuerza de la LUT y el FXAA (acotados).
    pub fn con_color(self, saturacion: f32, temperatura: f32, lut_fuerza: f32, fxaa: bool) -> Ajuste {
        let acotar = |v: f32, min: f32, max: f32, si_no: f32| {
            if v.is_finite() {
                v.clamp(min, max)
            } else {
                si_no
            }
        };
        Ajuste {
            saturacion: acotar(saturacion, 0.0, 2.0, 1.0),
            temperatura: acotar(temperatura, -1.0, 1.0, 0.0),
            lut_fuerza: acotar(lut_fuerza, 0.0, 1.0, 1.0),
            fxaa,
            ..self
        }
    }

    /// Mete brillo y contraste en la matriz YUV → RGB: `(rgb − ½) · contraste + ½ + brillo`.
    pub fn en_matriz(&self, m: [[f32; 4]; 3]) -> [[f32; 4]; 3] {
        let c = self.contraste;
        let desplazar = 0.5 * (1.0 - c) + self.brillo;
        m.map(|f| [f[0] * c, f[1] * c, f[2] * c, f[3] * c + desplazar])
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Constantes {
    filas: [[f32; 4]; 3],
    tam: [f32; 4],
    /// Tamaño de la imagen en pantalla (para saber si se escala).
    dst: [f32; 4],
    /// Extra: saturación, temperatura, tamaño de la LUT, fuerza de la LUT; FXAA.
    grado: [f32; 4],
    suave: [f32; 4],
    /// Extra: HDR de la capturadora: curva (0 SDR, 1 PQ, 2 HLG), cadena en HDR10, brillo y
    /// contraste.
    hdr: [f32; 4],
    /// Extra: retro filters: `retro`, `crt` and `luz` (see [`crate::retro::Retro::constantes`]).
    retro: [[f32; 4]; 3],
}

/// Textura BGRA del tamaño del video en la que se puede dibujar y leer.
struct ObjetivoRgb {
    tex: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    srv: ID3D11ShaderResourceView,
}

/// Rectángulo en pantalla: x, y, ancho, alto.
type Caja = (f32, f32, f32, f32);

/// Recursos de GPU independientes de la ventana (también los usan las pruebas).
pub struct Gpu {
    pub disp: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps_yuy2: ID3D11PixelShader,
    ps_nv12: ID3D11PixelShader,
    ps_rgb: ID3D11PixelShader,
    /// Extra: the retro filters.
    ps_retro: ID3D11PixelShader,
    muestreo: ID3D11SamplerState,
    cb: ID3D11Buffer,
    tex: Option<Texturas>,
    /// Imágenes RGB del tamaño del video, por turnos (la fluidez necesita la anterior viva).
    rgb: Vec<ObjetivoRgb>,
    siguiente: std::cell::Cell<usize>,
    /// Copia propia de una imagen de fuera (la intermedia de AMF) para poder leerla.
    copia: Option<ObjetivoRgb>,
    /// Si hay, se muestra esta imagen RGB en vez del fotograma YUV subido.
    pub fuente_rgb: Option<ID3D11ShaderResourceView>,
    /// Nitidez AMD FidelityFX CAS: `None` apagada, `Some(0..=1)` intensidad.
    pub nitidez: Option<f32>,
    /// Extra: RTX Video (NVIDIA): superresolución y HDR (ver [`crate::rtx`]).
    pub rtx: std::cell::RefCell<crate::rtx::RtxVisor>,
    /// Extra: AMD FSR 4 con flujo óptico (ver [`crate::escalado`]).
    pub fsr: std::cell::RefCell<crate::escalado::FsrVisor>,
    /// Extra: cuenta los fotogramas subidos (FSR no procesa dos veces el mismo).
    subidos: std::cell::Cell<u64>,
    /// Extra: la swapchain está en HDR10 (lo pone [`Pantalla`] antes de dibujar).
    pub salida_hdr: std::cell::Cell<bool>,
    /// Extra: el último dibujo fue HDR10 (salida de RTX Video HDR o señal HDR de la
    /// capturadora).
    dibujo_hdr: std::cell::Cell<bool>,
    /// Extra: lo elegido en «HDR de la capturadora».
    pub hdr_pedido: crate::hdr::Pedido,
    /// Extra: brillo, contraste y gamma de la pantalla.
    pub ajuste: Ajuste,
    /// Extra: escalado entero (el video crece solo de a 1×, 2×, 3×…, sin suavizar).
    pub entero: bool,
    /// Extra: retro filter, game lines, picture shape and deinterlacing.
    pub retro: crate::retro::Retro,
    /// Extra: the user's shader preset (.slangp) through librashader.
    slang: std::cell::RefCell<crate::slang::Slang>,
    /// Extra: la LUT de Ajustes (ruta, vista de la textura 3D y puntos por eje).
    lut: Option<(String, Option<(ID3D11ShaderResourceView, u32)>)>,
}

impl Gpu {
    pub fn nueva() -> Result<Gpu> {
        let mut disp: Option<ID3D11Device> = None;
        let mut ctx: Option<ID3D11DeviceContext> = None;
        // SAFETY: creación estándar de dispositivo; si no hay GPU (pruebas en CI) se usa WARP.
        unsafe {
            let mut r = Err(windows::core::Error::empty());
            // 11.1 primero: la fluidez AMD (AMF FRC) no arranca en un dispositivo 11.0.
            let niveles: [Option<&[D3D_FEATURE_LEVEL]>; 2] = [
                Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                None,
            ];
            // Extra: primero la GPU de alto rendimiento a propósito (con gráficos integrados y
            // una dedicada, la predeterminada puede ser la integrada); luego como antes.
            let elegido = chiaki_nvidia::adaptador::adaptador_preferido();
            if let Some((_, info)) = &elegido {
                tracing::info!("capture: GPU {} (driver {})", info.nombre, info.driver());
            }
            let adaptador = elegido.map(|(raw, _)| IDXGIAdapter::from_raw(raw));
            'fuera: for tipo in [
                D3D_DRIVER_TYPE_UNKNOWN,
                D3D_DRIVER_TYPE_HARDWARE,
                D3D_DRIVER_TYPE_WARP,
            ] {
                let a = match tipo {
                    D3D_DRIVER_TYPE_UNKNOWN => match &adaptador {
                        Some(a) => Some(a),
                        None => continue,
                    },
                    _ => None,
                };
                for n in niveles {
                    r = D3D11CreateDevice(
                        a,
                        tipo,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        n,
                        D3D11_SDK_VERSION,
                        Some(&mut disp),
                        None,
                        Some(&mut ctx),
                    );
                    if r.is_ok() {
                        break 'fuera;
                    }
                }
            }
            r?;
            let disp = disp.ok_or_else(windows::core::Error::empty)?;
            let ctx = ctx.ok_or_else(windows::core::Error::empty)?;
            let mut vs = None;
            disp.CreateVertexShader(&compilar(s!("vs"), s!("vs_5_0"))?, None, Some(&mut vs))?;
            let mut ps_yuy2 = None;
            disp.CreatePixelShader(
                &compilar(s!("ps_yuy2"), s!("ps_5_0"))?,
                None,
                Some(&mut ps_yuy2),
            )?;
            let mut ps_nv12 = None;
            disp.CreatePixelShader(
                &compilar(s!("ps_nv12"), s!("ps_5_0"))?,
                None,
                Some(&mut ps_nv12),
            )?;
            let mut ps_rgb = None;
            disp.CreatePixelShader(
                &compilar(s!("ps_rgb"), s!("ps_5_0"))?,
                None,
                Some(&mut ps_rgb),
            )?;
            let mut ps_retro = None;
            disp.CreatePixelShader(
                &compilar(s!("ps_retro"), s!("ps_5_0"))?,
                None,
                Some(&mut ps_retro),
            )?;
            let mut muestreo = None;
            disp.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut muestreo),
            )?;
            let mut cb = None;
            disp.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: std::mem::size_of::<Constantes>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut cb),
            )?;
            let falta = windows::core::Error::empty;
            Ok(Gpu {
                disp,
                ctx,
                vs: vs.ok_or_else(falta)?,
                ps_yuy2: ps_yuy2.ok_or_else(falta)?,
                ps_nv12: ps_nv12.ok_or_else(falta)?,
                ps_rgb: ps_rgb.ok_or_else(falta)?,
                ps_retro: ps_retro.ok_or_else(falta)?,
                muestreo: muestreo.ok_or_else(falta)?,
                cb: cb.ok_or_else(falta)?,
                tex: None,
                rgb: Vec::new(),
                siguiente: std::cell::Cell::new(0),
                copia: None,
                fuente_rgb: None,
                nitidez: None,
                rtx: Default::default(),
                fsr: Default::default(),
                subidos: Default::default(),
                salida_hdr: Default::default(),
                dibujo_hdr: Default::default(),
                hdr_pedido: Default::default(),
                ajuste: Ajuste::default(),
                entero: false,
                retro: Default::default(),
                slang: Default::default(),
                lut: None,
            })
        }
    }

    /// Extra: the user's shader preset (`.slangp`; `""` = none), loaded only when it changes.
    /// The error text (without the path) when it couldn't be loaded.
    pub fn poner_slang(&self, ruta: &str) -> Option<String> {
        self.slang.borrow_mut().poner(&self.disp, ruta)
    }

    pub fn hay_video(&self) -> bool {
        self.tex.is_some()
    }

    /// Extra: la LUT 3D (.cube) de Ajustes; `""` = sin. Solo se lee de nuevo si cambia la ruta.
    pub fn poner_lut(&mut self, ruta: &str) {
        if self.lut.as_ref().is_some_and(|(r, _)| r == ruta) {
            return;
        }
        let vista = if ruta.is_empty() {
            None
        } else {
            match chiaki_media::lut::abrir(std::path::Path::new(ruta)) {
                Ok(cubo) => match self.textura_lut(&cubo) {
                    Ok(v) => {
                        tracing::info!("capture: color LUT loaded ({0}x{0}x{0})", cubo.tam);
                        Some((v, cubo.tam))
                    }
                    Err(e) => {
                        tracing::warn!("capture: could not create the color LUT texture: {e}");
                        None
                    }
                },
                Err(e) => {
                    tracing::warn!("capture: could not read the color LUT: {e}");
                    None
                }
            }
        };
        self.lut = Some((ruta.to_owned(), vista));
    }

    /// La LUT como textura 3D `R16G16B16A16_UNORM` (x = rojo, y = verde, z = azul).
    fn textura_lut(&self, cubo: &chiaki_media::lut::Cubo) -> Result<ID3D11ShaderResourceView> {
        let datos = cubo.rgba16();
        let fila = cubo.tam * 8;
        // SAFETY: `datos` mide tam³ × 4 × 2 bytes y vive hasta después de crear la textura.
        unsafe {
            let mut tex: Option<ID3D11Texture3D> = None;
            self.disp.CreateTexture3D(
                &D3D11_TEXTURE3D_DESC {
                    Width: cubo.tam,
                    Height: cubo.tam,
                    Depth: cubo.tam,
                    MipLevels: 1,
                    Format: DXGI_FORMAT_R16G16B16A16_UNORM,
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                },
                Some(&D3D11_SUBRESOURCE_DATA {
                    pSysMem: datos.as_ptr().cast(),
                    SysMemPitch: fila,
                    SysMemSlicePitch: fila * cubo.tam,
                }),
                Some(&mut tex),
            )?;
            let tex = tex.ok_or_else(windows::core::Error::empty)?;
            let mut srv = None;
            self.disp.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
            srv.ok_or_else(windows::core::Error::empty)
        }
    }

    fn vista_lut(&self) -> Option<(ID3D11ShaderResourceView, u32)> {
        self.lut.as_ref().and_then(|(_, v)| v.clone())
    }

    pub fn tam_video(&self) -> Option<(u32, u32)> {
        self.tex.as_ref().map(|t| (t.ancho, t.alto))
    }

    /// Extra: la curva con la que se lee el fotograma subido (SDR sin video).
    pub fn curva(&self) -> Curva {
        self.tex.as_ref().map_or(Curva::Sdr, |t| t.curva)
    }

    /// Extra: la matriz YUV → RGB para el fotograma subido: la elegida con F2, con los niveles
    /// de 10 bits y los colores BT.2020 si toca.
    pub fn matriz(&self, m: formato::Matriz, r: formato::Rango) -> [[f32; 4]; 3] {
        match &self.tex {
            Some(t) => formato::yuv_a_rgb_para(m, r, t.sub, t.curva),
            None => formato::yuv_a_rgb(m, r),
        }
    }

    fn objetivo_rgb(&self, ancho: u32, alto: u32, formato: DXGI_FORMAT) -> Result<ObjetivoRgb> {
        // SAFETY: descripción válida; textura de la GPU para dibujar y leer.
        unsafe {
            let mut tex = None;
            self.disp.CreateTexture2D(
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
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                },
                None,
                Some(&mut tex),
            )?;
            let tex = tex.ok_or_else(windows::core::Error::empty)?;
            let (mut rtv, mut srv) = (None, None);
            self.disp
                .CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
            self.disp
                .CreateShaderResourceView(&tex, None, Some(&mut srv))?;
            Ok(ObjetivoRgb {
                tex,
                rtv: rtv.ok_or_else(windows::core::Error::empty)?,
                srv: srv.ok_or_else(windows::core::Error::empty)?,
            })
        }
    }

    /// Convierte el fotograma subido a RGB (sin nitidez) en la siguiente imagen del turno y la
    /// devuelve. Es la entrada de la fluidez AMD y del escalado suave.
    pub fn a_rgb(
        &self,
        matriz: [[f32; 4]; 3],
    ) -> Option<(ID3D11Texture2D, ID3D11ShaderResourceView)> {
        let t = self.tex.as_ref()?;
        let i = self.siguiente.get();
        let o = self.rgb.get(i)?;
        self.siguiente.set((i + 1) % self.rgb.len());
        let (w, h) = (t.ancho as f32, t.alto as f32);
        self.pasada(
            &o.rtv,
            (0.0, 0.0, w, h),
            &self.yuv_ps(),
            &self.vistas_yuv(),
            None,
            matriz,
        );
        // La imagen va a ser la entrada de otro (AMF FRC, RTX Video): no puede quedar enlazada
        // como destino de dibujo. Si queda, Direct3D 11 anula en silencio su enlace como entrada
        // y FRC interpola desde nada: la intermedia salía negra (el parpadeo imagen–negro).
        // SAFETY: contexto inmediato del visor, en su hilo.
        unsafe { self.ctx.OMSetRenderTargets(None, None) };
        Some((o.tex.clone(), o.srv.clone()))
    }

    /// Copia una imagen BGRA de fuera (misma medida que el video) a una textura propia legible.
    pub fn dispositivo(&self) -> &ID3D11Device {
        &self.disp
    }

    /// Como [`Gpu::copiar_a_vista`] con un puntero crudo (las texturas que devuelve AMF).
    ///
    /// # Safety
    /// `tex` debe ser un `ID3D11Texture2D` vivo del mismo dispositivo.
    pub unsafe fn copiar_raw(
        &self,
        tex: *mut std::ffi::c_void,
    ) -> Option<ID3D11ShaderResourceView> {
        // SAFETY: lo garantiza quien llama; solo se toma prestada.
        let t = unsafe { ID3D11Texture2D::from_raw_borrowed(&tex) }?;
        self.copiar_a_vista(t)
    }

    pub fn copiar_a_vista(&self, tex: &ID3D11Texture2D) -> Option<ID3D11ShaderResourceView> {
        let o = self.copia.as_ref()?;
        let mut d = D3D11_TEXTURE2D_DESC::default();
        let mut m = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: texturas del mismo dispositivo; se comprueba que encajan antes de copiar.
        unsafe {
            tex.GetDesc(&mut d);
            o.tex.GetDesc(&mut m);
            if (d.Width, d.Height, d.Format) != (m.Width, m.Height, m.Format) {
                return None;
            }
            self.ctx.CopyResource(&o.tex, tex);
        }
        Some(o.srv.clone())
    }

    fn yuv_ps(&self) -> ID3D11PixelShader {
        match &self.tex {
            // Extra: P010 es NV12 en 16 bits (y Y210, YUY2).
            Some(t) if matches!(t.sub, Sub::Nv12 | Sub::P010) => self.ps_nv12.clone(),
            _ => self.ps_yuy2.clone(),
        }
    }

    fn vistas_yuv(&self) -> Vec<Option<ID3D11ShaderResourceView>> {
        self.tex
            .as_ref()
            .map(|t| t.planos.iter().map(|p| Some(p.vista.clone())).collect())
            .unwrap_or_default()
    }

    /// Una pasada de dibujo a `caja` dentro de `rtv`.
    fn pasada(
        &self,
        rtv: &ID3D11RenderTargetView,
        caja: Caja,
        ps: &ID3D11PixelShader,
        vistas: &[Option<ID3D11ShaderResourceView>],
        nitidez: Option<f32>,
        matriz: [[f32; 4]; 3],
    ) {
        let Some(t) = &self.tex else { return };
        self.pasada_de(rtv, caja, ps, vistas, nitidez, matriz, (t.ancho, t.alto));
    }

    /// Extra: como [`Gpu::pasada`], con una fuente de otro tamaño que el video (la salida de
    /// RTX Video).
    #[allow(clippy::too_many_arguments)]
    fn pasada_de(
        &self,
        rtv: &ID3D11RenderTargetView,
        caja: Caja,
        ps: &ID3D11PixelShader,
        vistas: &[Option<ID3D11ShaderResourceView>],
        nitidez: Option<f32>,
        matriz: [[f32; 4]; 3],
        fuente: (u32, u32),
    ) {
        let (x, y, w, h) = caja;
        let lut = self.vista_lut();
        let a = self.ajuste;
        // Extra: con señal HDR, el brillo y el contraste van en el shader después de adaptar los
        // tonos, no en la matriz.
        let curva = self.curva();
        let (filas, hdr) = if curva.es_hdr() {
            let cadena = if self.salida_hdr.get() { 1.0 } else { 0.0 };
            (matriz, [curva.numero(), cadena, a.brillo, a.contraste])
        } else {
            (self.ajuste.en_matriz(matriz), [0.0, 0.0, 0.0, 1.0])
        };
        let c = Constantes {
            grado: [
                a.saturacion,
                a.temperatura,
                lut.as_ref().map_or(0.0, |(_, tam)| *tam as f32),
                a.lut_fuerza,
            ],
            suave: [if a.fxaa { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
            filas,
            hdr,
            tam: [
                fuente.0 as f32,
                fuente.1 as f32,
                if nitidez.is_some() { 1.0 } else { 0.0 },
                nitidez.unwrap_or(0.0),
            ],
            dst: [w, h, self.ajuste.gamma, if self.entero { 1.0 } else { 0.0 }],
            retro: self.retro.constantes(fuente, (w, h)),
        };
        // SAFETY: recursos propios del mismo dispositivo.
        unsafe {
            self.ctx
                .UpdateSubresource(&self.cb, 0, None, (&c as *const Constantes).cast(), 0, 0);
            self.ctx
                .OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            self.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: x,
                TopLeftY: y,
                Width: w,
                Height: h,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            // AMF (fluidez) usa el mismo contexto inmediato y puede dejar su estado puesto.
            self.ctx.IASetInputLayout(None);
            self.ctx.RSSetState(None);
            self.ctx.OMSetBlendState(None, None, u32::MAX);
            self.ctx.OMSetDepthStencilState(None, 0);
            self.ctx
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.ctx.VSSetShader(&self.vs, None);
            self.ctx.PSSetShader(ps, None);
            self.ctx.PSSetShaderResources(0, Some(vistas));
            self.ctx
                .PSSetShaderResources(2, Some(&[lut.map(|(v, _)| v)]));
            self.ctx
                .PSSetSamplers(0, Some(&[Some(self.muestreo.clone())]));
            self.ctx
                .PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            self.ctx.Draw(3, 0);
            // Suelta las vistas: la misma textura puede ser el destino de la próxima pasada.
            self.ctx.PSSetShaderResources(0, Some(&[None, None]));
        }
    }

    fn plano(&self, formato: DXGI_FORMAT, ancho: u32, alto: u32, fila: usize) -> Result<Plano> {
        // SAFETY: descripción válida; textura dinámica escribible por la CPU.
        unsafe {
            let mut tex = None;
            self.disp.CreateTexture2D(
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
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    MiscFlags: 0,
                },
                None,
                Some(&mut tex),
            )?;
            let tex = tex.ok_or_else(windows::core::Error::empty)?;
            let mut vista = None;
            self.disp
                .CreateShaderResourceView(&tex, None, Some(&mut vista))?;
            Ok(Plano {
                tex,
                vista: vista.ok_or_else(windows::core::Error::empty)?,
                fila,
                filas: alto as usize,
            })
        }
    }

    /// Sube el fotograma a la GPU (crea las texturas si cambió el tamaño o el formato).
    pub fn subir(&mut self, f: &Fotograma) -> Result<()> {
        if f.ancho == 0 || f.alto == 0 || f.datos.is_empty() {
            return Ok(());
        }
        // Extra: con qué curva se lee (HDR de la capturadora).
        let curva = crate::hdr::curva(self.hdr_pedido, f.senal, f.sub);
        let igual = self.tex.as_ref().is_some_and(|t| {
            t.sub == f.sub && t.ancho == f.ancho && t.alto == f.alto && t.curva == curva
        });
        if !igual {
            let (w, h) = (f.ancho, f.alto);
            let planos = match f.sub {
                Sub::Nv12 => vec![
                    self.plano(DXGI_FORMAT_R8_UNORM, w, h, w as usize)?,
                    self.plano(DXGI_FORMAT_R8G8_UNORM, w / 2, h / 2, w as usize)?,
                ],
                // Extra: 10 bits en palabras de 16: como NV12 y YUY2, en texturas de 16 bits.
                Sub::P010 => vec![
                    self.plano(DXGI_FORMAT_R16_UNORM, w, h, w as usize * 2)?,
                    self.plano(DXGI_FORMAT_R16G16_UNORM, w / 2, h / 2, w as usize * 2)?,
                ],
                Sub::Y210 => vec![self.plano(
                    DXGI_FORMAT_R16G16B16A16_UNORM,
                    w / 2,
                    h,
                    w as usize * 4,
                )?],
                _ => vec![self.plano(DXGI_FORMAT_R8G8B8A8_UNORM, w / 2, h, w as usize * 2)?],
            };
            self.tex = Some(Texturas {
                sub: f.sub,
                ancho: w,
                alto: h,
                planos,
                curva,
            });
            self.fuente_rgb = None;
            // Extra: con señal HDR, las imágenes intermedias en 10 bits (en 8, PQ se ve a
            // escalones). La copia sigue en BGRA: recibe imágenes de fuera de ese formato.
            let formato = if curva.es_hdr() {
                DXGI_FORMAT_R10G10B10A2_UNORM
            } else {
                DXGI_FORMAT_B8G8R8A8_UNORM
            };
            self.rgb = (0..3)
                .map(|_| self.objetivo_rgb(w, h, formato))
                .collect::<Result<_>>()?;
            self.copia = Some(self.objetivo_rgb(w, h, DXGI_FORMAT_B8G8R8A8_UNORM)?);
        }
        // Extra: FSR mira si es un corte de escena (solo si está pedido).
        self.fsr.get_mut().mirar(f);
        self.subidos.set(self.subidos.get().wrapping_add(1));
        let Some(t) = &self.tex else { return Ok(()) };
        let mut desde = 0usize;
        for p in &t.planos {
            let fin = desde + p.fila * p.filas;
            let Some(datos) = f.datos.get(desde..fin) else {
                break;
            };
            // SAFETY: se escribe fila a fila dentro de RowPitch × filas del mapeo.
            unsafe {
                let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                self.ctx
                    .Map(&p.tex, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m))?;
                let base = m.pData.cast::<u8>();
                for (i, fila) in datos.chunks_exact(p.fila).enumerate() {
                    std::ptr::copy_nonoverlapping(
                        fila.as_ptr(),
                        base.add(i * m.RowPitch as usize),
                        p.fila,
                    );
                }
                self.ctx.Unmap(&p.tex, 0);
            }
            desde = fin;
        }
        Ok(())
    }

    /// Extra: ¿el último [`Gpu::dibujar`] dibujó HDR10?
    pub fn dibujo_hdr(&self) -> bool {
        self.dibujo_hdr.get()
    }

    /// Extra: pasa la imagen RGB actual por RTX Video, si está pedido y hace falta.
    fn rtx_video(
        &self,
        matriz: [[f32; 4]; 3],
        video: (u32, u32),
        caja: Caja,
    ) -> Option<(ID3D11ShaderResourceView, (u32, u32), bool)> {
        let mut rtx = self.rtx.borrow_mut();
        if !rtx.vsr && !rtx.hdr {
            rtx.apagar();
            return None;
        }
        let tex = match &self.fuente_rgb {
            // SAFETY: vista viva de una textura 2D propia (la de la fluidez).
            Some(v) => unsafe { v.GetResource() }
                .ok()?
                .cast::<ID3D11Texture2D>()
                .ok()?,
            None => self.a_rgb(matriz)?.0,
        };
        rtx.procesar(
            &self.disp,
            &tex,
            video,
            (caja.2, caja.3),
            self.salida_hdr.get(),
        )
    }

    /// Extra: pasa el cuadro actual por AMD FSR 4, si está pedido y hace falta. Devuelve la
    /// imagen ampliada (del tamaño de la caja) y su tamaño; `None` = dibujar como siempre.
    fn fsr_video(
        &self,
        matriz: [[f32; 4]; 3],
        video: (u32, u32),
        caja: Caja,
    ) -> Option<(ID3D11ShaderResourceView, (u32, u32))> {
        let mut fsr = self.fsr.borrow_mut();
        if !fsr.pedido {
            fsr.apagar();
            return None;
        }
        let entrada = fsr.preparar(&self.disp, video, (caja.2, caja.3))?;
        let salida = crate::escalado::ampliar(video, (caja.2, caja.3))?;
        let origen = self.fuente_rgb.as_ref().map_or(0, |v| v.as_raw() as usize);
        let clave = (self.subidos.get(), origen, video, salida);
        if let Some(hecho) = fsr.ya_hecho(clave) {
            return Some(hecho);
        }
        // El cuadro en RGB (el de la fluidez o el convertido ahora), 1:1 y sin nitidez, en la
        // entrada de FSR.
        let lleno = (0.0, 0.0, video.0 as f32, video.1 as f32);
        match &self.fuente_rgb {
            Some(v) => {
                self.pasada_de(&entrada, lleno, &self.ps_rgb, &[Some(v.clone())], None, matriz, video)
            }
            None => self.pasada(&entrada, lleno, &self.yuv_ps(), &self.vistas_yuv(), None, matriz),
        }
        // La entrada la lee ahora el flujo óptico: no puede quedar enlazada como destino.
        // SAFETY: contexto inmediato del visor, en su hilo.
        unsafe { self.ctx.OMSetRenderTargets(None, None) };
        fsr.procesar(clave)
    }

    /// Dibuja el video encajado (sin deformar) en `rtv` de tamaño `destino`.
    pub fn dibujar(
        &self,
        rtv: &ID3D11RenderTargetView,
        destino: (u32, u32),
        matriz: [[f32; 4]; 3],
    ) {
        // SAFETY: destino del mismo dispositivo.
        unsafe { self.ctx.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.0, 1.0]) };
        let Some(t) = &self.tex else { return };
        // Extra: with a picture shape (4:3, 8:7, 16:9) the picture is stretched to it.
        let caja =
            crate::retro::caja((t.ancho, t.alto), destino, self.retro.forma, self.entero);
        self.dibujo_hdr.set(false);
        // Extra: con señal HDR de la capturadora, sin RTX Video ni FSR (son para SDR en 8 bits).
        let fuente_hdr = t.curva.es_hdr();
        if fuente_hdr {
            self.rtx.borrow_mut().apagar();
            self.fsr.borrow_mut().apagar();
        }
        // Extra: retro filter or deinterlacing (SDR only: retro consoles don't send HDR). The
        // picture is converted to RGB with the viewer's colors and the retro pass draws it, with
        // no RTX Video, FSR, CAS or FXAA on top (they'd blur or sharpen the scanlines). RTX
        // Video and FSR stay as they were and come back when the filter is turned off.
        if self.retro.activo() && !fuente_hdr {
            let rgb = match &self.fuente_rgb {
                Some(v) => Some(v.clone()),
                None => self.a_rgb(matriz).map(|(_, v)| v),
            };
            if let Some(v) = rgb {
                // Extra: the user's .slangp preset; if it isn't loaded or fails, the retro pass
                // without a filter (deinterlacing only, if it's on).
                if self.retro.filtro == crate::retro::Filtro::Slang
                    && self.slang.borrow_mut().dibujar(&self.ctx, &v, rtv, caja)
                {
                    return;
                }
                self.pasada(rtv, caja, &self.ps_retro, &[Some(v)], None, matriz);
                return;
            }
        }
        // Extra: RTX Video (NVIDIA): la imagen RGB (la de la fluidez o la convertida ahora) pasa
        // por el driver y se dibuja 1:1. Sin nada que hacer, sigue como siempre. Con escalado
        // entero no: se pidió ver los píxeles tal cual, sin suavizar.
        if !self.entero
            && !fuente_hdr
            && let Some((v, tam, hdr)) = self.rtx_video(matriz, (t.ancho, t.alto), caja)
        {
            self.dibujo_hdr.set(hdr);
            // En HDR10 la imagen está en PQ: sin nitidez CAS (pensada para SDR).
            let nitidez = if hdr { None } else { self.nitidez };
            self.pasada_de(rtv, caja, &self.ps_rgb, &[Some(v)], nitidez, matriz, tam);
            return;
        }
        // Extra: AMD FSR 4: la imagen ampliada se dibuja 1:1 (con la nitidez CAS si está puesta).
        // Con escalado entero no, como RTX Video.
        if !self.entero
            && !fuente_hdr
            && let Some((v, tam)) = self.fsr_video(matriz, (t.ancho, t.alto), caja)
        {
            self.pasada_de(rtv, caja, &self.ps_rgb, &[Some(v)], self.nitidez, matriz, tam);
            return;
        }
        // Extra: señal HDR en la cadena HDR10: sin nitidez CAS (pensada para SDR).
        let salida_hdr = fuente_hdr && self.salida_hdr.get();
        self.dibujo_hdr.set(salida_hdr);
        let nitidez = if salida_hdr { None } else { self.nitidez };
        let escala = (caja.2 - t.ancho as f32).abs() > 0.5 || (caja.3 - t.alto as f32).abs() > 0.5;
        // RGB: lo que ponga la fluidez o, si la ventana no mide lo mismo que el video, el
        // fotograma convertido para escalarlo suave.
        // Extra: el FXAA va sobre la imagen ya convertida a RGB (también a 1:1).
        let fxaa = self.ajuste.fxaa && !self.entero;
        let rgb = match (&self.fuente_rgb, escala || fxaa) {
            (Some(v), _) => Some(v.clone()),
            (None, true) => self.a_rgb(matriz).map(|(_, v)| v),
            (None, false) => None,
        };
        match rgb {
            Some(v) => self.pasada(rtv, caja, &self.ps_rgb, &[Some(v)], nitidez, matriz),
            None => self.pasada(
                rtv,
                caja,
                &self.yuv_ps(),
                &self.vistas_yuv(),
                nitidez,
                matriz,
            ),
        }
    }
}

/// Aviso en pantalla.
#[derive(Clone, Debug, PartialEq)]
pub struct Aviso {
    pub texto: String,
    /// Grande en el centro (sin señal) o pequeño abajo (atajos, cambios).
    pub centrado: bool,
}

struct Textos {
    ctx: ID2D1DeviceContext,
    grande: IDWriteTextFormat,
    chico: IDWriteTextFormat,
    blanco: ID2D1SolidColorBrush,
    fondo: ID2D1SolidColorBrush,
    objetivo: Option<ID2D1Bitmap1>,
    /// Extra: menú, avisos y estadísticas dentro de la imagen (pantalla completa).
    encima: Option<ID2D1Bitmap1>,
}

/// La ventana con su cadena de intercambio.
pub struct Pantalla {
    pub gpu: Gpu,
    cadena: IDXGISwapChain2,
    espera: HANDLE,
    tearing: bool,
    /// Extra: esperar el refresco del monitor al presentar (Ajustes, de fábrica sí).
    pub vsync: bool,
    flags: DXGI_SWAP_CHAIN_FLAG,
    rtv: Option<ID3D11RenderTargetView>,
    textos: Textos,
    pub tam: (u32, u32),
    /// Extra: la ventana (para saber en qué monitor está).
    hwnd: HWND,
    /// Extra: si el monitor de la ventana está en HDR.
    vigia: chiaki_nvidia::hdr::Vigia,
    /// Extra: la swapchain está en HDR10 (R10G10B10A2, PQ/BT.2020) para RTX Video HDR.
    hdr10: bool,
    /// Extra: el monitor de la ventana estaba en HDR en el último dibujo.
    monitor_hdr: bool,
    /// Extra: el monitor no aceptó HDR10 para la señal HDR de la capturadora: se adapta a SDR
    /// hasta que cambie el monitor.
    hdr10_no: bool,
    /// Extra: el monitor tiene FreeSync encendido (ver `vrr.rs`): se presenta sin esperar el
    /// refresco, cada imagen a su hora, como mucho a `hz_max`.
    pub vrr: bool,
    pub hz_max: Option<u32>,
    /// Extra: cuándo se presentó la última imagen (para no pasar de `hz_max` con FreeSync).
    ultimo: Option<std::time::Instant>,
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

impl Pantalla {
    pub fn nueva(hwnd: HWND) -> Result<Pantalla> {
        let gpu = Gpu::nueva()?;
        // SAFETY: objetos COM del mismo dispositivo y ventana válida.
        unsafe {
            let dxgi: IDXGIDevice = gpu.disp.cast()?;
            let fabrica: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let mut permitido = BOOL(0);
            let tearing = fabrica.cast::<IDXGIFactory5>().is_ok_and(|f5| {
                f5.CheckFeatureSupport(
                    DXGI_FEATURE_PRESENT_ALLOW_TEARING,
                    (&mut permitido as *mut BOOL).cast(),
                    std::mem::size_of::<BOOL>() as u32,
                )
                .is_ok()
                    && permitido.as_bool()
            });
            let mut flags = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
            if tearing {
                flags |= DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING;
            }
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 0,
                Height: 0,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: BOOL(0),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_UNSPECIFIED,
                Flags: flags.0 as u32,
            };
            let cadena: IDXGISwapChain2 = fabrica
                .CreateSwapChainForHwnd(&gpu.disp, hwnd, &desc, None, None)?
                .cast()?;
            fabrica.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;
            // Una sola imagen en cola: lo que llega de la capturadora sale en el siguiente refresco.
            cadena.SetMaximumFrameLatency(1)?;
            let espera = cadena.GetFrameLatencyWaitableObject();

            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let ctx = d2d
                .CreateDevice(&dxgi)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let formato = |tam: f32| -> Result<IDWriteTextFormat> {
                let f = dw.CreateTextFormat(
                    w!("Segoe UI"),
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    tam,
                    w!("es-es"),
                )?;
                f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                Ok(f)
            };
            let textos = Textos {
                grande: formato(30.0)?,
                chico: formato(20.0)?,
                blanco: ctx.CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 1.0), None)?,
                fondo: ctx.CreateSolidColorBrush(&color(0.0, 0.0, 0.0, 0.72), None)?,
                ctx,
                objetivo: None,
                encima: None,
            };
            let mut p = Pantalla {
                gpu,
                cadena,
                espera,
                tearing,
                vsync: true,
                flags,
                rtv: None,
                textos,
                tam: (0, 0),
                hwnd,
                vigia: chiaki_nvidia::hdr::Vigia::new(),
                hdr10: false,
                monitor_hdr: false,
                hdr10_no: false,
                vrr: false,
                hz_max: None,
                ultimo: None,
            };
            p.crear_objetivos()?;
            Ok(p)
        }
    }

    fn crear_objetivos(&mut self) -> Result<()> {
        // SAFETY: el búfer 0 de una cadena flip en D3D11 es siempre el de atrás actual.
        unsafe {
            let atras: ID3D11Texture2D = self.cadena.GetBuffer(0)?;
            let mut d = D3D11_TEXTURE2D_DESC::default();
            atras.GetDesc(&mut d);
            self.tam = (d.Width, d.Height);
            let mut rtv = None;
            self.gpu
                .disp
                .CreateRenderTargetView(&atras, None, Some(&mut rtv))?;
            self.rtv = rtv;
            // Extra: Direct2D no dibuja en R10G10B10A2: en HDR10 no hay avisos sobre la imagen
            // (con la capa privada van en otra ventana; sin ella, solo se pierden mientras dure).
            if self.hdr10 {
                return Ok(());
            }
            let sup: IDXGISurface = self.cadena.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: ManuallyDrop::new(None),
            };
            self.textos.objetivo = Some(
                self.textos
                    .ctx
                    .CreateBitmapFromDxgiSurface(&sup, Some(&props))?,
            );
        }
        Ok(())
    }

    /// La ventana cambió de tamaño.
    pub fn redimensionar(&mut self) -> Result<()> {
        self.rtv = None;
        // SAFETY: se sueltan todas las referencias a los búferes antes de ResizeBuffers.
        unsafe {
            self.textos.ctx.SetTarget(None::<&ID2D1Image>);
            self.textos.objetivo = None;
            self.gpu.ctx.OMSetRenderTargets(None, None);
            self.gpu.ctx.Flush();
            self.cadena
                .ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, self.flags)?;
        }
        self.crear_objetivos()
    }

    /// Extra: ¿el monitor de la ventana estaba en HDR en el último dibujo?
    pub fn monitor_hdr(&self) -> bool {
        self.monitor_hdr
    }

    /// Extra: pasa la swapchain a HDR10 (R10G10B10A2 + PQ/BT.2020) o la devuelve a SDR (BGRA8),
    /// si el monitor de la ventana admite ese espacio de color.
    fn poner_hdr10(&mut self, si: bool) -> Result<()> {
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
        };
        use windows::Win32::Graphics::Dxgi::{
            DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT, IDXGISwapChain3,
        };
        if self.hdr10 == si {
            return Ok(());
        }
        let (espacio, formato) = if si {
            (
                DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
                DXGI_FORMAT_R10G10B10A2_UNORM,
            )
        } else {
            (
                DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                DXGI_FORMAT_B8G8R8A8_UNORM,
            )
        };
        // SAFETY: se sueltan todas las referencias a los búferes antes de ResizeBuffers.
        unsafe {
            let c3: IDXGISwapChain3 = self.cadena.cast()?;
            let admite = c3.CheckColorSpaceSupport(espacio).unwrap_or(0);
            if admite & DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT.0 as u32 == 0 {
                return Err(windows::core::Error::new(
                    windows::Win32::Foundation::E_INVALIDARG,
                    "the output does not support that color space",
                ));
            }
            self.rtv = None;
            self.textos.ctx.SetTarget(None::<&ID2D1Image>);
            self.textos.objetivo = None;
            self.gpu.ctx.OMSetRenderTargets(None, None);
            self.gpu.ctx.Flush();
            self.cadena.ResizeBuffers(0, 0, 0, formato, self.flags)?;
            c3.SetColorSpace1(espacio)?;
        }
        self.hdr10 = si;
        tracing::info!("capture: swapchain in {}", if si { "HDR10" } else { "SDR" });
        self.crear_objetivos()
    }

    /// Espera (como mucho `ms`) a que la cadena acepte otra imagen sin hacer cola.
    pub fn esperar_turno(&self, ms: u32) {
        // SAFETY: handle de la propia cadena.
        let _ = unsafe { WaitForSingleObjectEx(self.espera, ms, true) };
    }

    /// Dibuja el video actual (y el aviso, si hay) y lo presenta ya.
    /// Presenta el fotograma. `espera` tapa la imagen con una pantalla de espera (modo
    /// streamer sin señal: es lo que ven en Discord y en la grabación); `aviso` solo se dibuja
    /// aquí si no hay capa privada.
    pub fn presentar(
        &mut self,
        matriz: [[f32; 4]; 3],
        espera: Option<&str>,
        aviso: Option<&Aviso>,
    ) -> Result<()> {
        // Extra: HDR10 solo mientras RTX Video HDR esté pedido, haya video y el monitor de la
        // ventana esté en HDR; si este cuadro no salió en HDR, de vuelta a SDR y otra vez.
        let monitor_hdr = self
            .vigia
            .consultar(self.hwnd.0 as isize)
            .is_some_and(|m| m.hdr);
        if monitor_hdr != self.monitor_hdr {
            self.hdr10_no = false;
        }
        self.monitor_hdr = monitor_hdr;
        // Extra: también con señal HDR de la capturadora (entonces sin RTX Video, que es para
        // SDR).
        let fuente_hdr = self.gpu.curva().es_hdr();
        // Extra: the retro pass draws SDR, so no HDR10 for RTX Video while it's on.
        let quiere_rtx =
            !fuente_hdr && !self.gpu.retro.activo() && self.gpu.rtx.borrow().quiere_hdr();
        let quiere = self.monitor_hdr
            && espera.is_none()
            && self.gpu.hay_video()
            && (quiere_rtx || (fuente_hdr && !self.hdr10_no));
        if quiere != self.hdr10
            && let Err(e) = self.poner_hdr10(quiere)
        {
            tracing::warn!("capture: could not switch the swapchain to HDR10={quiere}: {e}");
            if quiere_rtx {
                self.gpu.rtx.borrow_mut().sin_hdr();
            } else if quiere {
                self.hdr10_no = true;
            }
        }
        self.gpu.salida_hdr.set(self.hdr10);
        let Some(rtv) = &self.rtv else { return Ok(()) };
        self.gpu.dibujar(rtv, self.tam, matriz);
        if self.hdr10 && !self.gpu.dibujo_hdr() {
            self.poner_hdr10(false)?;
            self.gpu.salida_hdr.set(false);
            let Some(rtv) = &self.rtv else { return Ok(()) };
            self.gpu.dibujar(rtv, self.tam, matriz);
        }
        if let Some(t) = espera {
            self.dibujar_espera(t)?;
        }
        if let Some(a) = aviso {
            self.dibujar_aviso(a)?;
        }
        self.dibujar_encima()?;
        // Extra: con sincronización vertical (de fábrica) cada cuadro espera el refresco: sin la
        // línea que corta la imagen, que salía en cualquier altura con el monitor a Hz fijos (sin
        // FreeSync activo) o con la fluidez AMD, que presenta a destiempo. Sin ella, presentación
        // inmediata: hasta un refresco antes, pero puede cortarse.
        // Extra: con FreeSync encendido, sin esperar: es lo que hace falta para que el monitor
        // siga a las imágenes (con `Present(1, 0)` en ventana se queda en sus Hz fijos, medido).
        // Como mucho a sus Hz máximos: por encima sí cortaría la imagen.
        let vrr = self.vrr_activo();
        let (intervalo, flags) = if vrr {
            (0, DXGI_PRESENT_ALLOW_TEARING)
        } else if self.vsync {
            (1, DXGI_PRESENT(0))
        } else if self.tearing {
            (0, DXGI_PRESENT_ALLOW_TEARING)
        } else {
            (0, DXGI_PRESENT(0))
        };
        if vrr
            && let (Some(u), Some(hz)) = (self.ultimo, self.hz_max.filter(|h| *h > 0))
        {
            let minimo = std::time::Duration::from_secs_f64(1.0 / f64::from(hz));
            let pasado = u.elapsed();
            if pasado < minimo {
                std::thread::sleep(minimo - pasado);
            }
        }
        // SAFETY: cadena viva de esta ventana; ALLOW_TEARING solo con intervalo 0 y si la cadena
        // se creó con el permiso.
        let r = unsafe { self.cadena.Present(intervalo, flags).ok() };
        self.ultimo = Some(std::time::Instant::now());
        r
    }

    /// Extra: ¿se presenta con FreeSync (sin esperar el refresco)? Hace falta que la cadena se
    /// haya creado con permiso para cortar (lo da Windows 10 1607 o más nuevo).
    pub fn vrr_activo(&self) -> bool {
        self.vrr && self.tearing
    }

    /// Extra: lo de la capa dibujado dentro de la imagen (pantalla completa, ver
    /// `Capa::para_la_imagen`): BGRA premultiplicado de `w` × `h`, o `None` para quitarlo. En
    /// HDR10 no se ve (Direct2D no dibuja en R10G10B10A2).
    pub fn poner_encima(&mut self, e: Option<(&[u8], u32, u32)>) -> Result<()> {
        self.textos.encima = None;
        let Some((pixeles, w, h)) = e else {
            return Ok(());
        };
        if w == 0 || h == 0 || pixeles.len() < w as usize * h as usize * 4 {
            return Ok(());
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: ManuallyDrop::new(None),
        };
        // SAFETY: `pixeles` mide al menos w × h × 4 (comprobado); Direct2D los copia al crear el
        // mapa de bits.
        let mapa = unsafe {
            self.textos.ctx.CreateBitmap(
                D2D_SIZE_U {
                    width: w,
                    height: h,
                },
                Some(pixeles.as_ptr().cast()),
                w * 4,
                &props,
            )?
        };
        self.textos.encima = Some(mapa);
        Ok(())
    }

    /// ¿Hay algo dibujado dentro de la imagen? (ver [`Pantalla::poner_encima`]).
    pub fn hay_encima(&self) -> bool {
        self.textos.encima.is_some()
    }

    fn dibujar_encima(&self) -> Result<()> {
        let (Some(obj), Some(mapa)) = (&self.textos.objetivo, &self.textos.encima) else {
            return Ok(());
        };
        let destino = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: self.tam.0 as f32,
            bottom: self.tam.1 as f32,
        };
        let t = &self.textos;
        // SAFETY: el objetivo es el búfer de atrás actual; BeginDraw/EndDraw emparejados.
        unsafe {
            t.ctx.SetTarget(obj);
            t.ctx.BeginDraw();
            t.ctx.DrawBitmap(
                mapa,
                Some(&destino),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
            let r = t.ctx.EndDraw(None, None);
            t.ctx.SetTarget(None::<&ID2D1Image>);
            r
        }
    }

    fn dibujar_espera(&self, texto: &str) -> Result<()> {
        let Some(obj) = &self.textos.objetivo else {
            return Ok(());
        };
        let t = &self.textos;
        let texto: Vec<u16> = texto.encode_utf16().collect();
        let todo = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: self.tam.0 as f32,
            bottom: self.tam.1 as f32,
        };
        // SAFETY: el objetivo es el búfer de atrás actual; BeginDraw/EndDraw emparejados.
        unsafe {
            t.ctx.SetTarget(obj);
            t.ctx.BeginDraw();
            t.ctx.Clear(Some(&color(0.04, 0.05, 0.07, 1.0)));
            t.ctx.DrawText(
                &texto,
                &t.grande,
                &todo,
                &t.blanco,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            let r = t.ctx.EndDraw(None, None);
            t.ctx.SetTarget(None::<&ID2D1Image>);
            r
        }
    }

    fn dibujar_aviso(&self, a: &Aviso) -> Result<()> {
        let Some(obj) = &self.textos.objetivo else {
            return Ok(());
        };
        let (w, h) = (self.tam.0 as f32, self.tam.1 as f32);
        let ancho = (w * 0.86).min(1200.0);
        let alto = if a.centrado { 190.0 } else { 64.0 };
        let x = (w - ancho) / 2.0;
        let y = if a.centrado {
            (h - alto) / 2.0
        } else {
            h - alto - 40.0
        };
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + ancho,
            bottom: y + alto,
        };
        let t = &self.textos;
        let texto: Vec<u16> = a.texto.encode_utf16().collect();
        // SAFETY: el objetivo es el búfer de atrás actual; BeginDraw/EndDraw emparejados.
        unsafe {
            t.ctx.SetTarget(obj);
            t.ctx.BeginDraw();
            t.ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: 14.0,
                    radiusY: 14.0,
                },
                &t.fondo,
            );
            let interior = D2D_RECT_F {
                left: rect.left + 24.0,
                right: rect.right - 24.0,
                ..rect
            };
            t.ctx.DrawText(
                &texto,
                if a.centrado { &t.grande } else { &t.chico },
                &interior,
                &t.blanco,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            let r = t.ctx.EndDraw(None, None);
            t.ctx.SetTarget(None::<&ID2D1Image>);
            r
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formato::{Matriz, Rango, yuv_a_rgb};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_USAGE_STAGING,
    };

    /// Lo de la capa dentro de la imagen (pantalla completa): el mapa se crea con los píxeles del
    /// lienzo y se dibuja sobre el búfer de atrás. Ventana oculta y sin presentar: nada en pantalla.
    #[test]
    fn encima_se_crea_y_se_dibuja() {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};
        // SAFETY: ventana oculta propia (sin WS_VISIBLE), destruida al final.
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("prueba pantalla"),
                WS_POPUP,
                0,
                0,
                320,
                180,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let mut p = Pantalla::nueva(hwnd).unwrap();
        assert!(!p.hay_encima());
        let (w, h) = (p.tam.0, p.tam.1);
        assert!(w > 0 && h > 0);
        // Gris medio a media opacidad (premultiplicado).
        let px = vec![64u8; (w * h * 4) as usize];
        p.poner_encima(Some((&px, w, h))).unwrap();
        assert!(p.hay_encima());
        p.dibujar_encima().unwrap();
        // Corto (de otra medida) no se usa; `None` lo quita.
        p.poner_encima(Some((&px[..16], w, h))).unwrap();
        assert!(!p.hay_encima());
        p.poner_encima(Some((&px, w, h))).unwrap();
        p.poner_encima(None).unwrap();
        assert!(!p.hay_encima());
        drop(p);
        // SAFETY: ventana propia.
        let _ = unsafe { DestroyWindow(hwnd) };
    }

    /// Dibuja lo subido a `gpu` en una textura `ancho`×`alto` y devuelve cada píxel (RGB 0..1).
    fn dibujar_y_leer(gpu: &Gpu, ancho: u32, alto: u32) -> Vec<[f32; 3]> {
        // Extra: la del fotograma subido (con 10 bits o HDR cambia).
        let mat = gpu.matriz(Matriz::Bt709, Rango::Limitado);
        // SAFETY: recursos de prueba del mismo dispositivo; lectura dentro del mapeo.
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: ancho,
                Height: alto,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut objetivo = None;
            gpu.disp
                .CreateTexture2D(&desc, None, Some(&mut objetivo))
                .unwrap();
            let objetivo = objetivo.unwrap();
            let mut rtv = None;
            gpu.disp
                .CreateRenderTargetView(&objetivo, None, Some(&mut rtv))
                .unwrap();
            gpu.dibujar(&rtv.unwrap(), (ancho, alto), mat);
            let copia_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..desc
            };
            let mut copia = None;
            gpu.disp
                .CreateTexture2D(&copia_desc, None, Some(&mut copia))
                .unwrap();
            let copia = copia.unwrap();
            gpu.ctx.CopyResource(&copia, &objetivo);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            gpu.ctx
                .Map(&copia, 0, D3D11_MAP_READ, 0, Some(&mut m))
                .unwrap();
            let mut px = Vec::new();
            for y in 0..alto as usize {
                for x in 0..ancho as usize {
                    let p = m.pData.cast::<u8>().add(y * m.RowPitch as usize + x * 4);
                    let bgra = std::slice::from_raw_parts(p, 4);
                    px.push([bgra[2], bgra[1], bgra[0]].map(|c| f32::from(c) / 255.0));
                }
            }
            gpu.ctx.Unmap(&copia, 0);
            px
        }
    }

    /// Extra: HDR de la capturadora: P010 y Y210 con PQ y HLG, adaptados a SDR o tal cual en
    /// HDR10, como las cuentas de referencia de `hdr.rs`.
    #[test]
    fn hdr_de_la_capturadora() {
        use crate::formato::{self as fmt, Matriz, Rango};
        use crate::hdr::{self, Curva, Pedido};
        let mut gpu = Gpu::nueva().expect("D3D11");
        // Cuatro grises (de a dos columnas), con la croma neutra.
        let niveles = [0.3f32, 0.5, 0.65, 0.75];
        let (w, h) = (8u32, 2u32);
        let p010 = |senal: Option<Curva>| {
            let mut datos = Vec::new();
            for _ in 0..h {
                for x in 0..w {
                    let y = hdr::a_p010([niveles[x as usize / 2]; 3]).0;
                    datos.extend_from_slice(&y.to_le_bytes());
                }
            }
            for _ in 0..(h / 2) * (w / 2) * 2 {
                datos.extend_from_slice(&(512u16 << 6).to_le_bytes());
            }
            Fotograma {
                datos,
                sub: Sub::P010,
                ancho: w,
                alto: h,
                senal,
                ..Fotograma::vacio()
            }
        };
        let esperado = |curva: Curva, salida_hdr: bool| -> Vec<[f32; 3]> {
            let mat = fmt::yuv_a_rgb_para(Matriz::Bt709, Rango::Limitado, Sub::P010, curva);
            (0..h)
                .flat_map(|_| {
                    (0..w).map(move |x| {
                        let (y, cb, cr) = hdr::a_p010([niveles[x as usize / 2]; 3]);
                        let c = fmt::convertir16(&mat, y, cb, cr);
                        if salida_hdr {
                            hdr::a_hdr10(c, curva)
                        } else {
                            hdr::a_sdr(c, curva)
                        }
                    })
                })
                .collect()
        };
        let comparar = |obtenido: &[[f32; 3]], esperado: &[[f32; 3]], que: &str| {
            assert_eq!(obtenido.len(), esperado.len());
            for (i, (o, e)) in obtenido.iter().zip(esperado).enumerate() {
                for c in 0..3 {
                    assert!((o[c] - e[c]).abs() < 0.015, "{que}, píxel {i}: {o:?} vs {e:?}");
                }
            }
        };
        // Lo dice la capturadora (Automático): PQ adaptado a SDR.
        gpu.subir(&p010(Some(Curva::Pq))).unwrap();
        assert_eq!(gpu.curva(), Curva::Pq);
        let sdr = dibujar_y_leer(&gpu, w, h);
        comparar(&sdr, &esperado(Curva::Pq, false), "PQ → SDR");
        assert!(sdr[0][0] < sdr[7][0], "más brillo, más claro: {sdr:?}");
        assert!(!gpu.dibujo_hdr());
        // Con la swapchain en HDR10, PQ tal cual (y el dibujo cuenta como HDR).
        gpu.salida_hdr.set(true);
        comparar(&dibujar_y_leer(&gpu, w, h), &esperado(Curva::Pq, true), "PQ → HDR10");
        assert!(gpu.dibujo_hdr());
        // HLG forzado: a PQ en HDR10 y adaptado en SDR.
        gpu.hdr_pedido = Pedido::Hlg;
        gpu.subir(&p010(None)).unwrap();
        assert_eq!(gpu.curva(), Curva::Hlg);
        comparar(&dibujar_y_leer(&gpu, w, h), &esperado(Curva::Hlg, true), "HLG → HDR10");
        gpu.salida_hdr.set(false);
        comparar(&dibujar_y_leer(&gpu, w, h), &esperado(Curva::Hlg, false), "HLG → SDR");
        // Sin nada que diga HDR (Automático): 10 bits en SDR.
        gpu.hdr_pedido = Pedido::Auto;
        gpu.subir(&p010(None)).unwrap();
        assert_eq!(gpu.curva(), Curva::Sdr);
        comparar(&dibujar_y_leer(&gpu, w, h), &esperado(Curva::Sdr, false), "P010 en SDR");
        // Y210 (4:2:2 de 10 bits) con PQ, igual que P010.
        let mut datos = Vec::new();
        for _ in 0..h {
            for par in 0..w / 2 {
                let (y, cb, cr) = hdr::a_p010([niveles[par as usize]; 3]);
                for v in [y, cb, y, cr] {
                    datos.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        gpu.subir(&Fotograma {
            datos,
            sub: Sub::Y210,
            ancho: w,
            alto: h,
            senal: Some(Curva::Pq),
            ..Fotograma::vacio()
        })
        .unwrap();
        comparar(&dibujar_y_leer(&gpu, w, h), &esperado(Curva::Pq, false), "Y210 PQ → SDR");
        // Ampliado (pasa por las intermedias de 10 bits): el centro de cada gris, igual.
        let grande = dibujar_y_leer(&gpu, w * 4, h * 4);
        let e = esperado(Curva::Pq, false);
        for (i, x) in [3usize, 11, 19, 27].into_iter().enumerate() {
            let o = grande[(h as usize * 2) * (w as usize * 4) + x];
            assert!((o[0] - e[i * 2][0]).abs() < 0.03, "ampliado {x}: {o:?} vs {:?}", e[i * 2]);
        }
    }

    /// CAS de AMD: afila los bordes y deja igual las zonas lisas.
    #[test]
    fn nitidez_cas_marca_bordes_y_respeta_lo_liso() {
        let mut gpu = Gpu::nueva().expect("D3D11");
        // 8×4: mitad izquierda gris oscuro, mitad derecha gris claro.
        let mut datos = Vec::new();
        for _ in 0..4 {
            for par in 0..4 {
                let y = if par < 2 { 100 } else { 160 };
                datos.extend_from_slice(&[y, 128, y, 128]);
            }
        }
        let f = Fotograma {
            datos,
            sub: Sub::Yuy2,
            ancho: 8,
            alto: 4,
            ..Fotograma::vacio()
        };
        gpu.subir(&f).unwrap();
        let normal = dibujar_y_leer(&gpu, 8, 4);
        gpu.nitidez = Some(1.0);
        let nitida = dibujar_y_leer(&gpu, 8, 4);
        gpu.nitidez = Some(0.0);
        let suave = dibujar_y_leer(&gpu, 8, 4);
        let g = |v: &[[f32; 3]], x: usize, y: usize| v[y * 8 + x][1];
        for y in 0..4 {
            for x in [0, 1, 6, 7] {
                assert!(
                    (g(&normal, x, y) - g(&nitida, x, y)).abs() < 0.01,
                    "liso ({x},{y})"
                );
            }
            assert!(g(&nitida, 3, y) < g(&normal, 3, y) - 0.03, "borde oscuro");
            assert!(g(&nitida, 4, y) > g(&normal, 4, y) + 0.03, "borde claro");
            // Intensidad más baja: afila menos.
            assert!(g(&suave, 3, y) < g(&normal, 3, y) && g(&suave, 3, y) > g(&nitida, 3, y));
        }
    }

    /// Dibuja un fotograma YUY2 conocido en una textura y compara cada píxel con la conversión
    /// de referencia en Rust: valida shader, empaquetado YUY2 y matriz de color.
    #[test]
    fn shader_yuy2_convierte_como_la_referencia() {
        let mut gpu = Gpu::nueva().expect("D3D11");
        // 4×2 píxeles: rojo, verde (pares) y blanco/negro con Y distinta en cada mitad del par.
        let pares: [[u8; 4]; 4] = [
            [63, 102, 63, 240],
            [173, 42, 173, 26],
            [235, 128, 16, 128],
            [126, 128, 200, 128],
        ];
        let datos: Vec<u8> = pares.iter().flatten().copied().collect();
        let f = Fotograma {
            datos,
            sub: Sub::Yuy2,
            ancho: 4,
            alto: 2,
            ..Fotograma::vacio()
        };
        gpu.subir(&f).unwrap();
        let mat = yuv_a_rgb(Matriz::Bt709, Rango::Limitado);
        // SAFETY: recursos de prueba del mismo dispositivo; lectura dentro del mapeo.
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: 4,
                Height: 2,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut objetivo = None;
            gpu.disp
                .CreateTexture2D(&desc, None, Some(&mut objetivo))
                .unwrap();
            let objetivo = objetivo.unwrap();
            let mut rtv = None;
            gpu.disp
                .CreateRenderTargetView(&objetivo, None, Some(&mut rtv))
                .unwrap();
            gpu.dibujar(&rtv.unwrap(), (4, 2), mat);
            let copia_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..desc
            };
            let mut copia = None;
            gpu.disp
                .CreateTexture2D(&copia_desc, None, Some(&mut copia))
                .unwrap();
            let copia = copia.unwrap();
            gpu.ctx.CopyResource(&copia, &objetivo);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            gpu.ctx
                .Map(&copia, 0, D3D11_MAP_READ, 0, Some(&mut m))
                .unwrap();
            for y in 0..2usize {
                for x in 0..4usize {
                    let p = m.pData.cast::<u8>().add(y * m.RowPitch as usize + x * 4);
                    let bgra = std::slice::from_raw_parts(p, 4);
                    let par = pares[x / 2 + y * 2];
                    let yv = if x % 2 == 0 { par[0] } else { par[2] };
                    // Las columnas impares llevan la media del croma de su par y del siguiente
                    // (el último par de la fila se repite a sí mismo).
                    let sig = pares[(x / 2 + 1).min(1) + y * 2];
                    let (cb, cr) = if x % 2 == 0 {
                        (f32::from(par[1]), f32::from(par[3]))
                    } else {
                        (
                            (f32::from(par[1]) + f32::from(sig[1])) / 2.0,
                            (f32::from(par[3]) + f32::from(sig[3])) / 2.0,
                        )
                    };
                    let v = [f32::from(yv) / 255.0, cb / 255.0, cr / 255.0, 1.0];
                    let esperado = mat.map(|f| {
                        (f[0] * v[0] + f[1] * v[1] + f[2] * v[2] + f[3] * v[3]).clamp(0.0, 1.0)
                    });
                    let obtenido = [bgra[2], bgra[1], bgra[0]].map(|c| f32::from(c) / 255.0);
                    for (o, e) in obtenido.iter().zip(esperado) {
                        assert!(
                            (o - e).abs() < 0.01,
                            "píxel ({x},{y}): {obtenido:?} vs {esperado:?}"
                        );
                    }
                }
            }
            gpu.ctx.Unmap(&copia, 0);
        }
    }

    /// Fotograma YUY2 8×4: mitad izquierda gris oscuro, mitad derecha gris claro.
    fn mitades() -> Fotograma {
        let mut datos = Vec::new();
        for _ in 0..4 {
            for par in 0..4 {
                let y = if par < 2 { 100 } else { 160 };
                datos.extend_from_slice(&[y, 128, y, 128]);
            }
        }
        Fotograma {
            datos,
            sub: Sub::Yuy2,
            ancho: 8,
            alto: 4,
            ..Fotograma::vacio()
        }
    }

    /// Extra: un YUY2 de `lado`×`lado` con un color por píxel.
    fn yuy2(lado: u32, f: impl Fn(u32, u32) -> (u8, u8, u8)) -> Fotograma {
        let mut datos = Vec::new();
        for y in 0..lado {
            for x in (0..lado).step_by(2) {
                let (y0, u, v) = f(x, y);
                let (y1, _, _) = f(x + 1, y);
                datos.extend_from_slice(&[y0, u, y1, v]);
            }
        }
        Fotograma {
            datos,
            sub: Sub::Yuy2,
            ancho: lado,
            alto: lado,
            ..Fotograma::vacio()
        }
    }

    /// Extra: saturación, temperatura, LUT .cube y FXAA en el visor.
    #[test]
    fn color_y_fxaa_en_el_visor() {
        let mut gpu = Gpu::nueva().expect("D3D11");
        let k709 = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        gpu.subir(&yuy2(16, |_, _| (90, 100, 200))).unwrap();
        let original = dibujar_y_leer(&gpu, 16, 16)[8 * 16 + 8];
        assert!(original[0] > original[2] + 0.2, "rojizo: {original:?}");
        // Saturación 0: gris con la misma luma.
        gpu.ajuste = Ajuste::default().con_color(0.0, 0.0, 1.0, false);
        let gris = dibujar_y_leer(&gpu, 16, 16)[8 * 16 + 8];
        assert!((gris[0] - gris[1]).abs() < 0.01 && (gris[1] - gris[2]).abs() < 0.01, "{gris:?}");
        assert!((k709(gris) - k709(original)).abs() < 0.01);
        // Temperatura: más rojo que azul, con la misma luma.
        gpu.subir(&yuy2(16, |_, _| (126, 128, 128))).unwrap();
        gpu.ajuste = Ajuste::default().con_color(1.0, 1.0, 1.0, false);
        let calido = dibujar_y_leer(&gpu, 16, 16)[8 * 16 + 8];
        assert!(calido[0] > calido[2] + 0.08, "cálido: {calido:?}");
        assert!((k709(calido) - 0.5).abs() < 0.01, "{calido:?}");
        // LUT que invierte, leída de un .cube.
        let ruta = std::env::temp_dir().join(format!("axolot-lut-{}.cube", std::process::id()));
        let mut cube = String::from("LUT_3D_SIZE 9
");
        for c in chiaki_media::lut::Cubo::identidad(9).datos {
            cube += &format!("{} {} {}
", 1.0 - c[0], 1.0 - c[1], 1.0 - c[2]);
        }
        std::fs::write(&ruta, cube).unwrap();
        gpu.subir(&yuy2(16, |_, _| (90, 100, 200))).unwrap();
        gpu.ajuste = Ajuste::default();
        gpu.poner_lut(&ruta.to_string_lossy());
        let invertido = dibujar_y_leer(&gpu, 16, 16)[8 * 16 + 8];
        let _ = std::fs::remove_file(&ruta);
        for c in 0..3 {
            assert!((invertido[c] - (1.0 - original[c])).abs() < 0.02, "{invertido:?}");
        }
        gpu.poner_lut("");
        // FXAA: una escalera a 45° gana grises en el borde; con escalado entero, no.
        gpu.subir(&yuy2(32, |x, y| (if x > y { 235 } else { 16 }, 128, 128))).unwrap();
        let grises = |px: &[[f32; 3]]| px.iter().filter(|c| c[1] > 0.12 && c[1] < 0.88).count();
        let sin = grises(&dibujar_y_leer(&gpu, 32, 32));
        gpu.ajuste = Ajuste::default().con_color(1.0, 0.0, 1.0, true);
        let con = grises(&dibujar_y_leer(&gpu, 32, 32));
        gpu.entero = true;
        let entero = grises(&dibujar_y_leer(&gpu, 32, 32));
        assert!(con > sin + 16, "grises: {sin} sin FXAA, {con} con FXAA");
        assert_eq!(entero, sin, "con escalado entero no se suaviza");
    }

    /// Pasar por la imagen RGB (lo que hace la fluidez) da lo mismo que dibujar directo.
    #[test]
    fn por_rgb_da_lo_mismo_que_directo() {
        let mut gpu = Gpu::nueva().expect("D3D11");
        gpu.subir(&mitades()).unwrap();
        gpu.nitidez = Some(0.5);
        let directo = dibujar_y_leer(&gpu, 8, 4);
        let mat = yuv_a_rgb(Matriz::Bt709, Rango::Limitado);
        let (_, vista) = gpu.a_rgb(mat).expect("imagen RGB");
        gpu.fuente_rgb = Some(vista);
        let por_rgb = dibujar_y_leer(&gpu, 8, 4);
        for (a, b) in directo.iter().zip(&por_rgb) {
            for c in 0..3 {
                assert!((a[c] - b[c]).abs() <= 1.5 / 255.0, "{a:?} vs {b:?}");
            }
        }
    }

    /// En una ventana más grande que el video se escala suave (bilineal), no por bloques.
    #[test]
    fn escala_suave_al_ampliar() {
        let mut gpu = Gpu::nueva().expect("D3D11");
        gpu.subir(&mitades()).unwrap();
        let grande = dibujar_y_leer(&gpu, 16, 8);
        let mut niveles: Vec<u8> = grande
            .iter()
            .map(|p| (p[1] * 255.0).round() as u8)
            .collect();
        niveles.sort_unstable();
        niveles.dedup();
        assert!(niveles.len() > 2, "solo {niveles:?}: se escaló por bloques");
    }

    /// Extra: the user's .slangp preset runs through librashader (here a one-pass preset of our
    /// own that inverts the colors); a broken one gives an error without the path and the
    /// picture stays as usual.
    #[test]
    fn preset_slang_del_usuario() {
        use crate::retro::{Filtro, Retro};
        let dir = std::env::temp_dir().join(format!("axolot-slang-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("invertir.slang"),
            "#version 450
layout(push_constant) uniform Push { vec4 SourceSize; vec4 OutputSize; uint FrameCount; } params;
layout(std140, set = 0, binding = 0) uniform UBO { mat4 MVP; } global;
#pragma stage vertex
layout(location = 0) in vec4 Position;
layout(location = 1) in vec2 TexCoord;
layout(location = 0) out vec2 vTexCoord;
void main() { gl_Position = global.MVP * Position; vTexCoord = TexCoord; }
#pragma stage fragment
layout(location = 0) in vec2 vTexCoord;
layout(location = 0) out vec4 FragColor;
layout(set = 0, binding = 2) uniform sampler2D Source;
void main() { FragColor = vec4(1.0 - texture(Source, vTexCoord).rgb, 1.0); }
",
        )
        .unwrap();
        let preset = dir.join("invertir.slangp");
        std::fs::write(
            &preset,
            "shaders = 1\nshader0 = invertir.slang\nfilter_linear0 = false\nscale_type0 = viewport\n",
        )
        .unwrap();
        assert_eq!(crate::slang::revisar(&preset), Ok(1));
        let mut gpu = Gpu::nueva().expect("D3D11");
        gpu.subir(&yuy2(16, |_, _| (90, 100, 200))).unwrap();
        let original = dibujar_y_leer(&gpu, 32, 32)[16 * 32 + 16];
        gpu.retro = Retro {
            filtro: Filtro::Slang,
            ..Retro::default()
        };
        assert_eq!(gpu.poner_slang(&preset.to_string_lossy()), None);
        let invertido = dibujar_y_leer(&gpu, 32, 32)[16 * 32 + 16];
        for c in 0..3 {
            assert!((invertido[c] - (1.0 - original[c])).abs() < 0.02, "{invertido:?} vs {original:?}");
        }
        // A preset whose shader is missing: an error without the folder, and the usual picture.
        let roto = dir.join("roto.slangp");
        std::fs::write(&roto, "shaders = 1\nshader0 = no-existe.slang\n").unwrap();
        let error = gpu.poner_slang(&roto.to_string_lossy()).expect("an error");
        assert!(error.contains("no-existe.slang"), "{error}");
        let bajo = error.to_ascii_lowercase();
        assert!(!bajo.contains(&dir.to_string_lossy().to_ascii_lowercase()), "{error}");
        if let Ok(cuenta) = std::env::var("USERNAME") {
            assert!(!bajo.contains(&cuenta.to_ascii_lowercase()), "the account leaked: {error}");
        }
        let sin = dibujar_y_leer(&gpu, 32, 32)[16 * 32 + 16];
        for c in 0..3 {
            assert!((sin[c] - original[c]).abs() < 0.02, "{sin:?} vs {original:?}");
        }
        assert!(crate::slang::revisar(&dir.join("invertir.slang")).is_err(), "not a preset");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Extra: retro filters: scanlines darken between the game's lines (and the boost keeps the
    /// picture about as bright), the TV's curve leaves the corners black, the monitor's aperture
    /// grille tints neighboring columns, sharp pixels keep edges crisp and deinterlacing turns
    /// comb lines into an even picture.
    #[test]
    fn filtros_retro_en_el_visor() {
        use crate::retro::{Filtro, Retro};
        let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let media = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        let mut gpu = Gpu::nueva().expect("D3D11");
        // 16 lines of flat gray, 8 screen rows per line (automatic: a 16-line capture is the game).
        gpu.subir(&yuy2(16, |_, _| (160, 128, 128))).unwrap();
        let columna = |px: &[[f32; 3]]| px.chunks(128).map(|f| luma(f[64])).collect::<Vec<_>>();
        let liso = columna(&dibujar_y_leer(&gpu, 128, 128));
        let (mn, mx) = liso.iter().fold((1f32, 0f32), |(a, b), &v| (a.min(v), b.max(v)));
        assert!(mx - mn < 0.01, "flat without a filter: {mn}..{mx}");
        gpu.retro = Retro {
            filtro: Filtro::Lineas,
            ..Retro::default()
        };
        let lineas = columna(&dibujar_y_leer(&gpu, 128, 128));
        // Line k is centered between rows 8k + 3 and 8k + 4; rows 8k and 8k + 7 are its edges.
        for k in 0..16 {
            let (centro, borde) = (lineas[8 * k + 4], lineas[8 * k]);
            assert!(centro > borde + 0.1, "line {k}: center {centro}, edge {borde}");
        }
        let (antes, despues) = (media(&liso), media(&lineas));
        assert!((antes - despues).abs() < 0.1, "brightness {antes} → {despues}");
        // CRT TV: black corners from the curve, lit center.
        gpu.retro.filtro = Filtro::Crt;
        let tv = dibujar_y_leer(&gpu, 128, 128);
        assert!(luma(tv[0]) < 0.02 && luma(tv[128 * 128 - 1]) < 0.02, "corners {:?}", tv[0]);
        assert!(luma(tv[68 * 128 + 64]) > 0.3, "center {:?}", tv[68 * 128 + 64]);
        // CRT monitor: aperture grille columns red, green, blue (screen x = 63, 64, 65).
        gpu.retro.filtro = Filtro::Pvm;
        let pvm = dibujar_y_leer(&gpu, 128, 128);
        let fila = 68 * 128;
        let (r, g, b) = (pvm[fila + 63], pvm[fila + 64], pvm[fila + 65]);
        assert!(r[0] > r[1] + 0.05 && r[0] > r[2] + 0.05, "red column {r:?}");
        assert!(g[1] > g[0] + 0.05 && g[1] > g[2] + 0.05, "green column {g:?}");
        assert!(b[2] > b[0] + 0.05 && b[2] > b[1] + 0.05, "blue column {b:?}");
        // Sharp pixels: two halves drawn 5× bigger keep a crisp seam (smooth scaling ramps).
        gpu.subir(&mitades()).unwrap();
        let niveles = |px: &[[f32; 3]]| {
            let mut n: Vec<u8> = px[10 * 40..11 * 40]
                .iter()
                .map(|p| (p[1] * 255.0).round() as u8)
                .collect();
            n.sort_unstable();
            n.dedup();
            n.len()
        };
        gpu.retro = Retro::default();
        let suave = niveles(&dibujar_y_leer(&gpu, 40, 20));
        gpu.retro.filtro = Filtro::Nitido;
        let nitido = niveles(&dibujar_y_leer(&gpu, 40, 20));
        assert!(nitido <= 4 && suave > nitido, "levels: {nitido} sharp, {suave} smooth");
        // Deinterlacing: alternating white and black lines come out as an even gray.
        gpu.subir(&yuy2(16, |_, y| (if y % 2 == 0 { 235 } else { 16 }, 128, 128)))
            .unwrap();
        gpu.retro = Retro {
            desentrelazar: true,
            ..Retro::default()
        };
        let d = dibujar_y_leer(&gpu, 16, 16);
        for (i, p) in d.iter().enumerate().skip(16).take(16 * 14) {
            assert!((p[1] - 0.5).abs() < 0.03, "pixel {i}: {p:?}");
        }
        gpu.retro = Retro::default();
        let peine = dibujar_y_leer(&gpu, 16, 16);
        assert!((peine[16][1] - peine[32][1]).abs() > 0.9, "comb lines without it");
    }

    /// Un objetivo de dibujo `w`×`h` del formato pedido.
    fn objetivo(gpu: &Gpu, w: u32, h: u32, formato: DXGI_FORMAT) -> ID3D11RenderTargetView {
        // SAFETY: recursos de prueba del mismo dispositivo.
        unsafe {
            let mut t = None;
            gpu.disp
                .CreateTexture2D(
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
                        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                        CPUAccessFlags: 0,
                        MiscFlags: 0,
                    },
                    None,
                    Some(&mut t),
                )
                .unwrap();
            let mut rtv = None;
            gpu.disp
                .CreateRenderTargetView(&t.unwrap(), None, Some(&mut rtv))
                .unwrap();
            rtv.unwrap()
        }
    }

    /// Extra: el visor con RTX Video en una NVIDIA: 1080p de la capturadora dibujado a 4K con
    /// la superresolución, y luego en HDR10 (swapchain R10G10B10A2).
    /// `cargo test -p chiaki-captura rtx_video_en_el_visor -- --ignored --nocapture`
    #[test]
    #[ignore = "necesita una GeForce RTX con driver 545+"]
    fn rtx_video_en_el_visor() {
        use crate::rtx::Estado;
        let mut gpu = Gpu::nueva().expect("D3D11");
        let (w, h) = (1920u32, 1080u32);
        let mut datos = Vec::with_capacity((w * h * 2) as usize);
        for _ in 0..h {
            for x in 0..w / 2 {
                let y = if (x / 8) % 2 == 0 { 60 } else { 200 };
                datos.extend_from_slice(&[y, 128, y, 128]);
            }
        }
        gpu.subir(&Fotograma {
            datos,
            sub: Sub::Yuy2,
            ancho: w,
            alto: h,
            ..Fotograma::vacio()
        })
        .unwrap();
        let mat = yuv_a_rgb(Matriz::Bt709, Rango::Limitado);
        gpu.rtx.borrow_mut().vsr = true;
        let sdr = objetivo(&gpu, 3840, 2160, DXGI_FORMAT_B8G8R8A8_UNORM);
        gpu.dibujar(&sdr, (3840, 2160), mat);
        assert_eq!(
            gpu.rtx.borrow().estado(),
            Estado::Activa {
                vsr: true,
                hdr: false
            }
        );
        assert!(!gpu.dibujo_hdr());
        // HDR: la swapchain estaría en R10G10B10A2.
        gpu.rtx.borrow_mut().hdr = true;
        gpu.salida_hdr.set(true);
        let hdr = objetivo(
            &gpu,
            3840,
            2160,
            windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R10G10B10A2_UNORM,
        );
        gpu.dibujar(&hdr, (3840, 2160), mat);
        assert_eq!(
            gpu.rtx.borrow().estado(),
            Estado::Activa {
                vsr: true,
                hdr: true
            }
        );
        assert!(gpu.dibujo_hdr());
        // Ventana como el video y sin HDR: no hace falta (sigue el camino normal).
        gpu.salida_hdr.set(false);
        let igual = objetivo(&gpu, w, h, DXGI_FORMAT_B8G8R8A8_UNORM);
        gpu.dibujar(&igual, (w, h), mat);
        assert_eq!(gpu.rtx.borrow().estado(), Estado::EnEspera);
        assert!(!gpu.dibujo_hdr());
    }

    /// Extra: el visor con AMD FSR 4 en una Radeon RX 9000: 1080p de la capturadora dibujado a
    /// 4K por FSR (con el flujo óptico), con el mismo brillo medio que el escalado bilineal; a
    /// 1:1 no hace falta, y apagado vuelve al camino normal.
    /// `cargo test -p chiaki-captura fsr_en_el_visor -- --ignored --nocapture`
    #[test]
    #[ignore = "necesita una AMD Radeon RX 9000 con driver Adrenalin reciente"]
    fn fsr_en_el_visor() {
        use crate::escalado::Estado;
        let mut gpu = Gpu::nueva().expect("D3D11");
        let (w, h) = (1920u32, 1080u32);
        let cuadro = |desplazar: u32| {
            let mut datos = Vec::with_capacity((w * h * 2) as usize);
            for y in 0..h {
                for x in 0..w / 2 {
                    let l = |px: u32| (40 + ((px + desplazar) * 7 + y * 3) % 180) as u8;
                    datos.extend_from_slice(&[l(2 * x), 128, l(2 * x + 1), 128]);
                }
            }
            Fotograma {
                datos,
                sub: Sub::Yuy2,
                ancho: w,
                alto: h,
                ..Fotograma::vacio()
            }
        };
        let media = |v: &[[f32; 3]]| v.iter().map(|p| p[0] + p[1] + p[2]).sum::<f32>() / v.len() as f32;
        gpu.subir(&cuadro(0)).unwrap();
        let bilineal = media(&dibujar_y_leer(&gpu, 3840, 2160));
        gpu.fsr.borrow_mut().pedido = true;
        for i in 0..4 {
            gpu.subir(&cuadro(i * 4)).unwrap();
            let con_fsr = media(&dibujar_y_leer(&gpu, 3840, 2160));
            let estado = gpu.fsr.borrow().estado();
            println!(
                "FSR {:?} {estado:?}: media {con_fsr:.3} (bilineal {bilineal:.3})",
                gpu.fsr.borrow().version()
            );
            assert_eq!(estado, Estado::Activo);
            assert!(con_fsr > 0.1, "salió negra");
            assert!((con_fsr - bilineal).abs() < 0.1, "{con_fsr} contra {bilineal}");
        }
        // Otro dibujo del mismo cuadro (un aviso, el menú): no vuelve a pasar por FSR.
        let otra = media(&dibujar_y_leer(&gpu, 3840, 2160));
        assert!((otra - bilineal).abs() < 0.1);
        // Ventana como el video: no hace falta.
        dibujar_y_leer(&gpu, w, h);
        assert_eq!(gpu.fsr.borrow().estado(), Estado::EnEspera);
        // Apagado: camino normal y suelta FSR.
        gpu.fsr.borrow_mut().pedido = false;
        let apagado = media(&dibujar_y_leer(&gpu, 3840, 2160));
        assert_eq!(gpu.fsr.borrow().estado(), Estado::Apagado);
        assert!((apagado - bilineal).abs() < 0.1);
    }
}
