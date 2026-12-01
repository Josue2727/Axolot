# Control local (HTTP)

*[English](LOCAL-CONTROL.md)*

Con **Ajustes › Clips y OBS › Control local (HTTP)** encendido, Stream Deck, Bitfocus Companion, un
atajo de AutoHotkey o cualquier script pueden hacer capturas, empezar o parar la grabación y
guardar clips mientras ves la consola. Es lo mismo que F12, F9 y el menú, pero desde afuera.

- Solo escucha en `127.0.0.1`: ningún otro equipo de la red llega a él.
- Solo mientras hay video: con el visor de capturadora abierto o un stream de Remote Play en
  marcha. Si los dos están abiertos, contesta el primero; cuando se cierra, el otro toma el
  puerto en unos segundos.
- Cada pedido lleva el **token** de Ajustes (botón «Copiar»). «Token nuevo» crea otro y el
  anterior deja de servir. No lo compartas.
- El puerto es `38470` salvo que pongas otro en Ajustes.

## Pedidos

El token va en la cabecera `Authorization: Bearer <token>` (o en `X-Axolot-Token`, o como
`?token=<token>` para herramientas que solo aceptan una URL).

| Pedido | Hace |
|---|---|
| `GET /v1/status` | Dice quién contesta y qué se puede hacer |
| `POST /v1/screenshot` | Captura de pantalla (visor de capturadora) |
| `POST /v1/record/toggle` | Empieza o para la grabación de la partida (OBS) |
| `POST /v1/record/start`, `POST /v1/record/stop` | Solo empieza o solo para |
| `POST /v1/clip?seconds=30` | Clip de los últimos segundos (sin `seconds`, 30; hasta 300) |
| `POST /v1/report/start?minutes=5` | Informe de rendimiento (de 1 a 30 min; sin `minutes`, 5) |
| `POST /v1/report/stop` | Para el informe y lo guarda |
| `POST /v1/marker` | Marca en el informe (como F10) |

Respuestas en JSON:

- `202 {"ok":true}`: la orden se hizo o quedó en cola. Lo que pase después (por ejemplo, «Clip
  guardado») sale en los avisos de la ventana, como con el teclado.
- `200` en `/v1/status`:
  `{"ok":true,"api":1,"source":"capture","recording":false,"screenshots":true,"clips":true,"measuring":false}`.
  `source` es `capture` o `remote_play`; `recording` es `null` mientras OBS no contesta;
  `measuring` dice si se está midiendo un informe de rendimiento.
- `409 {"ok":false,"error":"…"}`: no se puede ahí. `screenshots_unavailable` en Remote Play
  (ahí las capturas las hace la consola con el botón Crear), `clips_unavailable` o
  `recording_unavailable` sin OBS, `recording_state_unknown` si todavía no se sabe si OBS graba
  (usa `toggle` o prueba en unos segundos).
- `401` sin el token o con uno viejo, `403` si el `Host` no es `127.0.0.1`/`localhost`, `404`,
  `405` (método equivocado) y `400`.

## Ejemplos

PowerShell:

```powershell
$t = "<token>"
Invoke-RestMethod -Method Post "http://127.0.0.1:38470/v1/clip?seconds=60" `
  -Headers @{ Authorization = "Bearer $t" }
```

curl:

```sh
curl -X POST -H "Authorization: Bearer <token>" http://127.0.0.1:38470/v1/screenshot
curl -H "Authorization: Bearer <token>" http://127.0.0.1:38470/v1/status
```

**Stream Deck:** con un plugin de pedidos web (por ejemplo «API Ninja» o «Web Requests»), una
acción `POST` a la URL con la cabecera `Authorization`. **Bitfocus Companion:** el módulo
«Generic: HTTP Requests», acción POST con la misma cabecera.

## Límites

- Un pedido por vez y como mucho 8 KB; lo que tarde más de 2 segundos en llegar se descarta.
- Sin HTTPS: no hace falta, porque nada sale de la PC.
- No hay órdenes para el directo: empezar a transmitir pide confirmación en la ventana.
