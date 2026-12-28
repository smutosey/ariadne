// Mutates LAB only. Use a disposable hybrid Compose instance.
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
  const sim=page.locator('.simulator')
  const tab=name=>page.locator('.tabs').getByRole('button',{name,exact:true}).click()
  const button=name=>sim.getByRole('button',{name,exact:true})
  async function submit(name){
    const [response]=await Promise.all([
      page.waitForResponse(r=>r.url()===base+'/api/projects/LAB/simulator' && r.request().method()==='POST'),
      button(name).click()
    ])
    assert.equal(response.status(),200)
    const result=await response.json()
    assert.equal(result.delivery,'sent')
    await sim.getByRole('status').waitFor()
    return result
  }
  page.setDefaultTimeout(15000)
  page.on('dialog',d=>d.accept())
  await page.goto(base+'/workspace')
  await page.getByLabel('Username').fill('admin')
  await page.getByLabel('Password').fill(password)
  await page.getByRole('button',{name:'Sign in'}).click()
  await page.locator('.picker select').selectOption('LAB')
  await tab('Jira simulator')
  await sim.getByLabel('Summary').fill('VPN unavailable')
  await sim.getByLabel('Description').fill('Synthetic incident')
  await sim.getByLabel('Labels').fill('vpn')
  const created=await submit('Create issue')
  assert(created.key.startsWith('LAB-'))
  await submit('Replay creation')
  await sim.getByLabel('Routing fields').selectOption({index:1})
  await sim.getByLabel('Resolved').check()
  await sim.getByLabel('bob').uncheck()
  const updated=await submit('Save issue')
  assert.equal(updated.version,2)
  await page.screenshot({path:fileURLToPath(new URL('simulator.png',output)),fullPage:true})
  const [response]=await Promise.all([page.waitForResponse(r=>r.url()===base+'/api/projects/LAB/check'),button('Check issue').click()])
  assert.equal((await response.json()).route,'remote')
  await page.setViewportSize({width:390,height:844})
  await tab('Jira simulator')
  await sim.getByText(created.key,{exact:true}).first().click()
  await button('Delete issue').waitFor()
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth))
  await submit('Delete issue')
  console.log('Simulator create, replay, resolve, permission change, check, mobile and delete OK')
} finally {await browser.close()}
