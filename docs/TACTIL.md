# Pantallas táctiles

Axolot en una tablet, una laptop con pantalla táctil o un equipo portátil con Windows: la
interfaz se maneja con el dedo y, durante el juego, la pantalla hace de panel táctil del
DualSense y puede mostrar un control en pantalla. Este documento junta la investigación, las
decisiones y qué falta probar con un equipo táctil de verdad (en casa no hay ninguno: todo lo de
abajo se probó con toques simulados).

**Para quien usa mouse y teclado no cambia nada**: todo viene en «Automático» y solo reacciona a
toques. El mouse, el lápiz y el panel táctil de la laptop siguen por el camino de siempre.

## Qué hay

| Parte | Dónde | Qué hace |
|---|---|---|
| Toques de Windows | `vendor/gpui/src/platform/windows/events.rs` | `WM_POINTER*` con `PT_TOUCH` → `TouchEvent` (id, fase, posición, hora de la muestra). El lápiz y el mouse siguen yendo a `DefWindowProcW`, como antes. |
| Gestos | `vendor/gpui/src/gestures.rs`, `vendor/gpui/src/window.rs` | Tocar = clic (doble toque = doble clic); deslizar = desplazar con inercia, trabado en el eje dominante; mantener 600 ms y soltar = clic derecho; mantener y mover = arrastrar con el botón izquierdo. |
| Zonas que toman los dedos | `crates/chiaki-ui/src/tactil.rs` (`zona`) | Un área se queda con los toques que empiezan sobre ella (todos los dedos, con sus movimientos). Los botones dibujados encima conservan los suyos. Lo usan los deslizadores, el panel táctil del juego y el control en pantalla. |
| Interfaz táctil | `crates/chiaki-ui/src/tactil.rs`, `components/*` | Botones, selectores, campos y filas de la barra lateral de 48 px de alto (en vez de 38–40), interruptores de 60×36, deslizadores con pista de 48 y botón de 24 que se arrastran directo con el dedo. |
| Teclado en pantalla | `vendor/gpui/src/platform/windows/window.rs`, `components/text_field.rs` | Al tocar un campo de texto (IP, PIN, búsquedas, nombre) se pide el teclado táctil de Windows; se esconde cuando el campo pierde el foco. |
| Panel táctil en el juego | `crates/chiaki-ui/src/pages/stream/pantalla.rs` | La imagen es el panel táctil del DualSense, hasta dos dedos. «Directo» o «Trackpad». Tocar = clic del panel; tocar dos veces y dejar el dedo = clic sostenido. |
| Control en pantalla | `crates/chiaki-ui/src/pages/stream/pantalla.rs` | Cruceta, palancas, △○✕□ (Y B A X con Xbox), L1/L2/R1/R2, Create, Options, PS y clic del panel, semitransparentes y con varios dedos a la vez. Tocar dos veces una palanca y dejar el dedo = L3/R3. «Editar» las mueve y cambia su tamaño; se guarda como perfil. |
| Ajustes | Ajustes › Control › **Pantalla táctil** (`pages/settings/controls.rs`, `chiaki-settings/src/tactil_ajustes.rs`) | Interfaz táctil (automático, siempre o nunca), pantalla táctil al jugar (directo, trackpad o nada), control en pantalla (automático, siempre o nunca), su opacidad y su disposición (de fábrica o un perfil guardado, que se puede borrar). |
| Envío a la consola | `crates/chiaki-input/src/envio.rs` (`Entrada::pantalla`) | Lo de la pantalla se suma al control como un control más. Sin «Touchpad touch» llega solo el clic del panel, igual que con el DualSense. |

Todo lo que se agregó a gpui está marcado con `// Axolot:` o `Axolot:` en la documentación.

## Investigación

| Fuente | Licencia | Qué se tomó |
|---|---|---|
| gpui de Zed (`crates/gpui/src/gestures.rs`; PR #63373 «Touch events», #63505 «Platform-specific scroll physics», #63553 «Lock touch scrolling to the dominant axis», #63561 «Add long-press gesture recognition», #64239 «Let a touch that catches a fling pick its own axis») | Apache-2.0 (compatible con la AGPL de Axolot) | El reconocedor, reducido para gpui 0.2.2: competencia entre tocar y deslizar, eje dominante, inercia exponencial tipo iOS (0,998 por ms), velocidad de suelta por mínimos cuadrados con 100 ms de ventana. La atribución está en la cabecera de `gestures.rs`. El PR #64205 (umbral de arrastre por elemento) se leyó y no hizo falta. |
| gpui de Zed, PR #40139 y #64079 (toques en Wayland) | Apache-2.0 | Siguen abiertos; ver «Linux». |
| chiaki-ng, `StreamSession::HandleTouchEvent` (pantalla de la Steam Deck) | AGPL-3.0 (de donde viene Axolot) | La pantalla entera escalada a 1920×1079 (`PS_TOUCHPAD_MAXX/Y`) y el doble toque como clic. No se tomó «tocar el borde = clic» (choca con los botones del control en pantalla, que están en los bordes). |
| Moonlight (`moonlight-qt`: `abstouch.cpp`, `reltouch.cpp`; `moonlight-android`: controles en pantalla) | GPL-3.0 | Solo las ideas, sin código: modo absoluto y modo trackpad; control en pantalla con modo de edición para mover y agrandar, guardado en perfiles. |
| Microsoft Learn: `WM_POINTER`, `GetPointerInfo`, `GetPointerInfoHistory`; `IInputPaneInterop::GetForWindow` + `InputPane.TryShow/TryHide` | Documentación de la API | Toques con su hora real (las muestras que Windows junta se repiten en orden con su hora de QPC: la inercia sale bien). El teclado táctil para apps de escritorio (Windows 10 1607 o más nuevo; pide la ventana de más arriba, que es la de gpui). |
| xbox-xcloud-player (`unknownskl`) | MIT | También manda `touchInputEnabled: false` y su entrada táctil es experimental. |

### Xbox: `touchInputEnabled`

`crates/chiaki-xbox/src/stream.rs` manda `/streaming/characteristics/touchinputenabledchanged`
con `touchInputEnabled: false`, igual que xbox-xcloud-player. Ninguna fuente pública confirma qué
hace una consola de casa con `true` (los controles táctiles de xCloud son por juego, para los de
la nube). **Decisión: queda en `false`.** El control en pantalla funciona igual con Xbox porque
manda el estado normal del control (botones, palancas y gatillos). Con Xbox la imagen no hace de
panel táctil (el control de Xbox no tiene; el clic del panel sería el botón Vista).

## Decisiones

- **Gestos**: 10 px de tolerancia para que un toque siga siendo un toque, 500 ms y 24 px entre
  dos toques para el doble clic, 600 ms para mantener presionado (como upstream). Mantener y
  soltar = **clic derecho al soltar** (como Windows); mantener y mover = arrastrar (así se puede
  arrastrar lo que solo sabe arrastrarse con el mouse).
- **Un dedo para la interfaz**: el reconocedor sigue un dedo a la vez (como upstream). Lo que
  necesita varios dedos (control en pantalla) toma los toques crudos con una `zona`.
- **Modo táctil automático**: un toque lo enciende; moverlo de verdad (más de 3 px) o apretar un
  botón del mouse lo apaga. El panel táctil de la laptop es mouse: no lo enciende.
- **48 px** de alto mínimo para lo que se toca (Material Design 48 dp; Apple 44 pt; Fluent 40
  epx). Solo en modo táctil, así la interfaz con mouse se ve igual que la maqueta.
- **Teclado de Windows** en vez de uno propio: Windows decide si lo muestra (no lo hace si hay un
  teclado de verdad, según su configuración), respeta el idioma del usuario y no hay que
  traducir nada. Solo se pide al tocar un campo con el modo táctil encendido.
- **Al jugar**, por defecto «panel táctil directo» y control en pantalla «automático» (aparece
  al tocar la pantalla si no hay un control conectado; se mira una vez por segundo). Con el menú
  rápido, el PIN o el teclado de la consola abiertos, la capa táctil se apaga y se sueltan todos
  los dedos. Doble toque para pantalla completa ya no funciona con el dedo mientras la imagen es
  el panel (F11 y el menú rápido siguen).
- **Tocar = clic del panel** (pulso de 100 ms con el dedo «apoyado» donde tocó, como al apretar
  el panel de verdad). Además, doble toque sostenido = clic sostenido (como chiaki-ng).
- **Trackpad**: el toque empieza donde quedó; cruzar la pantalla de lado a lado recorre el panel
  entero.
- **Disposición del control** en fracciones de la ventana y una escala por pieza (0,5–2), así
  sirve en cualquier tamaño de ventana. Los perfiles se guardan en `mando_en_pantalla/perfiles`
  con `lista_ini`; un perfil roto o una pieza que falta vuelven a la posición de fábrica.
- **Gestos en el visor de la capturadora** (pellizcar para el zoom, arrastrar para mover): **no
  se hicieron**. El visor lo está cambiando otro agente (escaladores) y no era un cambio chico ni
  aislado. Con `tactil::zona` es directo cuando se quiera: dos dedos, distancia entre ellos.

## Linux

gpui 0.2.2 no lee `wl_touch` en Wayland, y en X11 los toques llegan como mouse emulado (tocar =
clic, pero arrastrar no desplaza). Todo lo de Axolot (gestos, zonas, modo táctil, control en
pantalla) es igual en Linux; falta que la plataforma produzca `TouchEvent`. Los PR de upstream
(#40139, #64079) siguen abiertos; no se portaron porque acá no hay cómo probarlos. El teclado en
pantalla en Linux no se pide (la función de la plataforma no hace nada fuera de Windows).

## Pruebas automáticas

- `vendor/gpui/src/gestures.rs`: 10 pruebas del reconocedor (tocar y doble toque, eje dominante,
  inercia, atrapar la inercia, mantener = clic derecho, mantener y mover = arrastrar, otros dedos,
  cancelar). Se corren en un arnés aparte porque `gpui` no es miembro del workspace.
- `crates/chiaki-ui/src/tactil.rs`: con gpui de prueba (`#[gpui::test]`), toques simulados sobre
  botones, una lista, algo con clic derecho y una zona: clic y doble clic, desplazar sin hacer
  clic en las filas, de costado no desplaza, mantener = clic derecho, una zona con dos dedos que
  no le roba el toque al botón de encima, el modo táctil y el teclado (pedido y escondido).
- `crates/chiaki-ui/src/pages/settings.rs`: con la app entera (Ajustes › Control), un toque abre
  el selector y otro elige; en modo táctil miden 48 y en automático vuelven a 38 con el mouse.
- `crates/chiaki-ui/src/pages/stream/pantalla.rs`: panel directo y trackpad, dos dedos (el
  tercero no entra), tocar = clic, doble toque sostenido, Xbox sin panel, el control en pantalla
  (✕, R2 y palanca a fondo a la vez, cruceta en diagonal), L3/R3, automático, guardar y leer la
  disposición, piezas de fábrica que no se pisan ni se salen en 16:9, 16:10 y 20:9, editar.
- `crates/chiaki-input/src/envio.rs`: la pantalla se suma al control; sin «Touchpad touch» solo
  el clic; con el menú abierto, nada.
- `crates/chiaki-settings/src/tactil_ajustes.rs`: valores por defecto y guardar/leer.

## Qué probar con un equipo táctil

Windows 10/11 con pantalla táctil (Surface, laptop 2 en 1, tablet con Windows, ROG Ally o
Legion Go). Con un control conectado y sin él.

1. **Interfaz**: tocar botones, pestañas, la barra lateral y los interruptores. Se agrandan al
   primer toque y vuelven a su tamaño al mover el mouse.
2. **Desplazar** Ajustes e Inicio con el dedo: sigue al dedo, sigue con inercia al soltar rápido,
   se frena al tocar otra vez. Deslizar de costado sobre una lista vertical no hace nada.
3. **Mantener presionado** algo con menú contextual (si lo hay): al soltar, clic derecho.
4. **Deslizadores**: se arrastran directo con el dedo; tocar la pista salta a ese valor.
5. **Teclado**: tocar la IP en «Agregar consola», el PIN y una búsqueda: aparece el teclado
   táctil (si no hay teclado conectado); al tocar fuera del campo se esconde. Escribir funciona.
6. **Panel táctil en el juego** (PS5 o PS4): en un juego que use el panel (o el menú de la consola
   que se mueve con él), deslizar un dedo, dos dedos, tocar = clic, doble toque sostenido.
   Probar «Trackpad». Con «Touchpad touch» apagado, solo el clic.
7. **Control en pantalla**: sin control conectado, tocar la pantalla lo muestra. Jugar con varios
   dedos a la vez (palanca + botón + gatillo). Doble toque sostenido en una palanca = L3/R3.
   «Editar»: mover piezas con el dedo y con el mouse, Más chico/Más grande, De fábrica, Guardar
   (aparece el perfil en Ajustes), Cancelar. Conectar un control: en automático se esconde.
8. **Xbox**: el control en pantalla mueve el juego; tocar la imagen no aprieta Vista.
9. **Menú rápido** (⚙ arriba a la derecha): se abre con el dedo; mientras está abierto, la
   consola no recibe toques.
10. **Mouse y lápiz**: en un equipo táctil, el mouse y el lápiz siguen como siempre (el lápiz
    no pasa por los gestos).
11. Que ningún dedo quede «pegado» en la consola al abrir el menú, cambiar de ventana o
    terminar el stream.
