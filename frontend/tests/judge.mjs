// Read-only check on the disposable DESK project from deploy/check_labels.py.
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
  const receive=()=>page.waitForResponse(r=>new URL(r.url()).pathname==='/api/projects/DESK/labels' && r.request().method()==='GET')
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
  await page.locator('.picker select').selectOption('DESK')
  const baseline=await read(()=>button('Data quality').click())
  assert(baseline.qwen_available)
  const pairs=baseline.rows.filter(row=>row.peer)
  assert(pairs.length>0)
  const first=pairs[0]
  await page.locator('.queue button').filter({hasText:first.issue+' ·'}).first().click()
  async function analyze(trigger,rows){
    const done=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/projects/DESK/labels/analyze',{timeout:180000})
    await trigger.click()
    const response=await done
    assert.equal(response.status(),200)
    assert.equal(response.request().method(),'POST')
    const payload=response.request().postDataJSON()
    assert.deepEqual(payload.issues.slice().sort(),rows.map(row=>row.issue).sort())
    assert.equal(payload.snapshot,baseline.snapshot)
    assert.equal(payload.semantic,false)
    const body=await response.json()
    assert.equal(body.snapshot,baseline.snapshot)
    assert.equal(body.results.length,rows.length)
    for(const row of rows)assert(body.results.some(r=>r.issue===row.issue&&r.peer===row.peer.issue))
    const result=page.locator('article .judge [role=status]')
    await result.getByText(/Requested action/).waitFor()
    await result.getByText(/Request object/).waitFor()
    await page.locator('section.labels[aria-busy="false"]').waitFor()
    assert.equal(await page.locator('.queue span').filter({hasText:/Qwen/}).count(),rows.length)
  }
  await analyze(button('Compare pair with Qwen'),[first])
  await analyze(page.getByRole('button',{name:/Review page with Qwen/}),pairs)
  const refreshed=await read(()=>page.locator('.labels').getByRole('button',{name:'Refresh',exact:true}).click())
  assert.equal(refreshed.snapshot,baseline.snapshot)
  assert.equal(await page.locator('article .judge [role=status]').count(),0)
  assert.deepEqual(errors,[])
  console.log('DESK Qwen pair and page analysis, unchanged labels and refresh OK')
} finally { await browser.close() }
