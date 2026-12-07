# Spec Delta

## ADDED Requirements

### Requirement: Pattern connection panel
Each pattern row SHALL have a connection panel to pick a tool (or none) and one of its actions, and to fill in that tool's parameters. For the Roku TV this is the IP, with a Search button listing the TVs found, and for open app the app, with a button listing the TV's apps by name. The panel SHALL have Save and Test buttons, and SHALL show the status of the connected device and the result of the last action. Changes SHALL show in every open tab within 1 second, and errors next to the panel.

#### Scenario: Connect and fire
- **WHEN** the user opens the connection panel of "doble", picks Roku TV · toggle, presses Search, picks the TV found and saves, then claps "doble"
- **THEN** every tab shows "doble" connected to Roku TV · toggle with the TV's status, its indicator lights up, the TV changes power state, and the row shows the action succeeded

#### Scenario: Test shows an error
- **WHEN** the user presses Test and the TV does not answer
- **THEN** the row shows the action failed with the error message

#### Scenario: Disconnect
- **WHEN** the user picks "no tool" and saves
- **THEN** the pattern shows no connection in every tab and only lights its indicator when it fires
