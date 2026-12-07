# Design

## Context

- **Agent:** `main.rs` holds `Shared` (state, `events` broadcast, `Mutex<patterns::Engine>`). `publish_pattern_events` turns engine events into WebSocket messages, and `fetch_info` in `link.rs` already does HTTP with plain std `TcpStream` from `spawn_blocking`.
- **Patterns:** `patterns.rs` stores `Pattern {id, name, enabled, gaps_ms, tolerance}` in `patterns.json` (gitignored) with an atomic save. Fires come out as `Event::Fire {id, count}`.
- **Roku ECP:**
  - Discovery is SSDP: the client sends `M-SEARCH` with `ST: roku:ecp` to `239.255.255.250:1900`, and each Roku answers by unicast with `LOCATION: http://<ip>:8060/`.
  - Commands are `POST /keypress/<key>` with an empty body. The keys used here are `PowerOn`, `PowerOff` and `Power`, which exist on Roku TVs.
  - `GET /query/device-info` returns XML with `friendly-device-name`, `model-name` and `power-mode` (`PowerOn`, `DisplayOff`, `Ready`, `Headless`…).
  - Recent Roku OS needs *Control by mobile apps → Network access* to allow it, or it answers 403.

## Goals / Non-Goals

**Goals:**
- **Tools are code.** Adding a tool means one Rust module registered in one place. Its actions and parameters are declared there, the page renders their parameters from the catalog, and nothing about a tool lives in a data file.
- **Data stays with the patterns.** The only data is the *connection*: which tool, which action and which parameter values a pattern uses, stored with the pattern.
- **No new crates.** SSDP and HTTP stay on std networking, as `fetch_info` does.
- **Actions never block** telemetry or pattern detection.

**Non-Goals:**
- Retries or queues. An action runs once, and its result is reported.
- Shared device settings across patterns. Each connection carries its own IP; two patterns aimed at the same TV both hold the IP.

## Decisions

### D1. Tool abstraction (`agent/src/tools/mod.rs`)
- **Trait:**
  ```rust
  pub struct ActionDef { pub id: &'static str, pub name: &'static str, pub params: &'static [ParamDef] } // extra params of this action
  pub struct ParamDef  { pub id: &'static str, pub label: &'static str, pub kind: ParamKind, pub choices: bool } // ParamKind::Ipv4 | AppId
  pub trait Tool: Send + Sync {
      fn id(&self) -> &'static str;             // "roku-tv-connection"
      fn name(&self) -> &'static str;           // "Roku TV"
      fn actions(&self) -> &'static [ActionDef]; // on/Encender, off/Apagar, toggle/Alternar
      fn params(&self) -> &'static [ParamDef];   // ip/IP de la TV
      fn run(&self, action: &str, params: &Params) -> Result<String, String>; // blocking
      fn status(&self, params: &Params) -> Option<serde_json::Value> { None }  // blocking, optional
      fn discover(&self) -> Option<Vec<serde_json::Value>> { None }            // blocking, optional
      fn choices(&self, param: &str, params: &Params) -> Result<Vec<serde_json::Value>, String>; // blocking, e.g. the TV's apps
  }
  ```
- **Registry:** `pub fn registry() -> Vec<Box<dyn Tool>>` lists the tools in code. It is built once and held in `Shared` as `Arc<[Box<dyn Tool>]>`; it is immutable, so no lock is needed.
- **Parameter validation:** done generically from `ParamDef.kind`, so tools don't repeat it. `ParamDef.default` fills a missing value (e.g. `when_off` = `true`, so connections saved before the option existed keep working); a `Bool` is stored as `true`/`false` and shown as a checkbox. An `Ipv4` value must parse as `Ipv4Addr`; an `AppId` must be 1–64 characters from `[A-Za-z0-9._-]`. A connection needs the tool's params plus the chosen action's params.
- **Choices:** a parameter with `choices: true` can be filled from a list read from the device (`tool_choices {tool, param, params}` → `{"t":"choices","tool","param","items":[{value,label}]}`), e.g. the Roku's apps from `GET /query/apps` (`<app id="837" …>YouTube</app>`).
- **Alternative rejected:** an enum of tools. Every new tool would touch every match; the trait keeps each tool in its own module.

### D2. Connections stored with patterns
- **Field:** `Pattern` gains `connection: Option<Connection>`, where `Connection { tool: String, action: String, params: BTreeMap<String, String> }`. It uses `#[serde(default, skip_serializing_if = "Option::is_none")]`, so old files load and unconnected patterns save as before.
- **File:** it lives in `patterns.json`, written by the existing atomic save. No other file is added.
- **`pat_connect {id, connection | null}`:**
  - it is validated against the registry: the tool and action must exist, every declared parameter must be present and valid, and unknown parameters are dropped;
  - errors return `{"t":"error","msg"}` and leave the stored connection as it was;
  - `null` disconnects.
- **Firing:** in `publish_pattern_events`, an `Event::Fire` whose pattern has a connection calls `run_connection(pattern_id, Trigger::Fire)`. Recording already suppresses fires, so it also suppresses actions.
- **Stale connections:** a stored connection whose tool or action no longer exists in code is kept, shown as "unknown tool", and fails when run.

### D3. Running and reporting
- **`run_connection(id, trigger)`:**
  - it clones the connection, then runs `tool.run(action, params)` inside `spawn_blocking` wrapped in `tokio::time::timeout(3 s)`; each socket also has its own timeouts;
  - it broadcasts `{"t":"action","id","tool","action","trigger":"fire"|"test","ok","msg","at"}`;
  - after the run, it triggers a status check for that connection.
- **Concurrency:** runs are independent tasks. A fire while a test is running simply runs too, since Roku keypresses are idempotent enough.

### D4. Roku client (`agent/src/tools/roku.rs`)
- **`discover()`:**
  - binds a UDP socket, sends `M-SEARCH` twice (UDP can drop a packet), and collects every distinct `LOCATION` for 2.5 s;
  - for each, it fetches `device-info` for the name and model;
  - result: `[{ip, name, model}]`.
- **`device_info(ip)`:** `GET /query/device-info` over `TcpStream` with 1.5 s timeouts. The three flat fields are read by tag extraction (`<tag>…</tag>`), with no XML crate.
- **`keypress(ip, key)`:** `POST /keypress/<key>` with `Content-Length: 0`. A 200 means success; a 403 maps to "la TV rechaza el control: activa Control por aplicaciones móviles → Acceso a la red"; anything else is reported with its status.
- **Actions:**
  - `on` → `PowerOn`, `off` → `PowerOff`;
  - `toggle` → `device_info`: if `power-mode` is `PowerOn`, it sends `PowerOff`, otherwise `PowerOn`; if `device_info` fails, it sends `Power`;
  - `launch` ("Abrir app", params `app` and `when_off`) → `POST /launch/<app>`; any 2xx is success. It first reads `power-mode`: in standby, `when_off = false` skips the run (Ok with "omitido"), and `when_off = true` sends `PowerOn`, waits 0.8 s, then launches. If the state can't be read, it launches anyway.
- **Apps:** `GET /query/apps`, parsed by scanning `<app id="…"…>name</app>` elements.
- **Status:** `{reachable, name, model, power: "on|standby|unknown"}`. `DisplayOff`, `Ready` and `Headless` map to standby.

### D5. Status polling
- **Polling:** a task polls every 10 s, for every distinct `(tool, params)` among the stored connections whose tool has `status`, and also right after each run.
- **Messages:** results are kept in a map and broadcast as `{"t":"tool_status","tool","params","status"}` only when they change. The page shows the status on every row whose connection matches.

### D6. WebSocket messages
- **Agent → page:**
  - `{"t":"tools","list":[{id,name,actions:[{id,name}],params:[{id,label,kind}],discover:bool}]}`, on connect;
  - `patterns` list items gain `connection: {tool,action,params} | null`;
  - `action`, `tool_status` (above) and `{"t":"discovered","tool","items":[...]}`.
- **Page → agent:**
  - `{"t":"pat_connect","id","connection"}`;
  - `{"t":"pat_test","id"}`, which runs the stored connection;
  - `{"t":"tool_discover","tool"}`.

### D7. Page
- **Collapsed row:** each pattern row gets a connection summary ("→ Roku TV · Alternar", or "sin conexión") with a ⚙ button and a small status dot.
- **⚙ panel:**
  - a tool `<select>` ("— ninguna —" plus the catalog), then an action `<select>` from the chosen tool;
  - one input per parameter, rendered from the catalog's `params`, plus BUSCAR when the tool has `discover`, which lists the TVs found, each with USAR to fill the IP;
  - GUARDAR, PROBAR, the device status and a last-result line ("✓ Alternar · 21:04:10" or "✗ …").
- **Rendering:** the panel renders from the catalog, so a new tool needs no page change unless it wants a custom widget.

## Risks / Trade-offs

- [**PowerOn does nothing from deep standby when fast start is off** (the TV's network is down)] → Document it in the README. The status shows "no responde".
- [**Roku OS blocks ECP by default** on newer firmware (403)] → A clear error message that names the setting.
- [**SSDP multicast may be filtered**, or the PC has two interfaces on the same /24 (the earlier ARP flux)] → Typing the IP by hand always works, and the search is only a convenience.
- [**The IP is repeated in every connection to the same TV**] → Accepted for now; the Search button makes it cheap. A shared "device" could come later if more tools need it.
- [**A pattern fires by mistake and turns the TV off**] → The pattern needs 2 or more hits with exact timing. Users can disable the pattern or disconnect it.

## Migration Plan

- Restart the agent. `patterns.json` loads unchanged, with no connections.
- Rolling back: an older agent ignores the unknown `connection` field (serde ignores unknown fields by default; `patterns.rs` does not use `deny_unknown_fields`), and a later save drops it.
