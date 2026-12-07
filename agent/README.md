# agent — consola web de Jarvis

Servidor en el PC que muestra una consola web y habla con la placa por Wi-Fi.

```
navegador  <== WebSocket ==>  agent (axum, localhost)  == TCP 7777 por Wi-Fi ==>  ESP32 (firmware/)
                                    ^                                               |
                                    +------ baliza UDP 7778 / GET http://<placa>/info
```

## Uso

```sh
cd agent
cargo run --release                                        # http://localhost:8080, busca la placa por su baliza
cargo run --release -- --listen 127.0.0.1:8090             # otro puerto (si 8080 está ocupado)
cargo run --release -- --board 192.168.0.205               # IP fija de la placa (sin baliza)
cargo run --release -- --help
```

| Opción | Por defecto | Qué hace |
|---|---|---|
| `--board <ip[:puerto]>` | (baliza) | dirección inicial de la placa; se puede cambiar desde la consola |
| `--listen <ip:puerto>` | `127.0.0.1:8080` | dónde se sirve la consola |
| `--web <archivo>` | `web/index.html` | la página; se lee del disco en cada petición (edita y recarga) |
| `--patterns <archivo>` | `patterns.json` (en `agent/`, ignorado por git) | dónde se guardan los patrones de ritmo |

Cada opción también se puede dar por variable de entorno: `JARVIS_BOARD`, `JARVIS_LISTEN`, `JARVIS_WEB`, `JARVIS_PATTERNS` (así se configura el contenedor; ver el README de la raíz para Docker y Dokploy). `JARVIS_BOARD` vacío o `auto` = buscar la placa por su baliza.

La placa y el PC deben estar en la misma red. Para el descubrimiento, el firewall del PC debe dejar entrar UDP 7778; si no, usa `--board <ip>` o escribe la IP en el panel **Placa**. La IP sale en el log USB de la placa y en `http://<placa>/info`.

**PC con Ethernet y Wi-Fi en la misma red:** Linux responde ARP por las dos interfaces y la placa puede mandar sus respuestas a la equivocada; el enlace conecta y se corta cada 3 s. Apaga una de las dos (`nmcli radio wifi off`) o configura `net.ipv4.conf.all.arp_ignore=1` y `net.ipv4.conf.all.arp_announce=2`.

## La consola

- **Estado**: Agente (WebSocket), Enlace Wi-Fi (conexión TCP con la placa), Placa (llega telemetría).
- **Audio · últimos 10 s**: área dorada = nivel de sonido, línea cian = intensidad real del holograma.
- **Breath level**: Auto (sigue al micrófono) o Manual (el slider fija la intensidad y se ignora el micrófono).
- **Estilo en la matriz**: Núcleo, Ondas o Ecualizador (teclas 1, 2, 3). El agente lo reenvía cada 500 ms y al reconectar, así que sobrevive a un reinicio de la placa.
- **Impulsos**: fuerza, IMPULSO y RÁFAGA (5 impulsos cada 250 ms). Atajos: espacio, B, M.
- **Placa**: IP a la que conectarse (CONECTAR) o AUTO (baliza), y la ficha de la placa (`/info`) cada 2 s.
- **Patrones**: ritmos de golpes (aplausos, toques) que Jarvis reconoce, cada uno conectable a una herramienta (⚙). Ver abajo.

El estado (modo, nivel, estilo, destino) es único y se comparte entre todas las pestañas abiertas.

WebSocket (navegador → agente): `{"t":"mode","mode"}`, `{"t":"level","v"}`, `{"t":"impulse","s"}`, `{"t":"burst","s"}`, `{"t":"style","style":"core|waves|equalizer"}`, `{"t":"target","addr"}`, `{"t":"rec_start","id"?}`, `{"t":"rec_cancel"}`, `{"t":"pat_rename","id","name"}`, `{"t":"pat_enable","id","enabled"}`, `{"t":"pat_delete","id"}`, `{"t":"pat_connect","id","connection":{tool,action,params}|null}`, `{"t":"pat_test","id"}`, `{"t":"tool_discover","tool"}`, `{"t":"tool_choices","tool","param","params"}`. Agente → navegador además: `hit`, `phrase`, `fire`, `rec`, `patterns`, `tools` (catálogo), `tool_status`, `action` (resultado de cada ejecución), `discovered`, `choices`.

## Patrones de ritmo

Solo se crean **grabándolos**: pulsa **● GRABAR PATRÓN**, toca el ritmo frente al sensor y, tras ~1 s de silencio, queda guardado ("Patrón N", activo); puedes renombrarlo en la misma fila. **Regrabar** cambia el ritmo de un patrón conservando su nombre; también se puede activar/desactivar y borrar. Cuando un patrón se cumple, su luz se enciende ~2 s y sube su contador (en todas las pestañas).

Cómo detecta (todo en el agente, `src/patterns.rs`):

1. **Golpe**: el pico crudo de la telemetría pasa de `HIT_THRESHOLD` (0.35) habiendo bajado antes de la mitad, y con al menos `REFRACTORY_MS` (120 ms) desde el anterior. La gráfica marca cada golpe con una raya blanca arriba.
2. **Frase**: golpes seguidos hasta que hay silencio más largo que la pausa de frase (1 s, o 1.5× la pausa más larga de los patrones activos, máx. 3 s). Se muestra como "Última frase: 3 golpes · 300 · 450 ms".
3. **Coincidencia**: mismo número de golpes y cada pausa dentro de ±25 % (mínimo ±60 ms). Por eso la luz se enciende ~1 s después del último golpe: hay que saber que la frase terminó (si no, "doble" saltaría a mitad de un "triple"). Mientras se graba no se dispara ningún patrón.

```sh
cargo test        # pruebas del detector, frases, grabación, coincidencia, archivo y herramientas
```

## Herramientas

Las herramientas son **código Rust** en `src/tools/`: cada una declara sus acciones y los parámetros que necesita una conexión. No hay archivo de herramientas; lo único que se guarda es la **conexión de cada patrón** (herramienta + acción + parámetros), dentro de `patterns.json`:

```json
{ "id": 3, "name": "doble", "enabled": true, "gaps_ms": [610], "tolerance": 0.25,
  "connection": { "tool": "roku-tv-connection", "action": "toggle", "params": { "ip": "192.168.0.50" } } }
```

En cada fila de patrón, **⚙** abre el panel de conexión: herramienta, acción, parámetros (con **Buscar** si la herramienta sabe encontrar dispositivos), **Guardar** y **Probar** (ejecuta la conexión guardada). El punto junto al botón es el estado del dispositivo (verde responde, rojo no) y ✓/✗ el último resultado. Cuando el patrón se cumple, el agente ejecuta su acción (máximo 3 s, sin frenar la telemetría) y el resultado llega a todas las pestañas.

### Roku TV (`roku-tv-connection`)

- Acciones: **Encender** (`PowerOn`), **Apagar** (`PowerOff`), **Alternar** (lee si está encendida y manda lo contrario; si no puede leerlo, la tecla `Power`) y **Abrir app** (`POST /launch/<id>`). Abrir app tiene la casilla **Ejecutar si la TV está apagada** (marcada por defecto): si la TV está en reposo, marcada la enciende y abre la app; desmarcada no hace nada y el resultado sale como «– omitido». Para Abrir app, **Ver apps** lee las apps instaladas en la TV y las muestra por nombre (también se puede escribir el id: Netflix `12`, YouTube `837`, entradas como `tvinput.hdmi1`).
- Parámetro: la IP de la TV. **Buscar** la encuentra por SSDP (UDP 1900) en ~3 s; si no aparece, escríbela a mano (en la TV: Configuración → Red → Acerca de).
- Habla con la TV por el protocolo ECP de Roku (HTTP al puerto 8060). Su estado (nombre, modelo, encendida/en reposo) se revisa cada 10 s y tras cada acción.
- En la TV hay que activar:
  - **Configuración → Sistema → Configuración avanzada del sistema → Control por aplicaciones móviles → Acceso a la red** (si no, la TV responde 403 y el panel lo dice).
  - **Inicio rápido de TV** (Configuración → Sistema → Energía), para que **Encender** funcione desde el reposo.

### Añadir una herramienta

1. Crea `src/tools/<nombre>.rs` con un tipo que implemente `Tool` (`id`, `name`, `actions`, `params`, `run`; opcionalmente `status`, `discover` y `choices`). Cada acción puede declarar parámetros propios (`ActionDef.params`), además de los de la herramienta. `run` es bloqueante: el agente lo llama en un hilo aparte con límite de 3 s.
2. Añádelo en `Registry::builtin()` (`src/tools/mod.rs`).

La página dibuja sus acciones y parámetros a partir del catálogo; no hace falta tocarla.

## Protocolo (crate `protocol/`)

- PC → placa: tramas `0xAA tipo dato xor` — `0x10` latido, `0x11` modo (0 Auto, 1 Manual), `0x12` nivel manual (0–255), `0x13` impulso (0–255), `0x14` estilo (0 núcleo, 1 ondas, 2 ecualizador). El agente manda modo + nivel + estilo + latido cada 500 ms y al cambiar; los impulsos al momento.
- Placa → PC: líneas `@T <sonido> <intensidad> <A|M> <crudo>\n` en milésimas; `crudo` es el pico sin suavizar desde la línea anterior (para detectar golpes).
- Baliza: `JARVIS <puerto>` por UDP broadcast al puerto 7778.
- Si la placa no recibe tramas en 3 s, vuelve a Auto.
