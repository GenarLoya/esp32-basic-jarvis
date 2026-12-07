# roku-tv Specification

## Purpose

The Roku TV tool lets Jarvis control a Roku TV on the local network through Roku's External Control Protocol: find the TV, check its status, and turn it on, off or toggle it.

## Requirements

### Requirement: Finding a Roku TV
The Roku TV tool SHALL take the TV's IP (an IPv4 address) as its parameter. On request it SHALL search the local network for Roku devices and report, within 3 seconds, each one found with its IP, name and model, so the user can pick one instead of typing the IP.

#### Scenario: Search finds the TV
- **GIVEN** a Roku TV on the same network that allows control from the network
- **WHEN** the user searches
- **THEN** within 3 seconds the TV is listed with its IP and name, and picking it fills the connection's IP

#### Scenario: Nothing found
- **WHEN** the user searches and no Roku answers
- **THEN** after 3 seconds the console is told that no Roku was found

### Requirement: Roku TV status
For every TV IP used by a pattern connection, the agent SHALL check the TV about every 10 seconds and after every action on it, and report whether it is reachable and, if so, its name, model and power state (on, standby or unknown).

#### Scenario: TV reachable
- **GIVEN** a connection to a TV that is on
- **WHEN** its status is checked
- **THEN** it shows the TV as reachable, with its name, model and power state "on"

#### Scenario: TV unplugged
- **WHEN** the TV stops answering
- **THEN** within about 10 seconds its status shows it as not reachable

### Requirement: Power actions
The tool SHALL offer the actions on, off and toggle. "on" SHALL send the TV the power-on command and "off" the power-off command. "toggle" SHALL read the TV's power state and send the opposite command, or, if the state cannot be read, the TV's power toggle key. When the TV refuses control, the error SHALL name the TV setting that allows it.

#### Scenario: On and off
- **GIVEN** a reachable TV in standby
- **WHEN** "on" runs and later "off" runs
- **THEN** the TV turns on and then goes back to standby, and both runs are reported as succeeded

#### Scenario: Toggle
- **GIVEN** a reachable TV that is on
- **WHEN** "toggle" runs
- **THEN** the TV goes to standby

#### Scenario: Control not allowed
- **WHEN** an action runs and the TV refuses network control
- **THEN** it fails with a message telling the user to allow control by mobile apps on the TV

### Requirement: Opening an app
The tool SHALL offer an "open app" action with an app parameter (the Roku app id) and a "trigger when TV off" option, on by default. If the TV is in standby, it SHALL turn it on first when the option is on, or skip the run (reported as skipped) when off. Otherwise it SHALL launch the app and report success or the TV's error. On request, the tool SHALL read the list of apps installed on the TV (id and name) so the user can pick the app instead of typing its id.

#### Scenario: Pick and open an app
- **GIVEN** a connection with the TV's IP and the action open app
- **WHEN** the user asks for the TV's apps, picks "YouTube", saves, and the pattern fires
- **THEN** the TV opens YouTube and the run is reported as succeeded

#### Scenario: TV off and option off
- **GIVEN** an open app connection with "trigger when TV off" turned off, and the TV in standby
- **WHEN** the pattern fires
- **THEN** nothing is sent to the TV and the run is reported as skipped because the TV is off

#### Scenario: TV off and option on
- **GIVEN** an open app connection with "trigger when TV off" on, and the TV in standby
- **WHEN** the pattern fires
- **THEN** the TV is turned on and then opens the app

#### Scenario: Apps of an unreachable TV
- **WHEN** the user asks for the apps and the TV does not answer
- **THEN** within 3 seconds the console shows that the TV did not answer
