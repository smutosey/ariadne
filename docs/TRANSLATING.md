# Translating Ariadne

Ariadne uses English on first launch, independently of browser settings and issue content. Choose a language on the sign-in screen, in the workspace or in the lab. The selection is stored under `ariadne.language` for the current origin. If local storage is unavailable, the language stays active until the page reloads. See [ADR 026](decisions/026-localization.md).

## Add a language

1. Copy [ru.json](../frontend/src/locales/ru.json) to a new UTF-8 JSON file in the same directory. Use a valid language tag such as `de.json` or `pt-BR.json`. The [loader](../frontend/src/i18n.ts) discovers files at build time. English is built in.
2. Keep the keys in English and translate only the string values. Preserve punctuation and case in keys. Keep each named placeholder, such as `{model}` or `{project}`, exactly once. Reorder placeholders to suit your language. Omit a missing translation to show the original English.
3. Keep labels short enough for a phone. Check field labels, prompts, accessibility names and confirmation dialogs. Plain text is escaped by Svelte. No HTML is needed.
4. Keep issue content, project keys, field IDs, route IDs, YAML, model names, token scopes and raw audit details unchanged. Unknown server diagnostics appear in their original language.

## Add a message

In a Svelte component import `{ t }` from `./i18n`. Write `{$t('Check issue')}` or `{$t('Profile saved. Revision {n}.', {n: revision})}`. Add the exact source string to each catalog. Leave identifiers used in conditions, request bodies and option values unchanged.

## Check your work

From the repository root with frontend dependencies installed, run

    npm --prefix frontend run check
    npm --prefix frontend run build
    node frontend/tests/locales.mjs

The [layout test](../frontend/tests/locales.mjs) uses local Chrome and intercepted synthetic API responses. It checks English and Russian at 320, 390, 768 and 1440 pixels. Add your locale and its expected heading to the test when contributing a new language. Check the actual wording in a browser and confirm that changing language preserves unsaved drafts.
