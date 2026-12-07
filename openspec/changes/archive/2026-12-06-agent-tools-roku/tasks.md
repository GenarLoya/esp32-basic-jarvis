# Tasks

## 1. Tools in code

- [x] 1.1 `agent/src/tools/mod.rs`: `Tool` trait, `ActionDef`, `ParamDef`/`ParamKind::Ipv4`, `Params`, `registry()`, generic parameter validation, catalog JSON; verify unit tests: the catalog lists Roku TV with on/off/toggle and the ip parameter, a valid IPv4 passes, "abc" and a missing parameter are rejected, unknown parameters are dropped
- [x] 1.2 `tools` catalog message on WebSocket connect; verify with a WebSocket client that it arrives with the Roku TV tool

## 2. Roku TV tool

- [x] 2.1 `agent/src/tools/roku.rs`: SSDP discovery, `device_info` (tag extraction), `keypress`, actions on/off/toggle (toggle reads power-mode, falls back to `Power`), 403 message, status mapping; verify unit tests for SSDP response and device-info XML parsing, power-mode mapping and toggle choice, plus an integration test against a fake ECP server on 127.0.0.1 that records the keypress paths for on, off and toggle (from on and from standby) and returns 403 once
- [x] 2.2 Verify with the user's Roku TV from a WebSocket client: search finds it, on/off/toggle work, status shows its name and power state; note the TV settings needed (Control by mobile apps, fast start)

## 3. Pattern connections

- [x] 3.1 `Pattern.connection: Option<Connection>` (serde default, skipped when none), `pat_connect` with registry validation (null disconnects), `connection` in the `patterns` list; verify unit tests: an old file without `connection` loads, a connection round-trips through save/load, an unknown tool/action or invalid IP is rejected and leaves the old connection
- [x] 3.2 Running: fire of a connected pattern and `pat_test` run the action via `spawn_blocking` + 3 s timeout and broadcast `action`; status polling every 10 s per distinct connection and after each run, broadcasting `tool_status` on change; `tool_discover` → `discovered`; verify with the fake ECP server and a WebSocket client: a fire runs the keypress and reports ok in two tabs, an unbound fire runs nothing, a silent server reports a failure within ~3 s while `tel` messages keep arriving, stopping the server flips the status to not reachable within ~10 s

## 3b. Open app

- [x] 3b.1 Per-action parameters (`ActionDef.params`), `ParamKind::AppId`, `choices` in the catalog and `tool_choices` → `choices`; Roku `launch` action and `/query/apps` parsing; verify unit tests: a launch connection needs ip + app, a bad app id is rejected, the apps XML parses, and the fake ECP server records `POST /launch/837` and serves the apps list
- [x] 3b.3 "Trigger when TV off" option on open app (`ParamKind::Bool`, `ParamDef.default` = true, checkbox in the panel); verify unit tests with the fake TV: standby + off → no request and "omitido", standby + on → PowerOn then launch, on + off → launch; an old launch connection without the option validates as true
- [x] 3b.2 Page: render the chosen action's parameters and a "Ver apps" list to pick from; verify with the user: pick YouTube from the TV's list, Probar opens it

## 4. Console

- [x] 4.1 Page: connection summary and ⚙ panel on each pattern row (tool and action selects from the catalog, parameter inputs from the catalog, BUSCAR with the found list and USAR, GUARDAR, PROBAR, status dot, last result, errors); verify with the user: connect "doble" to Roku TV · Alternar by search, PROBAR toggles the TV, clapping "doble" toggles it and the row shows the result, disconnecting stops it, and two tabs stay in sync

## 5. Docs and checks

- [x] 5.1 Update `agent/README.md` (tools defined in code and how to add one, the Roku TV tool and the TV settings it needs, pattern connections in `patterns.json`, new WebSocket messages); verify the documented commands run
- [x] 5.2 Run `cargo test` in `agent/` and `openspec validate agent-tools-roku --strict` and verify both pass

## Workflow follow-up

- Archive the change after the checks pass and the user reviews the result.
