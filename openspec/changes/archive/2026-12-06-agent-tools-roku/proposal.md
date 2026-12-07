# Proposal

## Why

Rhythm patterns can now be recognized, but they only light an indicator in the panel. The user wants Jarvis to *do* things, so the agent will start to have **tools**: integrations with things around the house, each with a set of actions. Patterns become connectable to those actions. The first tool turns a Roku TV on and off.

## What Changes

- **Tools in the agent, defined in Rust:**
  - each tool is code in the agent: an id, a name, the actions it offers, the parameters a connection to it needs (for the Roku TV, the TV's IP) and the extra parameters of a specific action (for "open app", the app);
  - there is no tools file: the set of tools, their actions and their parameters come from the code and are versioned with it;
  - every time an action runs, the result (ok or the error) is reported to every console.
- **First tool, `roku-tv-connection`:**
  - talks to a Roku TV on the local network over Roku's External Control Protocol (HTTP, port 8060);
  - parameter: the TV's IP, typed by hand or picked from a **network search** (SSDP);
  - four actions: **on**, **off**, **toggle** and **open app** (launches an app installed on the TV, picked from the TV's own list of apps);
  - a status check: reachable or not, with the TV's name, model and power state.
- **Patterns connected to tools:**
  - each pattern can have one **connection**: a tool, one of its actions, and that tool's parameters (for example "doble" → Roku TV · toggle · 192.168.0.50);
  - the connection is the description of how the pattern relates to the tool, and it is saved as JSON with the pattern in `patterns.json`; existing pattern files keep loading, with no connection;
  - when the pattern fires, the agent runs the connection's action with its parameters.
- **Console:**
  - each pattern row gets a **connection panel**: a tool selector, an action selector and that tool's parameters (for Roku TV, the IP with a Search button listing the TVs found), plus a Test button and the tool's status;
  - the last action result is shown in the row.
- **Out of scope:**
  - other tools;
  - other Roku commands (volume, keys, text);
  - more than one connection per pattern;
  - running actions from the board itself.

## Capabilities

### New Capabilities
- `agent-tools`: The agent's tools defined in code: their actions and parameters, running actions and reporting results, and connecting rhythm patterns to a tool action with its parameters.
- `roku-tv`: The Roku TV tool: finding a Roku on the network, its status, and the on, off and toggle actions.

### Modified Capabilities
- `web-console`: Adds a connection panel to each pattern row (tool, action, parameters, Search, Test, status and last result).

## Impact

- **Agent:**
  - a new `tools` module (the `Tool` trait, the registry built in code, the action runner) and a `tools/roku.rs` client (SSDP search and ECP over plain std networking, like the board's `/info` fetch);
  - `Pattern` gains an optional `connection` field (serde default, so old files still load);
  - new WebSocket messages for the tools catalog, connections, search, test runs, status and action results.
- **Page:** the connection panel on each pattern row.
- **Firmware and protocol:** none.
- **Network:** the PC sends SSDP multicast on UDP 1900 and HTTP to the TV on port 8060. The TV must allow control from the network ("Control by mobile apps" set to allowed). It must also have fast start enabled for "on" to work from standby.
