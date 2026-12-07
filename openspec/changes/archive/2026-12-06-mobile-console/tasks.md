# Tasks

## 1. Layout

- [x] 1.1 Pattern rows: named cells and a `@media (max-width: 720px)` grid with areas (lamp/name/switch · rhythm · stats/connection/actions); connection panel fields stacked full width; verify with headless Chromium at 320, 390 and 1200 px: `scrollWidth == clientWidth`, every row cell lies inside its card, and at 1200 px each row is one line
- [x] 1.2 Touch and small screens: 40 px min height for buttons/selects/inputs on narrow screens, hide shortcut hints with `@media (hover: none)`, header pills wrap, smaller graph height, board address row wraps; verify with headless Chromium (mobile emulation) screenshots at 390 px and no horizontal scroll at 320 px

## 2. Checks

- [x] 2.1 Verify with the user on their phone over the LAN (http://<PC IP>:8090): no sideways scroll, patterns and the connection panel usable by touch
- [x] 2.2 Run `openspec validate mobile-console --strict` and verify it passes

## Workflow follow-up

- Archive the change after the checks pass and the user reviews the result.
