# esp32-basic-jarvis

Jarvis: an ESP32 (Keyestudio KS5010) with an 8x8 LED matrix that "breathes" with the sound in the room, and a Rust agent on the PC with a web console, rhythm-pattern detection (claps, knocks) and tools (a Roku TV) that patterns can trigger.

```
browser  <== WebSocket ==>  agent/ (Rust, axum)  == TCP 7777 over Wi-Fi ==>  ESP32 firmware/
                                  |
                                  +== HTTP 8060 (Roku ECP) ==>  Roku TV
```

| Folder | What it is |
|---|---|
| `firmware/` | ESP32 firmware (esp-hal + Embassy): sound sensor, LED matrix, Wi-Fi link, `/info` over HTTP. See `firmware/README.md`. |
| `agent/` | PC agent: web console, board link, rhythm patterns, tools. See `agent/README.md`. |
| `protocol/` | Wire format shared by the firmware and the agent. |
| `anim/` | Matrix animations (no_std, shared and host-tested). |
| `openspec/` | Specs and the history of changes. |

## Deploy the agent with Dokploy

The agent must run **on the same LAN as the board and the TV** (it talks to them directly), so the Dokploy server has to be a machine in that network.

1. **Board IP:** reserve the board's IP in the router (it shows in `http://<board>/info` and in the console's Board panel), e.g. `192.168.0.205`.
2. **Dokploy → Create Service → Compose**, provider GitHub, repository `GenarLoya/esp32-basic-jarvis`, branch `main`, compose path `./docker-compose.yml`.
3. **Environment:** `JARVIS_BOARD=192.168.0.205`.
   In Docker's network the board's UDP beacon doesn't reach the container, so the IP must be set. The Roku TV "Buscar" (SSDP) may not find the TV from the container either; typing the TV's IP in the pattern's ⚙ panel always works.
4. **Domains:** add your domain to service `jarvis-agent`, port `8090`, HTTPS on. The page switches to `wss://` by itself.
5. **Security:** the console has no login and can turn the TV on and off. Before exposing the domain, enable **Basic Auth** on the domain/app in Dokploy (or restrict it to your LAN/VPN).
6. **Deploy.** Patterns and their tool connections live in the `jarvis-data` volume (`/data/patterns.json`) and survive redeploys.

Only one agent can be linked to the board at a time: stop the agent on the PC (`pkill -x jarvis-agent`) when the deployed one is running, or they will keep taking the link from each other.

### Run the same image locally

```sh
docker build -t jarvis-agent .
docker run --rm -p 8090:8090 -e JARVIS_BOARD=192.168.0.205 -v jarvis-data:/data jarvis-agent
```

Environment variables (same as the CLI options in `agent/README.md`): `JARVIS_BOARD` (empty = beacon discovery), `JARVIS_LISTEN` (default in the image `0.0.0.0:8090`), `JARVIS_WEB`, `JARVIS_PATTERNS` (default in the image `/data/patterns.json`).
