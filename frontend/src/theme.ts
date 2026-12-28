import { get, writable } from 'svelte/store'

const themeKey='ariadne.theme'
const system=window.matchMedia('(prefers-color-scheme: dark)')
export const options=['system','light','dark'] as const
type Theme=typeof options[number]
const valid=(value?:string|null):Theme=>value==='light'||value==='dark'?value:'system'
export const choice=writable<Theme>(valid(document.documentElement.dataset.theme))
function applyTheme(mode:Theme){
  const dark=mode==='dark'||(mode==='system'&&system.matches)
  const element=document.documentElement
  element.dataset.theme=dark?'dark':'light'
  element.style.colorScheme=element.dataset.theme
  document.querySelector('meta[name=theme-color]')?.setAttribute('content',dark?'#151219':'#261e26')
}
choice.subscribe(applyTheme)
system.addEventListener('change',()=>applyTheme(get(choice)))
window.addEventListener('storage',event=>{
  if(event.storageArea===localStorage&&(event.key===themeKey||event.key===null))choice.set(valid(event.newValue))
})
export function setTheme(value:string){
  const mode=valid(value)
  choice.set(mode)
  try { localStorage.setItem(themeKey,mode) } catch { /* Keep the choice in memory. */ }
}
