import { chromium } from 'playwright-core'
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { mkdirSync } from 'node:fs'

const output = new URL('../../.local/screenshots/', import.meta.url)
mkdirSync(output, {recursive:true})

const base = 'http://127.0.0.1:' + Number(process.env.ARIADNE_LAB_PORT || 8787)
const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--disable-background-networking'] })
const percent = score => (score * 100).toFixed(1) + '%'
try {
  for (const [label, width, height] of [['desktop', 1440, 1000], ['mobile', 390, 844]]) {
    const page = await browser.newPage({ viewport: { width, height }, isMobile: label === 'mobile', hasTouch: label === 'mobile' })
    const errors = []
    page.on('pageerror', e => errors.push(e.message))
    await page.route('**/*', route => {
      if (new URL(route.request().url()).origin === base) return route.continue()
      errors.push('Off-site request')
      return route.abort()
    })
    page.setDefaultTimeout(9000)
    const observe = path => page.waitForResponse(r => r.url() === base + path)
    const [reportResponse, first] = await Promise.all([observe('/api/report'), observe('/api/predict'), page.goto(base)])
    const report = await reportResponse.json()
    const field = page.getByLabel('Summary')
    const button = page.getByRole('button', { name: 'Check route' })
    const decision = page.locator('.decision')
    async function checkResult(response) {
      assert.equal(response.status(), 200)
      const result = await response.json()
      await decision.waitFor({state:'visible'})
      const actual = await decision.innerText()
      assert(actual.includes(percent(result.score)))
      if (result.route) assert(actual.includes(result.route.team))
      assert.equal(await page.locator('li .key').count(), result.similar.length)
      assert.equal(await page.locator('.badge').innerText(), result.decision === 'review' ? 'Human review' : 'Suggested')
      assert(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth))
      return result.decision
    }
    const firstDecision = await checkResult(first)
    assert.equal(await field.inputValue(), report.examples[0].summary)
    assert.equal(await page.locator('tbody tr').count(), report.models.length)
    assert.equal(await page.getByRole('combobox', {name:'Model'}).inputValue(),report.selected)
    await page.evaluate(() => document.fonts.ready)
    assert(await page.evaluate(() => Array.from(document.fonts).some(f => f.family.includes('Inter') && f.status === 'loaded')))
    await page.screenshot({path:fileURLToPath(new URL(label+'.png',output)),fullPage:true})
    const [second] = await Promise.all([observe('/api/predict'), page.getByRole('button',{name:'Next example'}).click()])
    const secondDecision = await checkResult(second)
    assert.equal(await field.inputValue(),report.examples[1 % report.examples.length].summary)
    await field.fill('  ')
    assert(await button.isDisabled())
    assert.equal(await decision.count(),0)
    await field.fill('Не работает')
    await page.getByLabel('Description').fill('')
    const model = report.models.find(m => m.name !== report.selected)?.name ?? report.selected
    await page.getByRole('combobox',{name:'Model',exact:true}).selectOption({value:model})
    const [third] = await Promise.all([observe('/api/predict'),button.click()])
    assert.equal(third.request().postDataJSON().model,model)
    const thirdDecision = await checkResult(third)
    assert.deepEqual(errors,[])
    console.log(label, 'OK', report.models.length, 'models', [firstDecision,secondDecision,thirdDecision])
    await page.close()
  }
} finally {
  await browser.close()
}
