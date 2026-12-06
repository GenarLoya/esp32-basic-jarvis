#!/usr/bin/env bash
#
# flash.sh — compila (release) y sube a la ESP32 el firmware Rust de la carpeta que le pases.
#
#   ./flash.sh                         # compila + sube firmware/
#   ./flash.sh --monitor               # además abre el monitor serie
#   ./flash.sh --port /dev/ttyUSB1     # o: ESP_PORT=/dev/ttyUSB1 ./flash.sh
#   ./flash.sh otro-crate --baud 9600  # carpeta del crate (por defecto: firmware)
#
# Carga por sí mismo ~/export-esp.sh y ~/.cargo/bin, así que funciona desde fish.
# Si existe <crate>/wifi.env (SSID=... PASSWORD=..., no se sube a git), lo carga para que
# el firmware se compile con Wi-Fi; si no, compila sin Wi-Fi.
#
set -euo pipefail

PORT="${ESP_PORT:-/dev/ttyUSB0}"
BAUD="${ESP_BAUD:-115200}"
MONITOR=0
PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --monitor|-m)   MONITOR=1; shift ;;
    --port|-p)      PORT="${2:?--port necesita un valor}"; shift 2 ;;
    --baud)         BAUD="${2:?--baud necesita un valor}"; shift 2 ;;
    -h|--help)      sed -n '2,11p' "$0"; exit 0 ;;
    -*)             echo "✗ Opción desconocida: $1" >&2; exit 2 ;;
    *)              CRATE="$1"; shift ;;
  esac
done

CRATE="${CRATE:-$PROJECT_ROOT/firmware}"
if [[ ! -f "$CRATE/Cargo.toml" ]]; then
  echo "✗ No hay un crate (Cargo.toml) en: $CRATE" >&2; exit 1
fi
CRATE="$(cd "$CRATE" && pwd)"

# --- entorno de la toolchain Xtensa (export-esp.sh es sólo para bash) ---------
export PATH="$HOME/.cargo/bin:$PATH"
if [[ -f "$HOME/export-esp.sh" ]]; then
  # shellcheck source=/dev/null
  source "$HOME/export-esp.sh"
else
  echo "✗ No existe ~/export-esp.sh (ejecuta 'espup install')" >&2; exit 1
fi

# --- credenciales Wi-Fi (se leen al compilar con option_env!) -----------------
if [[ -f "$CRATE/wifi.env" ]]; then
  # shellcheck source=/dev/null
  source "$CRATE/wifi.env"
  export SSID PASSWORD
  WIFI="sí (wifi.env)"
else
  unset SSID PASSWORD
  WIFI="no (sin $CRATE/wifi.env)"
fi

# --- comprobaciones previas ----------------------------------------------------
for tool in cargo espflash; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "✗ $tool no está en el PATH" >&2; exit 1
  fi
done
if [[ ! -e "$PORT" ]]; then
  echo "✗ El puerto $PORT no existe (¿placa conectada? ¿driver cp210x cargado?)" >&2; exit 1
fi
if [[ ! -w "$PORT" ]]; then
  echo "✗ Sin permiso de escritura en $PORT (¿usuario en el grupo uucp/dialout?)" >&2; exit 1
fi

echo "▸ crate  : $CRATE"
echo "▸ puerto : $PORT"
echo "▸ wi-fi  : $WIFI"

# --- compilar + subir (el runner de cargo es 'espflash flash') -----------------
export ESPFLASH_PORT="$PORT"
export MONITOR_BAUD="$BAUD"
export ESPFLASH_SKIP_UPDATE_CHECK=true

cd "$CRATE"
if [[ "$MONITOR" == "1" ]]; then
  echo "▸ compilando, subiendo y abriendo monitor a $BAUD baudios (Ctrl+C para salir)..."
  exec cargo run --release -- --monitor
else
  echo "▸ compilando y subiendo..."
  cargo run --release
  echo "✓ flasheado: $(basename "$CRATE")"
fi
