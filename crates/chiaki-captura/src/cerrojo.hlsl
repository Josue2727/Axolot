// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: shader propio de Axolot. «Candado del HUD» de la fluidez (ver cerrojo.rs).
//
// cs_quieto: una vez por par de reales (A → B). Cada píxel lleva cuánto hace que no cambia
//            (0 a 1): sube SUBE por par si ni él ni sus 8 vecinos cambiaron, y vuelve a 0 si no.
// cs_cerrar: en cada imagen generada (G). Donde hace rato que nada cambia y hay bordes marcados
//            (letras, iconos, marcadores), se deja el píxel real de B en vez del generado: la
//            interpolación deforma el HUD quieto cuando el fondo se mueve por detrás.

Texture2D<float4> A : register(t0);
Texture2D<float4> B : register(t1);
Texture2D<float4> G : register(t2);
Texture2D<float> Qleer : register(t3);
RWTexture2D<float> Q : register(u0);
RWTexture2D<unorm float4> Salida : register(u1);

cbuffer Constantes : register(b0) {
    uint2 tam;
    float fuerza;
    float reiniciar;
};

// Diferencia que todavía es «igual» (ruido de la capturadora: ±2 niveles de 255).
static const float QUIETO = 3.0 / 255.0;
// Lo que sube por par: ~13 pares (0,4 s a 30 fps) hasta estar «quieto del todo».
static const float SUBE = 0.075;

float luma(float3 c) { return dot(c, float3(0.299, 0.587, 0.114)); }

int2 dentro(int2 p) { return clamp(p, int2(0, 0), int2(tam) - 1); }

[numthreads(8, 8, 1)]
void cs_quieto(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= tam)) return;
    float d = 0;
    [unroll] for (int y = -1; y <= 1; y++) {
        [unroll] for (int x = -1; x <= 1; x++) {
            int3 p = int3(dentro(int2(id.xy) + int2(x, y)), 0);
            float3 e = abs(A.Load(p).rgb - B.Load(p).rgb);
            d = max(d, max(e.r, max(e.g, e.b)));
        }
    }
    float q = reiniciar > 0.5 ? 0.0 : Q[id.xy];
    Q[id.xy] = d <= QUIETO ? min(q + SUBE, 1.0) : 0.0;
}

[numthreads(8, 8, 1)]
void cs_cerrar(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= tam)) return;
    int3 c = int3(id.xy, 0);
    float4 g = G.Load(c);
    float4 b = B.Load(c);
    float w = 0;
    if (fuerza > 0) {
        float q = Qleer.Load(c);
        if (q > 0.5) {
            // Contraste de B alrededor: el HUD tiene bordes marcados; el cielo o una pared
            // lisa, no (ahí lo generado ya es igual al real).
            float lo = 1, hi = 0;
            [unroll] for (int y = -1; y <= 1; y++) {
                [unroll] for (int x = -1; x <= 1; x++) {
                    float l = luma(B.Load(int3(dentro(int2(id.xy) + int2(x, y)), 0)).rgb);
                    lo = min(lo, l);
                    hi = max(hi, l);
                }
            }
            w = fuerza * smoothstep(0.55, 0.95, q) * smoothstep(0.10, 0.22, hi - lo);
        }
    }
    Salida[id.xy] = float4(lerp(g.rgb, b.rgb, w), 1);
}
