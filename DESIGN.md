# Ariadne interface

Ariadne runs in an internal browser. Design for a dispatcher scanning issues and an administrator switching between projects. Ship fonts, icons and styles with the application. No network request to a design service belongs in the runtime.

## Workspace

Keep project selection and identity visible while navigating. Group pages by task and expose only destinations available to the current role. Keyboard search and sidebar navigation must share the same list and protect edits on exit. Keep the primary action close to the data it changes.

Use a short page title and a single sentence explaining the outcome. Show the difference between a preview and a write at the action itself. Keep technical field IDs in monospace alongside the human label. Distinguish an empty result from a failed request and offer a next step.

## Visual language

Use the local Inter variable font, tabular figures and the tokens in [app.css](frontend/src/app.css). Keep page introductions transparent. In light mode use a warm paper canvas, white work surfaces and dark plum for navigation, the sign-in illustration and code. Use the rose thread in the logo and the selected navigation marker. Keep section icons neutral so they do not compete with actions.

| Purpose | Foreground or fill | Surface |
| --- | --- | --- |
| Primary action | `--on-accent` | `--accent` |
| Selected row | `--ink` with accent marker | `--selected` |
| Navigation | `--rail-text` | `--rail` |
| Confirmation | `--green` | `--success-bg` |
| Review or restriction | `--warning` | `--warning-bg` |
| Failure or mismatch | `--danger` | `--danger-bg` |

Pair every state with text. Keep disabled confirmations neutral and explain any restrictions next to the button. Change foreground and background together without a color fade. Check [text contrast](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) at 4.5:1 for normal text and [non-text contrast](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html) at 3:1 for essential controls and indicators.

Prefer one work surface per task. Separate related sections with spacing and thin rules. Align numeric columns, keep long values accessible and contain horizontal scrolling within tables. At compact heights preserve the account controls and scroll the section list independently.

## Appearance

The initial choice follows the system. The theme control beside the language selector offers System, Light and Dark on sign-in, in the workspace and in the lab. [Theme state](frontend/src/theme.ts) lives in the browser under `ariadne.theme`. Tabs on the same origin share it. A different port has its own preference. The interface still works with in-memory settings if storage is blocked.

Use the same semantic tokens for both palettes. In dark mode, step from the navigation rail to the canvas to a raised work surface. Inset fields have an explicit control outline. Use `--on-accent` for text on a filled action. The rose fill uses dark text in dark mode. The selection marker, icon and label remain visible together.

## Review

Run the [browser suite](frontend/tests/locales.mjs) in both languages. Inspect a laptop viewport, a wide desktop and a narrow browser window. Check focus, Escape, arrow selection, keyboard activation, disabled actions and cancellation with unsaved edits. Use only synthetic examples in screenshots. Verify role visibility and the server permission check independently.
