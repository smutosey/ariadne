// Only convert unsaved settings on the local stand.
import {chromium} from 'playwright-core'
import {readFileSync} from 'node:fs'
import assert from 'node:assert/strict'
const browser=await chromium.launch({channel:'chrome',headless:true})
const page=await browser.newPage()
page.setDefaultTimeout(7500)
page.on('dialog',d=>d.accept())
const button=name=>page.getByRole('button',{name,exact:true})
const errors=[]
page.on('pageerror',e=>errors.push(e.name))
try{
  await page.route('**/api/**',route=>{
    const r=route.request()
    if(r.method()==='GET'||/\/(login|logout|yaml)$/.test(new URL(r.url()).pathname))return route.continue()
    errors.push('Unexpected mutation')
    return route.abort()
  })
  await page.goto('http://127.0.0.1:8787/workspace')
  await page.getByLabel('Username').fill('admin')
  await page.getByLabel('Password').fill(readFileSync(0,'utf8').trim()).catch(()=>{throw Error('Missing password input')})
  await button('Sign in').click()
  for(const tab of ['Routing','Automation']){
    await button(tab).click()
    if(tab==='Automation')await page.getByLabel('Task',{exact:true}).selectOption('train')
    await page.locator('details[data-settings-dirty] summary').click()
    await button('Load from form').click()
    const editor=page.getByLabel('Settings YAML')
    await page.waitForFunction(()=>document.querySelector('details[data-settings-dirty] textarea')?.value.includes('enabled:'))
    const text=await editor.inputValue()
    assert(!text.includes('revision:'))
    const changed=tab==='Automation'?text.replace(/timezone:.*/,'timezone: Asia/Novosibirsk'):text.replace(/mode:.*/,'mode: recommend')
    await editor.fill(changed)
    await button('Apply to form').click()
    await page.locator('details[data-settings-dirty=false]').waitFor()
    if(tab==='Automation')assert.equal(await page.getByLabel('Time zone',{exact:true}).inputValue(),'Asia/Novosibirsk')
    else assert.equal(await page.getByRole('combobox',{name:'Mode',exact:true}).inputValue(),'recommend')
    console.log(tab,'YAML to draft OK')
  }
  assert.deepEqual(errors,[])
  await button('Sign out').click()
}finally{await browser.close()}
