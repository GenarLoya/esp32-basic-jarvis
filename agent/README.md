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

La placa y el PC deben estar en la misma red. Para el descubrimiento, el firewall del PC debe dejar entrar UDP 7778; si no, usa `--board <ip>` o escribe la IP en el panel **Placa**. La IP sale en el log USB de la placa y en `http://<placa>/info`.

**PC con Ethernet y Wi-Fi en la misma red:** Linux responde ARP por las dos interfaces y la placa puede mandar sus respuestas a la equivocada; el enlace conecta y se corta cada 3 s. Apaga una de las dos (`nmcli radio wifi off`) o configura `net.ipv4.conf.all.arp_ignore=1` y `net.ipv4.conf.all.arp_announce=2`.

## La consola

- **Estado**: Agente (WebSocket), Enlace Wi-Fi (conexión TCP con la placa), Placa (llega telemetría).
- **Audio · últimos 10 s**: área dorada = nivel de sonido, línea cian = intensidad real del holograma.
- **Breath level**: Auto (sigue al micrófono) o Manual (el slider fija la intensidad y se ignora el micrófono).
- **Estilo en la matriz**: Núcleo, Ondas o Ecualizador (teclas 1, 2, 3). El agente lo reenvía cada 500 ms y al reconectar, así que sobrevive a un reinicio de la placa.
- **Impulsos**: fuerza, IMPULSO y RÁFAGA (5 impulsos cada 250 ms). Atajos: espacio, B, M.
- **Placa**: IP a la que conectarse (CONECTAR) o AUTO (baliza), y la ficha de la placa (`/info`) cada 2 s.

El estado (modo, nivel, estilo, destino) es único y se comparte entre todas las pestañas abiertas.

WebSocket (navegador → agente): `{"t":"mode","mode"}`, `{"t":"level","v"}`, `{"t":"impulse","s"}`, `{"t":"burst","s"}`, `{"t":"style","style":"core|waves|equalizer"}`, `{"t":"target","addr"}`.

## Protocolo (crate `protocol/`)

- PC → placa: tramas `0xAA tipo dato xor` — `0x10` latido, `0x11` modo (0 Auto, 1 Manual), `0x12` nivel manual (0–255), `0x13` impulso (0–255), `0x14` estilo (0 núcleo, 1 ondas, 2 ecualizador). El agente manda modo + nivel + estilo + latido cada 500 ms y al cambiar; los impulsos al momento.
- Placa → PC: líneas `@T <sonido> <intensidad> <A|M>\n` en milésimas.
- Baliza: `JARVIS <puerto>` por UDP broadcast al puerto 7778.
- Si la placa no recibe tramas en 3 s, vuelve a Auto.
