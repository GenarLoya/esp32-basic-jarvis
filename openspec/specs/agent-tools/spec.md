# agent-tools Specification

## Purpose

Lets the agent act on the world through tools: integrations defined in the agent's code, each with a set of actions and the parameters a connection needs, which rhythm patterns can be connected to.

## Requirements

### Requirement: Tools defined in code
The agent's tools SHALL be defined in its code, not loaded from a file: each with a stable id, a display name, its actions (each with an id, a display name and any extra parameters of its own) and the parameters every connection needs (each with an id, a label and a validation rule). A parameter MAY offer a list of choices read from the device. The agent SHALL report this catalog to every console when it connects.

#### Scenario: Catalog on connect
- **WHEN** a console connects to the agent
- **THEN** it receives the tools catalog, including the Roku TV tool with the actions on, off, toggle and open app, an IP parameter, and an app parameter on open app

### Requirement: Pattern connections
Each rhythm pattern SHALL have at most one connection: a tool, one of its actions and values for that tool's parameters. It SHALL be saved as JSON with the pattern and shared with every console. A connection with an unknown tool or action, or an invalid parameter, SHALL be rejected with an error and leave the saved one unchanged. Pattern files without connections SHALL still load.

#### Scenario: Connection survives a restart
- **WHEN** the user connects "doble" to Roku TV · toggle with IP 192.168.0.50 and the agent is restarted
- **THEN** "doble" still has that connection

#### Scenario: Invalid parameter
- **WHEN** the user sets the Roku TV IP of a connection to "abc"
- **THEN** it is rejected with an error and the previous connection is kept

#### Scenario: Old patterns file
- **WHEN** the agent loads a patterns file saved before connections existed
- **THEN** every pattern is listed with no connection and keeps its rhythm, name and enabled flag

### Requirement: Running actions
When a connected pattern fires, or the user tests a connection, the agent SHALL run its action with its parameters without blocking telemetry, pattern detection or the console, giving up after 3 seconds. Every run SHALL be reported to every console with the pattern, the tool, the action, the trigger (fire or test), and success or the error message.

#### Scenario: Pattern turns the TV on and off
- **GIVEN** "doble" connected to Roku TV · toggle
- **WHEN** "doble" fires
- **THEN** the agent sends the toggle to the TV and every console is told the result for "doble"

#### Scenario: Not connected
- **GIVEN** a pattern with no connection
- **WHEN** it fires
- **THEN** only its indicator lights up and no action runs

#### Scenario: Tool not reachable
- **WHEN** an action runs and the device does not answer
- **THEN** within 3 seconds every console is told the action failed, with a message saying the device did not answer, and telemetry keeps flowing
