// Read-only smoke test for the STD simulator. Run against a disposable Compose stack.
import assert from 'node:assert/strict'
import {chromium} from 'playwright-core'

const password=process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
assert(password)
const base='http://127.0.0.1:'+Number(process.env.ARIADNE_TEST_PORT||8787)
const browser=await chromium.launch({channel:'chrome',headless:true})
try {
  const page=await browser.newPage({viewport:{width:1440,height:1000}})
  const errors=[]
  page.on('pageerror',e=>errors.push(e.name))
  page.setDefaultTimeout(15000)
  const panel=page.locator('.analytics')
  const overview=panel.locator('.overview')
  const chart=overview.locator('.chart button')
  async function check(days,action){
    const [response]=await Promise.all([
      page.waitForResponse(r=>r.url()===base+'/api/projects/STD/analytics?days='+days),
      action()
    ])
    assert.equal(response.status(),200)
    const data=await response.json()
    await overview.locator('.chart button').nth(days-1).waitFor()
    await overview.getByRole('button',{name:days+' days',pressed:true}).waitFor()
    assert.equal(await chart.count(),days)
    assert.equal(await overview.locator('.figures strong').first().textContent(),String(data.summary.total))
    assert.equal(await panel.locator('.versions tbody tr').count(),data.versions.length)
    assert.equal(await panel.locator('.distribution tbody tr').count(),data.routes.length)
    if(data.summary.confirmed){
      const cells=await panel.locator('.matrix tbody td').allTextContents()
      assert.equal(cells.reduce((sum,n)=>sum+Number(n),0),data.summary.confirmed)
    }else{
      await panel.getByText('No confirmed routes in this period.').waitFor()
    }
    await overview.getByRole('combobox').selectOption('accuracy')
    await chart.first().focus()
    await overview.locator('.detail').getByText(data.from,{exact:true}).waitFor()
    await overview.getByRole('combobox').selectOption('automation_rate')
    return data
  }
  await page.goto(base+'/workspace')
  await page.getByLabel('Username').fill('admin')
  await page.getByLabel('Password').fill(password)
  await page.getByRole('button',{name:'Sign in'}).click()
  await page.locator('.picker select').selectOption('STD')
  await check(30,()=>page.locator('.tabs').getByRole('button',{name:'Analytics'}).click())
  await check(7,()=>overview.getByRole('button',{name:'7 days'}).click())
  const report=await check(90,()=>overview.getByRole('button',{name:'90 days'}).click())
  await page.setViewportSize({width:390,height:844})
  await page.locator('.language button[lang="ru"]').click()
  await overview.getByRole('button',{name:'90 дней'}).waitFor()
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth))
  await page.route('**/projects/STD/analytics?days=90',route=>route.fulfill({
    json:{unavailable:true,health:report.health}
  }))
  await overview.locator('button.link').click()
  await overview.getByRole('alert').waitFor()
  assert.equal(await chart.count(),0)
  assert.deepEqual(errors,[])
  console.log('Analytics periods, daily breakdown, matrix totals, mobile layout and simulator outage OK')
} finally {
  await browser.close()
}
