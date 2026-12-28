# Northstar UI probe

This is a standalone design experiment. It does not initialize Jira, Rust or PostgreSQL. Run from this directory with Node.js 22.17.0 and npm 10.9.2, or a compatible environment.

    npm ci --ignore-scripts --no-audit --no-fund
    npm test

The dependency installation requires a registry or a populated cache. For a cached run add --offline to npm ci. The probe opens a temporary loopback HTTP listener for HTMX. It needs no external server.

The shared page loads the 40 route IDs, selects W2 outside the editor, toggles AND to OR and switches that label to Russian. The test checks the label and verifies that the route selection survived. React, Vue and Svelte use local component state. HTMX requests two HTML fragments from a Node stub. There is no Askama rendering in this probe.

Columns are JavaScript bytes before and after gzip level 9 and the number of fragment requests. HTMX uses its distributed minified file. Client variants use a single Vite production chunk per variant. HTML, CSS, HTTP headers and component build tools are excluded. This isolates a minimal control, not a full editor. Vite transpiles these samples without a separate type check.

The harness uses jsdom with an XPath default result type and a CSS.escape shim limited to the fixture's simple IDs. No browser timing, keyboard accessibility or UI layout is measured. The separate [nested rule fixture](nested-rule.json) describes the next pilot. It is not accepted by the current v1 profile loader design.
