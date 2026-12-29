// Mutates STD. Use only a disposable Compose deployment with Qwen enabled.
import { chromium } from 'playwright-core'
import assert from 'node:assert/strict'
import { mkdirSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const password = process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
assert(password)
const base = 'http://127.0.0.1:' + Number(process.env.ARIADNE_TEST_PORT || 8787)
const browser = await chromium.launch({channel:'chrome',headless:true})
try {
  const page = await browser.newPage({viewport:{width:1440,height:1000}})
  page.setDefaultTimeout(20000)
  page.on('dialog', d=>d.accept())
  const button = name=>page.getByRole('button',{name,exact:true})
  const tab = name=>page.locator('.tabs').getByText(name,{exact:true}).click()
  async function submit(action,control) {
    const [response]=await Promise.all([
      page.waitForResponse(r=>r.url()===base+'/api/projects/STD/'+action && r.request().method()==='POST',{timeout:180000}),
      control.click()
    ])
    assert.equal(response.status(),200,action)
    return response.json()
  }
  await page.goto(base+'/workspace')
  await page.getByLabel('Username').fill('admin')
  await page.getByLabel('Password').fill(password)
  await button('Sign in').click()
  await tab('Models')
  assert(await page.locator('#model-basic').isChecked())
  const cpu=await submit('train',button('Train models'))
  assert.equal(cpu.qwen,'ready')
  assert(!cpu.models.some(m=>m.name===cpu.qwen_name))
  const baseline=await submit('activate',button('Activate').first())
  await page.locator('#model-qwen').check()
  const comparison=await submit('train',button('Train models'))
  assert.equal(comparison.model,baseline.model)
  const tuned=process.env.ARIADNE_TEST_LORA==='1'
  if (tuned) {
    assert.equal(comparison.lora,'ready')
    assert(comparison.models.some(m=>m.name===comparison.qwen_name))
    assert(comparison.models.some(m=>m.name===comparison.lora_name && /^[a-f0-9]{64}$/.test(m.adapter_sha256)))
  }
  const name=tuned?comparison.lora_name:comparison.qwen_name
  assert(comparison.models.some(m=>m.name===name))
  const row=page.locator('tbody tr').filter({has:page.getByText(name,{exact:true})})
  const activated=await submit('activate',row.getByRole('button',{name:'Activate'}))
  assert.equal(activated.model,name)
  await row.getByText('Active',{exact:true}).waitFor()
  const output=new URL('../../.local/screenshots/',import.meta.url)
  mkdirSync(output,{recursive:true})
  await page.screenshot({path:fileURLToPath(new URL(tuned?'lora-models.png':'qwen-models.png',output)),fullPage:true})
  await page.reload()
  await page.getByText(name,{exact:true}).first().waitFor()
  await page.getByLabel('Issue key').fill('STD-102')
  const decision=await submit('check',page.locator('form button[type=submit]'))
  assert.equal(decision.reason,'model_match')
  assert.equal(decision.route,'billing')
  await tab('Models')
  const restored=await submit('rollback',button('Roll back'))
  assert.equal(restored.model,baseline.model)
  console.log('CPU only, Qwen validation, activation, reload, prediction and rollback OK')
} finally { await browser.close() }
