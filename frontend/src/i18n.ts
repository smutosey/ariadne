import { derived, writable } from 'svelte/store'

type Dictionary = Record<string, string>
const translations = import.meta.glob<Dictionary>('./locales/*.json', { eager:true, import:'default' })
const catalogs = new Map<string,Dictionary>([['en',{}]])
for (const [path, messages] of Object.entries(translations)) {
  const code = path.split('/').pop()!.slice(0, -5)
  catalogs.set(code, messages)
}

const key = 'ariadne.language'
export const languages = [...catalogs.keys()]
function initial() {
  try {
    const saved = localStorage.getItem(key)
    if (saved && catalogs.has(saved)) return saved
  } catch { /* Storage is optional in private windows. */ }
  return 'en'
}
export const language = writable(initial())
export const t = derived(language, code => {
  const messages = catalogs.get(code)!
  return (source:string, values:Record<string,string|number> = {}) => {
    const text = Object.hasOwn(messages, source) ? messages[source] : source
    return text.replace(/\{(\w+)\}/g, (original, name) =>
      Object.hasOwn(values, name) ? String(values[name]) : original)
  }
})
language.subscribe(code => {
  document.documentElement.lang = code
  try { localStorage.setItem(key, code) } catch { /* Use in-memory preference. */ }
})
