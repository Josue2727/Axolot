// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: shader nuevo de Axolot (código propio, no viene de ningún SDK).
//
// Flujo óptico para FSR sobre video: para cada píxel del cuadro actual, dónde estaba en el
// cuadro anterior (en píxeles: anterior = actual + v), que es lo que FSR llama vector de
// movimiento.
//
// 1. cs_luma: luma del cuadro RGB (nivel 0, tamaño completo).
// 2. cs_reducir: pirámide de luma (cada nivel, la mitad; promedio 2×2).
// 3. cs_bloques: búsqueda por bloques de 8×8 del nivel más grueso al más fino. Cada grupo es un
//    bloque y cada hilo prueba un candidato: la predicción del nivel de arriba (×2) más un
//    desplazamiento de ±radio, el vector cero y los de los 4 vecinos de arriba. Gana la menor
//    suma de diferencias (SAD) más un pequeño castigo por alejarse de la predicción (campo más
//    suave) y por no ser cero (lo quieto, como el HUD, queda quieto). En el nivel fino se
//    afina a subpíxel con una parábola en x y en y.
// 4. cs_pixeles: vector por píxel: entre el interpolado de los 4 bloques más cercanos y cada uno
//    de ellos, el que mejor explica un vecindario 3×3 (los bordes de los objetos no se mezclan).
//
// Cada etapa se compila aparte (macro ETAPA_*): así sus registros no se pisan.

cbuffer C : register(b0) {
    uint2 tam;          // tamaño del nivel (píxeles)
    uint2 bloques;      // bloques del nivel
    uint2 tam_padre;    // bloques del nivel de arriba (cs_bloques) o tamaño del nivel fino (cs_reducir)
    int radio;          // búsqueda alrededor de la predicción
    uint hay_padre;     // 1 si hay un nivel más grueso
    uint subpixel;      // 1 en el nivel fino
    float lambda;       // castigo por píxel de distancia a la predicción
    float sesgo_cero;   // castigo por no ser el vector cero
    float margen;       // ventaja que necesita un bloque para ganarle al interpolado
};

// --- 1. Luma -------------------------------------------------------------------------------------

#ifdef ETAPA_LUMA
Texture2D<float4> color : register(t0);
RWTexture2D<float> luma : register(u0);

[numthreads(8, 8, 1)]
void cs_luma(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= tam)) return;
    float3 c = color.Load(int3(id.xy, 0)).rgb;
    luma[id.xy] = dot(c, float3(0.2126, 0.7152, 0.0722));
}
#endif

// --- 2. Pirámide ---------------------------------------------------------------------------------

#ifdef ETAPA_REDUCIR
Texture2D<float> fino : register(t0);
RWTexture2D<float> grueso : register(u0);

[numthreads(8, 8, 1)]
void cs_reducir(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= tam)) return;
    int2 p = int2(id.xy) * 2;
    int2 m = int2(tam_padre) - 1;
    float s = fino.Load(int3(min(p, m), 0))
            + fino.Load(int3(min(p + int2(1, 0), m), 0))
            + fino.Load(int3(min(p + int2(0, 1), m), 0))
            + fino.Load(int3(min(p + int2(1, 1), m), 0));
    grueso[id.xy] = 0.25 * s;
}
#endif

// --- 3. Bloques ----------------------------------------------------------------------------------

#ifdef ETAPA_BLOQUES
Texture2D<float> actual : register(t0);
Texture2D<float> anterior : register(t1);
Texture2D<float2> padre : register(t2);
RWTexture2D<float2> vectores : register(u0);

groupshared float bloque[64];
groupshared float coste[64];
groupshared float2 cand[64];
groupshared float suma[5 * 64];

float2 del_padre(int2 b) {
    return padre.Load(int3(clamp(b, int2(0, 0), int2(tam_padre) - 1), 0)) * 2.0;
}

// SAD media del bloque de `origen` contra el anterior desplazado `o` píxeles enteros.
float sad(int2 origen, int2 o) {
    int2 m = int2(tam) - 1;
    float s = 0;
    [loop] for (int i = 0; i < 64; i++) {
        int2 q = clamp(origen + int2(i & 7, i >> 3) + o, int2(0, 0), m);
        s += abs(bloque[i] - anterior.Load(int3(q, 0)));
    }
    return s * (1.0 / 64.0);
}

// El anterior en `p` (píxeles, con decimales), bilineal a mano: esta etapa no tiene muestreador.
float anterior_en(float2 p) {
    int2 m = int2(tam) - 1;
    float2 f = floor(p - 0.5);
    float2 w = p - 0.5 - f;
    int2 i = int2(f);
    float a = anterior.Load(int3(clamp(i, int2(0, 0), m), 0));
    float b = anterior.Load(int3(clamp(i + int2(1, 0), int2(0, 0), m), 0));
    float c = anterior.Load(int3(clamp(i + int2(0, 1), int2(0, 0), m), 0));
    float d = anterior.Load(int3(clamp(i + int2(1, 1), int2(0, 0), m), 0));
    return lerp(lerp(a, b, w.x), lerp(c, d, w.x), w.y);
}

[numthreads(64, 1, 1)]
void cs_bloques(uint3 g : SV_GroupID, uint t : SV_GroupIndex) {
    int2 b = int2(g.xy);
    int2 origen = b * 8;
    int2 m = int2(tam) - 1;
    bloque[t] = actual.Load(int3(clamp(origen + int2(t & 7, t >> 3), int2(0, 0), m), 0));

    // El bloque del nivel de arriba que contiene el centro de este (sus bloques miden 16 de
    // estos píxeles).
    int2 bp = (origen + 4) / 16;
    float2 base = hay_padre ? round(del_padre(bp)) : float2(0, 0);
    int lado = 2 * radio + 1;
    int n = lado * lado;
    int it = int(t);
    bool valido = true;
    float2 v = float2(0, 0);
    if (it < n) {
        v = base + float2(it % lado - radio, it / lado - radio);
    } else if (it == n) {
        v = float2(0, 0);
    } else if (hay_padre && it <= n + 4) {
        int k = it - n - 1;
        int2 d = k == 0 ? int2(-1, 0) : k == 1 ? int2(1, 0) : k == 2 ? int2(0, -1) : int2(0, 1);
        v = round(del_padre(bp + d));
    } else {
        valido = false;
    }
    GroupMemoryBarrierWithGroupSync();

    float c = 1e9;
    if (valido) {
        c = sad(origen, int2(v)) + lambda * length(v - base);
        if (any(v != 0)) c += sesgo_cero;
    }
    coste[t] = c;
    cand[t] = v;
    GroupMemoryBarrierWithGroupSync();
    [unroll] for (uint s = 32; s > 0; s >>= 1) {
        if (t < s && coste[t + s] < coste[t]) {
            coste[t] = coste[t + s];
            cand[t] = cand[t + s];
        }
        GroupMemoryBarrierWithGroupSync();
    }
    float2 mejor = cand[0];
    if (subpixel) {
        // Hilos 0–4: SAD en el mejor y sus 4 vecinos; parábola en cada eje.
        GroupMemoryBarrierWithGroupSync();
        if (t < 5) {
            int2 d = t == 0 ? int2(0, 0) : t == 1 ? int2(-1, 0) : t == 2 ? int2(1, 0) : t == 3 ? int2(0, -1) : int2(0, 1);
            coste[t] = sad(origen, int2(mejor) + d);
        }
        GroupMemoryBarrierWithGroupSync();
        if (t == 0) {
            float c0 = coste[0];
            float cx = coste[1] - 2.0 * c0 + coste[2];
            float cy = coste[3] - 2.0 * c0 + coste[4];
            float2 v = mejor;
            if (cx > 1e-5) v.x += clamp((coste[1] - coste[2]) / (2.0 * cx), -0.5, 0.5);
            if (cy > 1e-5) v.y += clamp((coste[3] - coste[4]) / (2.0 * cy), -0.5, 0.5);
            cand[0] = v;
        }
        GroupMemoryBarrierWithGroupSync();
        // La parábola sobre la SAD se sesga hacia los enteros (medido: 3,33 en vez de 3,5 px), y
        // FSR 3 lo muestra como un arrastre. Dos pasos de Lucas–Kanade (Gauss–Newton) desde ahí:
        // minimizan Σ (anterior(q + v) − actual(q))² sobre el bloque. Si el bloque es plano o
        // solo tiene bordes en una dirección (sistema mal condicionado), queda la parábola.
        float2 entero = mejor;
        float2 v = cand[0];
        float2 q = float2(origen + int2(t & 7, t >> 3)) + 0.5;
        [unroll] for (int k = 0; k < 2; k++) {
            float2 p = q + v;
            float gx = 0.5 * (anterior_en(p + float2(1, 0)) - anterior_en(p - float2(1, 0)));
            float gy = 0.5 * (anterior_en(p + float2(0, 1)) - anterior_en(p - float2(0, 1)));
            float r = anterior_en(p) - bloque[t];
            GroupMemoryBarrierWithGroupSync();
            suma[t] = gx * gx;
            suma[64 + t] = gx * gy;
            suma[128 + t] = gy * gy;
            suma[192 + t] = gx * r;
            suma[256 + t] = gy * r;
            GroupMemoryBarrierWithGroupSync();
            [unroll] for (uint s = 32; s > 0; s >>= 1) {
                if (t < s) {
                    [unroll] for (uint j = 0; j < 5; j++) suma[j * 64 + t] += suma[j * 64 + t + s];
                }
                GroupMemoryBarrierWithGroupSync();
            }
            float hxx = suma[0], hxy = suma[64], hyy = suma[128];
            float det = hxx * hyy - hxy * hxy;
            float traza = hxx + hyy;
            if (traza > 1e-4 && det > 0.02 * traza * traza) {
                float2 d = -float2(hyy * suma[192] - hxy * suma[256], hxx * suma[256] - hxy * suma[192]) / det;
                v += clamp(d, -0.5, 0.5);
            }
        }
        mejor = clamp(v, entero - 1.0, entero + 1.0);
    }
    if (t == 0) vectores[b] = mejor;
}
#endif

// --- 4. Por píxel --------------------------------------------------------------------------------

#ifdef ETAPA_PIXELES
Texture2D<float> l_actual : register(t0);
Texture2D<float> l_anterior : register(t1);
Texture2D<float2> v_bloques : register(t2);
RWTexture2D<float2> movimiento : register(u0);
SamplerState lineal : register(s0);

float coste_pixel(int2 p, float2 v) {
    int2 m = int2(tam) - 1;
    float2 inv = 1.0 / float2(tam);
    float s = 0;
    [unroll] for (int dy = -1; dy <= 1; dy++) {
        [unroll] for (int dx = -1; dx <= 1; dx++) {
            int2 q = clamp(p + int2(dx, dy), int2(0, 0), m);
            float2 uv = (float2(q) + 0.5 + v) * inv;
            s += abs(l_actual.Load(int3(q, 0)) - l_anterior.SampleLevel(lineal, uv, 0));
        }
    }
    return s;
}

[numthreads(8, 8, 1)]
void cs_pixeles(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= tam)) return;
    int2 p = int2(id.xy);
    int2 b = p / 8;
    int2 d = int2((p.x & 7) < 4 ? -1 : 1, (p.y & 7) < 4 ? -1 : 1);
    int2 mb = int2(bloques) - 1;
    float2 v0 = v_bloques.Load(int3(clamp(b, int2(0, 0), mb), 0));
    float2 v1 = v_bloques.Load(int3(clamp(b + int2(d.x, 0), int2(0, 0), mb), 0));
    float2 v2 = v_bloques.Load(int3(clamp(b + int2(0, d.y), int2(0, 0), mb), 0));
    float2 v3 = v_bloques.Load(int3(clamp(b + d, int2(0, 0), mb), 0));
    // Peso de los vecinos según la distancia al centro del bloque propio (3,5 dentro del bloque).
    float2 f = abs(float2(p & 7) - 3.5) / 8.0;
    float2 suave = lerp(lerp(v0, v1, f.x), lerp(v2, v3, f.x), f.y);
    float2 mejor = suave;
    float mc = coste_pixel(p, suave) - margen;
    float c;
    c = coste_pixel(p, v0); if (c < mc) { mc = c; mejor = v0; }
    c = coste_pixel(p, v1); if (c < mc) { mc = c; mejor = v1; }
    c = coste_pixel(p, v2); if (c < mc) { mc = c; mejor = v2; }
    c = coste_pixel(p, v3); if (c < mc) { mc = c; mejor = v3; }
    movimiento[p] = mejor;
}
#endif
