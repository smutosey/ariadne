// Mutates LAB. Run after deploy/check_processing.py on a disposable hybrid installation.
import {chromium} from 'playwright-core'
import assert from 'node:assert/strict'
import {mkdirSync} from 'node:fs'
import {fileURLToPath} from 'node:url'

const password=process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
assert(password)
const base='http://127.0.0.1:'+Number(process.env.ARIADNE_TEST_PORT||8787)
const browser=await chromium.launch({channel:'chrome',headless:true})
try {
  const page=await browser.newPage({viewport:{width:1440,height:1000}})
  const output=new URL('../../.local/screenshots/',import.meta.url)
  mkdirSync(output,{recursive:true})
  const panel=page.locator('.processing')
  const button=name=>panel.getByRole('button',{name,exact:true})
  const tab=()=>page.locator('.tabs').getByRole('button',{name:'Processing',exact:true}).click()
  const path=base+'/api/projects/LAB/'
  const call=async(body)=>{
    const response=await page.request.post(path+'simulator',{headers:{'X-Ariadne':'1'},data:body})
    assert.equal(response.status(),200)
    return response.json()
  }
  async function refresh(){
    const [r]=await Promise.all([page.waitForResponse(r=>r.url()===path+'processing'),button('Refresh').click()])
    assert.equal(r.status(),200)
    return r.json()
  }
  page.setDefaultTimeout(15000)
  await page.goto(base+'/workspace')
  await page.getByLabel('Username').fill('admin')
  await page.getByLabel('Password').fill(password)
  await page.getByRole('button',{name:'Sign in'}).click()
  await tab()
  await panel.getByLabel('Comparison').selectOption('mismatch')
  await panel.locator('details[data-issue="STD-107"] summary').click()
  const history=await panel.locator('details[open] .event b').allTextContents()
  assert(history.some(value=>/network\s*→\s*billing/.test(value)))
  await page.screenshot({path:fileURLToPath(new URL('processing.png',output)),fullPage:true})
  await page.locator('.picker select').selectOption('LAB')
  const toggle=panel.getByRole('switch',{name:'Track new issues'})
  await panel.locator('[data-issue="LAB-101"]').waitFor()
  if(await toggle.isChecked()){
    await toggle.click()
    await page.locator('.processing[aria-busy="false"] input[role="switch"]:not(:checked)').waitFor()
  }
  assert(!await toggle.isChecked())
  await toggle.click()
  await page.locator('.processing[aria-busy="false"] input[role="switch"]:checked').waitFor()
  assert(await toggle.isChecked())
  const created=await call({action:'create',summary:'Synthetic service interruption',labels:['vpn'],readable:false})
  const find=async state=>{
    for(let i=0;i<35;i++){
      const data=await refresh()
      if(data.items.some(r=>r.issue===created.key&&r.state===state)) return
      await page.waitForTimeout(500)
    }
    throw Error('Job failed to enter '+state)
  }
  await find('failed')
  await panel.getByLabel('Queue status').selectOption('failed')
  await panel.getByLabel('Issue key').fill(created.key)
  await panel.locator('details summary').click()
  await call({action:'update',key:created.key,version:1,readable:true})
  const priority=panel.getByLabel('Queue priority')
  assert.equal(await priority.inputValue(),'1')
  const [adjusted]=await Promise.all([page.waitForResponse(r=>r.url()===path+'processing/priority'),priority.selectOption('2')])
  assert.equal(adjusted.status(),200)
  const updated=await refresh()
  assert.equal(updated.items.find(row=>row.issue===created.key).priority,2)
  const [retry]=await Promise.all([page.waitForResponse(r=>r.url()===path+'processing/retry'),button('Retry job').click()])
  assert.equal(retry.status(),200)
  await panel.getByLabel('Queue status').selectOption('')
  await find('completed')
  await panel.getByLabel('Issue key').fill(created.key)
  await page.setViewportSize({width:390,height:844})
  assert.equal(await panel.locator('details').count(),1)
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth))
  console.log('Shadow enrollment, history, filters, recovery and mobile check OK')
} finally {await browser.close()}
