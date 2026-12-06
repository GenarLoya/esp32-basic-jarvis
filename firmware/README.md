# firmware — holograma Jarvis en la LCD 128x32

Firmware Rust `no_std` (`esp-hal` + Embassy vía `esp-rtos`) para la ESP32-WROOM-32E del kit Keyestudio KS5010.

## Requisitos

- Toolchain `esp` instalada con `espup` (genera `~/export-esp.sh`).
- `espflash` en `~/.cargo/bin`.
- Usuario con permiso sobre el puerto serie (grupo `uucp` en Arch).

No hace falta preparar el entorno a mano: `../flash.sh` carga `~/export-esp.sh` y `~/.cargo/bin` por sí mismo (también desde fish).

## Cableado

| LCD_128X32_DOT | ESP32   |
|----------------|---------|
| GND            | GND     |
| VCC            | 5V (ver "Alimentación") |
| SDA            | GPIO21  |
| SCL            | GPIO22  |

| Sensor de sonido | ESP32   |
|------------------|---------|
| G                | GND     |
| V                | 3V3     |
| S                | GPIO36 (VP, ADC1) |

Todos los GND tienen que ser comunes con la placa: sin tierra compartida la LCD no responde en el bus I2C.

### Alimentación

- **LCD → 5V** (pin rojo "5V" de la placa Keyestudio, el del extremo junto al conector USB), como en el diagrama oficial de Keyestudio y en el proyecto `esp32-practices/0012`, donde funciona. Ojo: si el módulo tiene pull-ups a su VCC, SDA/SCL quedan a 5V y los GPIO del ESP32 no están especificados para eso; funciona en la práctica, pero si se quiere ir sobre seguro hay que probar a 3V3 o poner un conversor de nivel.
- **Sensor de sonido → 3V3**: a 5V su salida analógica podría superar 3.3V en GPIO36. GPIO36 es de ADC1, que sigue funcionando con la radio (BLE) encendida.

Esquema del circuito: whiteboard "Esp32 jarvis wb" en circuitwb (componente `keyestudio-esp32-ks5010-v`, vertical con el USB abajo y los pines en el orden real de la placa).

Libres para cambios futuros: GPIO25/26.

## Compilar y subir

Desde la raíz del repo:

```sh
./flash.sh             # compila (release) y sube
./flash.sh --monitor   # además abre el monitor serie (Ctrl+C para salir)
./flash.sh --port /dev/ttyUSB1   # o ESP_PORT=/dev/ttyUSB1 ./flash.sh
./flash.sh --help
```

Con el entorno ya cargado en bash también vale `cargo run --release` dentro de `firmware/` (el runner es `espflash flash`; añade `-- --monitor` para el monitor).

Usa siempre `--release`: en debug la animación no llega a los fps objetivo.

### Wi-Fi

`flash.sh` carga `firmware/wifi.env` (`SSID=...` y `PASSWORD=...`) y los mete en el binario al compilar. **Ese archivo está en `.gitignore`: nunca lo subas.** En este repo es un enlace al `wifi.env` de `esp32-practices/0011`. Sin el archivo, el firmware compila sin Wi-Fi y el holograma funciona igual.

Al arrancar, la placa pide IP por DHCP y la escribe en el log USB:

```
wifi: IP 192.168.0.205 - host link on TCP 7777, beacon to 192.168.0.255:7778
```

| Puerto | Qué hace |
|---|---|
| TCP 7777 | enlace con el agente: órdenes (modo, nivel manual, impulso, latido) y telemetría `@T <sonido> <intensidad> <A\|M>` ~32 veces/s |
| UDP 7778 (broadcast) | baliza `JARVIS 7777` cada segundo, para que el agente la encuentre sin saber su IP |
| HTTP 80 | `GET /info`: JSON de solo lectura con IP, MAC, gateway, red, señal (RSSI), tiempo encendida, heap, fps, lecturas de sonido/s, modo, intensidad y host conectado (nunca la contraseña) |

```sh
curl http://192.168.0.205/info
```

El USB queda solo para flashear y para los logs. Si el agente se calla 3 s, la placa vuelve sola a Auto.

## El holograma

Código: `src/scene.rs` (escena), `src/display.rs` (driver ST7567A + framebuffer), `src/bus.rs` (escaneo I2C), `src/bin/main.rs` (arranque y bucle de render).

### Disposición (constantes en `src/scene.rs`)

| Constante | Valor | Qué controla |
|---|---|---|
| `CENTER_X`, `CENTER_Y` | 64, 16 | centro de la escena (centrada en la pantalla) |
| `RADIUS_MIN` / `RADIUS_MAX` | 10 / 14 px | radio de la esfera a intensidad 0.0 / 1.0 (ocupa toda la altura) |
| `RING_RADIUS_MIN` / `RING_RADIUS_MAX` | 44 / 54 px | semiancho de los anillos (cruzan casi todo el ancho) |
| `PERSPECTIVE` | 0.1 | cuánto crece lo que mira hacia ti |
| `SPIN_SPEED` | 1 vuelta / 5 s | giro de la esfera (lento a propósito: la LCD STN deja estela) |
| `PARTICLE_STRETCH_X` | 2.5 | las partículas van más rápido de lado para llenar el ancho |

El bucle de render va a ~32 fps (`FRAME_PERIOD_MS = 31` en `main.rs`) y cada 5 s registra fps, tiempo de envío a la LCD, intensidad media, partículas vivas y errores I2C.

### Intensidad = nivel de sonido

La escena recibe cada cuadro una intensidad de `0.0` (calma) a `1.0` (máxima): a más intensidad, esfera y anillos más grandes, más partículas y más rápidas, y un núcleo más grueso. Esa intensidad es el **nivel de sonido** del sensor (`src/sound.rs`): en silencio el holograma queda en calma (esfera mínima, pocas partículas, sigue girando) y con sonido crece.

Cómo se calcula (tarea `sound_task` en `main.rs` + `SoundProcessor` en `sound.rs`):

1. Cada 10 ms, una ráfaga de 32 lecturas del ADC en io36; la "actividad" es el pico a pico de la ráfaga (este sensor da 0 en silencio y picos positivos con sonido).
2. El primer segundo calibra el **ruido de fondo** (floor); después lo sigue despacio (baja rápido, sube despacio solo con ruido de fondo constante, no se mueve con la voz).
3. Nivel = `sqrt((actividad - umbral) / FULL_SCALE)`, recortado a 0..1, con `umbral = floor * GATE_FACTOR + GATE_MARGIN`.
4. Envolvente: sube casi al instante, se mantiene `HOLD_S` y baja despacio (`RELEASE_TAU_S`), para que cada reacción dure más que el sonido.

| Constante (`src/sound.rs`) | Valor | Efecto |
|---|---|---|
| `FULL_SCALE` | 400 | actividad que da nivel 1.0; menor = más sensible |
| `GATE_MARGIN` / `GATE_FACTOR` | 6 / 1.5 | umbral sobre el ruido de fondo; menor = reacciona a sonidos más ligeros |
| `HOLD_S` | 0.25 s | cuánto se mantiene el pico |
| `RELEASE_TAU_S` | 0.8 s | lo que tarda en calmarse (~2.6 s hasta calma) |
| perilla azul del sensor | ajustada a mano | ganancia del módulo; con destornillador, varias vueltas |

El sensor a 3V3 usa ~20 % del rango del ADC (picos de ~400–800 de 4095); por eso `FULL_SCALE` es bajo. Si hiciera falta más ganancia: sensor a 5V **con divisor** en S (p. ej. 10k + 20k) para no pasar de 3.3V en io36.

Log cada 5 s:

```
sound: floor 0.0, gate 6.0, level avg 0.23 peak 0.96, 65 updates/s
scene: 32.3 fps, flush 12.8 ms, intensity avg 0.23, particles 27, i2c errors 0
```

`(STUCK)` y un aviso aparecen si la lectura queda clavada arriba o plana en un valor distinto de 0 durante 5 s (un 0 constante es silencio normal en este sensor).

- Para probar un valor fijo sin el sensor: `JARVIS_INTENSITY=1.0 ./flash.sh` (se fija al compilar; `./flash.sh` sin la variable vuelve al sonido).
### Modos e impulsos (desde la consola)

En `render_loop`, la intensidad final es `base + impulsos`, recortada a 0..1:

- **Auto**: la base es el nivel de sonido de arriba.
- **Manual**: la base es el nivel que manda la consola (slider); el micrófono se ignora.
- **Impulsos**: cada impulso suma un empujón que decae con constante de 0.3 s (0.8 baja a ≤ 0.05 en menos de 1 s), en los dos modos.
- `JARVIS_INTENSITY` manda sobre todo lo anterior.

La consola web está en `agent/` (ver `agent/README.md`).
