// Disposable synthetic workspace only. Resets one STD label and discards any candidate.
import {chromium} from 'playwright-core'
import assert from 'node:assert/strict'

const password=process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
assert(password && Number(process.env.ARIADNE_TEST_PORT)>10000)
const base='http://127.0.0.1:'+Number(process.env.ARIADNE_TEST_PORT)
const browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL||'chrome',headless:true})
try {
  const page=await browser.newPage({viewport:{width:1440,height:940}})
  const errors=[]
  page.on('pageerror',e=>errors.push(e.name))
  const button=name=>page.getByRole('button',{name,exact:true})
  const receive=()=>page.waitForResponse(r=>new URL(r.url()).pathname==='/api/projects/STD/labels' && r.request().method()==='GET')
  async function read(trigger){
    const done=receive()
    await trigger()
    const result=await done
    assert.equal(result.status(),200)
    const body=await result.json()
    await page.locator('section.labels[aria-busy="false"]').waitFor()
    return body
  }
  await page.goto(base+'/workspace')
  await page.getByLabel('Username').fill('admin')
  await page.getByLabel('Password').fill(password)
  await button('Sign in').click()
  await page.locator('.picker select').selectOption('STD')
  await read(()=>button('Data quality').click())
  const queue=page.getByLabel('Label queue')
  const baseline=await read(()=>queue.selectOption('all'))
  const sample=baseline.rows.find(r=>r.split==='train' && !r.action)
  assert(sample)
  const validation=baseline.rows.find(r=>r.split==='validation')
  if(validation){
    await page.locator('.queue button').filter({hasText:validation.issue+' ·'}).first().click()
    assert.equal(await button('Approve label').count(),0)
  }
  await page.getByLabel('Issue key or prefix').fill(sample.issue)
  await read(()=>page.getByLabel('Issue key or prefix').press('Enter'))
  await page.locator('.queue button').filter({hasText:sample.issue+' ·'}).first().click()
  const current=report=>report.rows.find(r=>r.issue===sample.issue)
  const act=label=>read(()=>button(label).click())
  const approved=await act('Approve label')
  assert.equal(approved.version,baseline.version+1)
  assert.equal(current(approved).action,'approve')
  await page.getByLabel('Replacement route').selectOption({index:1})
  const corrected=await act('Correct label')
  assert.equal(current(corrected).action,'correct')
  assert.notEqual(current(corrected).route,sample.route)
  assert.notEqual(corrected.dataset_id,baseline.dataset_id)
  const held=await act('Quarantine')
  assert.equal(held.quarantined,baseline.quarantined+1)
  const result=await read(()=>queue.selectOption('quarantine'))
  assert.equal(current(result).action,'quarantine')
  const undone=await act('Reset decision')
  assert.equal(undone.dataset_id,baseline.dataset_id)
  assert.equal(undone.version,baseline.version+4)
  assert.equal(undone.quarantined,baseline.quarantined)
  await page.getByLabel('Issue key or prefix').fill('')
  await read(()=>queue.selectOption('all'))
  await page.locator('.labels details summary').click()
  const lexical=page.getByLabel('Word similarity threshold')
  const e5=page.getByLabel('E5 similarity threshold')
  const saveSettings=()=>act('Save scan settings')
  await lexical.fill('0.87')
  await e5.fill('0.95')
  const policy=(await saveSettings()).policy
  assert(Math.abs(policy.lexical-0.87)<0.00001 && Math.abs(policy.semantic-0.95)<0.00001)
  await lexical.fill(String(baseline.policy.lexical))
  await e5.fill(String(baseline.policy.semantic))
  await saveSettings()
  const pair=baseline.rows.filter(r=>r.split==='train' && !r.action && r.original===sample.original).slice(0,2)
  assert.equal(pair.length,2)
  if(validation)assert(await page.getByLabel('Select issue '+validation.issue,{exact:true}).isDisabled())
  async function bulk(action){
    for(const row of pair) await page.getByLabel('Select issue '+row.issue,{exact:true}).check()
    await page.getByLabel('Batch decision').selectOption(action)
    if(action==='correct')await page.getByLabel('Replacement route').selectOption({index:1})
    const after=await act('Apply to selected')
    for(const row of pair)assert.equal(after.rows.find(r=>r.issue===row.issue).action,action==='reset'?null:action)
    return after
  }
  await bulk('approve')
  await bulk('correct')
  assert.equal((await bulk('quarantine')).quarantined,baseline.quarantined+2)
  assert.equal((await bulk('reset')).dataset_id,baseline.dataset_id)
  await page.setViewportSize({width:320,height:844})
  await page.locator('.language button[lang="ru"]').click()
  await page.getByRole('heading',{name:'Проверка разметки'}).waitFor()
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  assert.deepEqual(errors,[])
  console.log('STD label approval, correction, quarantine, reset and mobile RU layout OK')
} finally { await browser.close() }
