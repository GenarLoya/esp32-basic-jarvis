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
| VCC            | ver "Alimentación de la LCD" |
| SDA            | GPIO21  |
| SCL            | GPIO22  |

### Alimentación

- **LCD → 5V** (pin rojo "5V" de la placa Keyestudio, el del extremo junto al conector USB), como en el diagrama oficial de Keyestudio y en el proyecto `esp32-practices/0012`, donde funciona. Ojo: si el módulo tiene pull-ups a su VCC, SDA/SCL quedan a 5V y los GPIO del ESP32 no están especificados para eso; funciona en la práctica, pero si se quiere ir sobre seguro hay que probar a 3V3 o poner un conversor de nivel.
- **Sensor de sonido → 3V3**: a 5V su salida analógica podría superar 3.3V en GPIO36.

Esquema del circuito: whiteboard "Esp32 jarvis wb" en circuitwb (componente `keyestudio-esp32-ks5010-v`, vertical con el USB abajo y los pines en el orden real de la placa).

Reservado para cambios futuros: **GPIO36** = salida S del sensor de sonido (ADC1). GPIO25/26 libres.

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

### Intensidad

La escena recibe cada cuadro una intensidad de `0.0` (calma) a `1.0` (máxima): a más intensidad, esfera y anillos más grandes, más partículas y más rápidas, y un núcleo más grueso.

- Hoy la intensidad viene de `Breathing` (seno lento entre 0.2 y 0.5, periodo 4 s).
- Para probar un valor fijo: `JARVIS_INTENSITY=1.0 ./flash.sh` (se fija al compilar; `./flash.sh` sin la variable vuelve a la respiración).
- Más adelante, una tarea que lea el sensor de sonido (GPIO36) o las órdenes BLE del PC sustituirá a `Breathing` y le pasará su valor al bucle de render (`render_loop` en `main.rs`); la escena no cambia.
