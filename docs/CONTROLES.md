# Configurar controles

*[English](CONTROLS.md)*

En **Ajustes › Control › Configurar controles…** eliges qué botón, palanca o gatillo de tu
control (o qué tecla) da cada botón de la consola. Los cambios se guardan solos.

## Usarla

1. Arriba, en **Dispositivo**, elige el teclado o uno de los controles conectados. Si hay dos
   iguales, salen con un número.
2. Toca una parte del dibujo o elige una fila de la lista. Empieza una cuenta de 5 segundos.
3. Aprieta lo que quieres usar:
   - **Botón o gatillo del control**: se asigna al soltarlo.
   - **Palanca del control**: muévela hacia un lado para una dirección, o elige la palanca
     entera (en el dibujo) y muévela para cambiarla por la otra.
   - **Tecla**: se asigna al apretarla. Para las palancas, el teclado pide las cuatro
     direcciones seguidas.
4. Si eso ya lo usaba otro botón, te pregunta: **Intercambiar** (el otro se queda con lo que
   tenía este), **Usarla solo aquí** (el otro queda sin asignar) o **Cancelar**.

Para **quitar** una asignación: clic derecho, **Supr** o la **×** de la fila.

Para **cancelar** mientras espera: **Esc** o un clic fuera. Con el control, deja que se acabe
el tiempo (lo que aprietes en el control se asigna).

### Con el teclado o el control

| | Teclado | Control |
|---|---|---|
| Moverse | ↑ ↓, Tab, Mayús + Tab | Cruceta o palanca izquierda |
| Asignar o elegir | Enter o Espacio | ✕ (A en un control Xbox) |
| Quitar | Supr o Retroceso | — |
| Bajar o subir un valor | ← → | Cruceta ← → |
| Valor de siempre (zona, recorrido) | Enter | ✕ |
| Salir | Esc | **Mantén ○** (B en un control Xbox) un momento |

Mantener ○ con una pregunta abierta cierra solo la pregunta. Tocar ○ sin mantenerlo no sale,
para que puedas probarlo en la vista en vivo.

## Vista en vivo

Mientras la pantalla está abierta, lo que aprietas se ilumina en el dibujo y en la lista. En
las palancas, el punto gris es dónde está la palanca, el de color es lo que recibiría la consola
y el anillo marca la zona muerta. **Probar vibración** hace vibrar el control elegido.

## Palancas

- **Zona muerta**: lo que se ignora alrededor del centro (0–100 %). Si no la cambias, usa la
  general de Ajustes › Control.
- **Recorrido**: con menos de 100 % se llega al máximo antes; con más, es más suave (50–150 %).
- **Invertir arriba y abajo**.

## Perfiles

Un perfil guarda la asignación con un nombre, para cambiar rápido entre varias. Hay perfiles
del teclado y perfiles de control, y cada uno se puede cargar en cualquier control.

- **Nuevo**: guarda lo de ahora con otro nombre.
- **Guardar**: actualiza el perfil elegido (sale «cambios sin guardar» si lo tocaste).
- **Borrar**: pide confirmación; la asignación de ahora no cambia.
- **Restablecer**: vuelve a la asignación de fábrica de ese dispositivo (pide confirmación).

## Cuándo vale

- **Control**: al momento, también con un stream abierto.
- **Teclado**: en el próximo stream (el que está abierto sigue con las teclas de antes).
- La asignación de un control vale para todos los controles del mismo modelo.

## Ajustes relacionados (Ajustes › Control)

- **Botones por posición**: los botones de la cara van por dónde están (abajo = ✕) y no por la
  letra que traen. Solo cambia algo en controles con la A a la derecha. Vale al momento.
- **Control en segundo plano**: sigue mandando el control a la consola con la ventana detrás de
  otra.
- **Restablecer la asignación**: quita la asignación propia de todos los controles (el teclado
  no cambia).

## Para quien programa

- Lógica sin interfaz: `crates/chiaki-input/src/asignacion.rs` (asignación 1 a 1, conflictos,
  palancas, captura). Lectura y escritura en el INI:
  `crates/chiaki-settings/src/asignacion_ajustes.rs`. Pantalla:
  `crates/chiaki-ui/src/pages/settings/asignacion/`.
- En el `settings.ini`:
  - `keymap/<botón>`: el teclado, igual que siempre (nombres de tecla de Qt; vacío = sin tecla).
    Solo se escribe lo que cambia, así que la asignación de versiones anteriores se lee tal cual.
  - `asignacion_mandos/<vid-pid>/<destino>`: un modelo de control. Valores: `b.cross`, `t.l2`,
    `a.lx+`, `a.ry-` o vacío (sin asignar); además `zona_izq`, `zona_der`, `rango_izq`,
    `rango_der` y `perfil`. Sin ese grupo, el control va como de fábrica.
  - `perfiles_entrada/<n>/…`: los perfiles (`nombre`, `tipo` = `teclado` o `mando`, y los mismos
    pares).
  - `asignacion/perfil_teclado`: el último perfil del teclado.
- La zona muerta es radial por palanca (antes se aplicaba por eje).
- **Botones por posición** usa la etiqueta de los botones que da SDL3
  (`SDL_GetGamepadButtonLabel`) si la biblioteca la tiene; si no, los botones van por posición.
- El dibujo (`crates/chiaki-ui/assets/mandos/mandos.svg`) es una plantilla SVG con clases por rol
  (`f-cuerpo`, `s-borde`, …) que se pinta con los colores del tema: `surface`, `surface2`,
  `sidebar`, `text_secondary`, `text_disabled`, `accent_soft` y `warn` para la zona muerta.
- La forma de trabajar (dibujo que se toca, espera con tiempo, perfiles) se inspira en la
  configuración de entrada de emuladores como yuzu y Ryujinx; el dibujo y el código son propios.
