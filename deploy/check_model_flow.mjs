// Run with a fresh disposable STD simulator, manual activation and local Qwen.
// Replaces STD models and creates a temporary viewer. Requires frontend dependencies.
import assert from 'node:assert/strict'
import { randomBytes } from 'node:crypto'
import { createRequire } from 'node:module'
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const { chromium } = createRequire(new URL('../frontend/package.json', import.meta.url))('playwright-core')
const port = Number(process.env.ARIADNE_TEST_PORT)
const password = process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
assert(Number.isInteger(port) && port > 10000 && port <= 65535 && password)
const base = 'http://127.0.0.1:' + port
const project = base + '/api/projects/STD'
const headers = { 'X-Ariadne': '1' }
const output = fileURLToPath(new URL('../.local/screenshots/model-flow/', import.meta.url))
const browser = await chromium.launch({ channel: 'chrome', headless: true })
const errors = []
const button = (scope, name) => scope.getByRole('button', { name, exact: true })

async function login(user, secret) {
  const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } })
  page.setDefaultTimeout(15000)
  page.on('pageerror', e => errors.push(e.name))
  await page.goto(base + '/workspace')
  await page.getByLabel('Username').fill(user)
  await page.getByLabel('Password').fill(secret)
  await button(page, 'Sign in').click()
  await models(page)
  return page
}

async function models(page) {
  const picker = page.locator('.picker select')
  await picker.waitFor()
  if (await picker.inputValue() !== 'STD') await picker.selectOption('STD')
  await button(page.locator('.tabs'), 'Models').click()
  await page.locator('#model-compare').waitFor()
}

async function layout(page, lang, theme, width, name) {
  await page.setViewportSize({ width, height: 880 })
  await page.locator('.language button[lang="' + lang + '"]').click()
  await page.locator('[data-theme-picker]').selectOption(theme)
  await page.evaluate(() => document.fonts.ready)
  assert.equal(await page.locator('html').getAttribute('lang'), lang)
  assert.equal(await page.locator('html').getAttribute('data-theme'), theme)
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), name + ' overflow')
  mkdirSync(output, { recursive: true })
  await page.screenshot({ fullPage: true, path: join(output, name + '.png') })
}

async function submit(page, action, control, status = 200) {
  const [response] = await Promise.all([
    page.waitForResponse(r => r.url() === project + '/' + action && r.request().method() === 'POST',
      { timeout: 180000 }),
    control.click()
  ])
  assert.equal(response.status(), status, action)
  return response.json()
}

async function checkViewer(admin, revision, name) {
  const user = 'viewer_' + randomBytes(6).toString('hex')
  const secret = randomBytes(24).toString('hex')
  async function enable(enabled) {
    const r = await admin.request.post(base + '/api/access/users', {
      headers, data: { user, enabled, roles: { STD: 'viewer' }, password: enabled ? secret : undefined }
    })
    assert.equal(r.status(), 200)
  }
  await enable(true)
  try {
    const viewer = await login(user, secret)
    await viewer.getByText(name, { exact: true }).first().waitFor()
    for (const label of ['Train models', 'Activate', 'Roll back', 'Check issue']) {
      assert.equal(await button(viewer, label).count(), 0, 'Viewer can see ' + label)
    }
    for (const action of ['train', 'activate', 'rollback']) {
      const data = action === 'activate' ? { revision, model: 'Word TF-IDF' } : { revision }
      const r = await viewer.request.post(project + '/' + action, { headers, data })
      assert.equal(r.status(), 403, action + ' viewer permission')
    }
    await layout(viewer, 'ru', 'light', 360, 'models-viewer')
    await viewer.close()
  } finally { await enable(false) }
}

try {
  const page = await login('admin', password)
  const state = async () => (await page.request.get(project, { headers })).json()
  const initial = await state()
  assert(initial.simulator && !initial.activation && !initial.profile.connection,
    'Requires a disposable STD simulator with manual activation')
  assert.equal(initial.qwen, 'ready')
  const train = button(page, 'Train models')
  const hybrid = page.locator('#model-hybrid')
  const threshold = page.locator('#hybrid-threshold')
  const row = name => page.locator('#model-compare tr').filter({ has: page.getByText(name, { exact: true }) })
  for (const step of ['prepare', 'train', 'compare', 'verify']) {
    await page.locator('#model-' + step).waitFor()
  }
  const basicMode = page.locator('#model-basic')
  if (!initial.trained) assert(await basicMode.isChecked())
  await basicMode.check()
  const basic = await submit(page, 'train', train)
  assert(!basic.models.some(m => m.name === basic.qwen_name || m.name === basic.hybrid_name))
  const baseline = await submit(page, 'activate', button(row('Word TF-IDF'), 'Activate'))
  assert.equal(baseline.model, 'Word TF-IDF')
  await hybrid.check()
  await threshold.fill('0')
  assert(await train.isDisabled(), 'Invalid thresholds must block training')
  await threshold.fill('101')
  assert(await train.isDisabled())
  await threshold.fill('0.5')
  assert(await train.isEnabled())
  await threshold.fill('97')
  await layout(page, 'ru', 'dark', 320, 'models-hybrid-setup')
  assert.equal(await threshold.inputValue(), '97')
  // Force a stale revision without changing the saved project.
  await page.route(project + '/train', route => route.fulfill({ status: 409, json: { error: 'conflict' } }),
    { times: 1 })
  await submit(page, 'train', button(page, 'Обучить модели'), 409)
  await page.locator('.flash[role=alert]').filter({ hasText: /сесси/i }).waitFor()
  assert.equal(await threshold.inputValue(), '97')
  assert(await hybrid.isChecked())
  assert.equal((await state()).revision, baseline.revision)
  await layout(page, 'en', 'light', 1440, 'models-conflict')
  const result = await submit(page, 'train', train)
  assert(result.candidate && result.model === baseline.model)
  const name = result.hybrid_name
  const report = result.models.find(m => m.name === name)
  assert.equal(report.hybrid_threshold, 0.97)
  assert(report.n > 0 && Number.isInteger(report.qwen_calls) && report.qwen_calls > 0 && report.qwen_calls <= report.n)
  assert(!result.models.some(m => m.name === result.qwen_name))
  // Simulate an outage during candidate review, without stopping any service.
  await page.route(project, route => route.fulfill({ json: { ...result, qwen: 'offline' } }), { times: 1 })
  const refresh = button(page, 'Refresh status')
  await refresh.click()
  await page.getByText('Qwen offline', { exact: true }).waitFor()
  assert(await hybrid.isDisabled())
  assert(await train.isDisabled())
  assert(await button(row(name), 'Activate').isDisabled())
  assert(await button(row('Word TF-IDF'), 'Activate').isEnabled())
  await refresh.click()
  await page.getByText('Qwen ready', { exact: true }).waitFor()
  assert.equal(await threshold.inputValue(), '97')
  await layout(page, 'ru', 'light', 360, 'models-candidates')
  await page.locator('#model-compare').screenshot({ path: join(output, 'models-comparison-ru.png') })
  const active = await submit(page, 'activate', button(row(name), 'Активировать'))
  assert.equal(active.model, name)
  assert.equal(active.previous, baseline.model)
  await layout(page, 'en', 'dark', 1440, 'models-active')
  await page.reload()
  await models(page)
  const saved = await state()
  assert.equal(saved.model, name)
  assert.equal(saved.models.find(m => m.name === name).hybrid_threshold, 0.97)
  assert(await hybrid.isChecked())
  assert.equal(await threshold.inputValue(), '97')
  await button(page.locator('#model-verify'), 'Check issue').click()
  assert.equal(await page.getByLabel('Issue key').inputValue(), 'STD-102')
  const check = async issue => {
    await page.getByLabel('Issue key').fill(issue)
    return submit(page, 'check', page.locator('form button[type=submit]'))
  }
  const prediction = await check('STD-102')
  assert.equal(prediction.model, name)
  assert.equal(prediction.classifier_stage, 'qwen')
  assert.equal(prediction.confidence, null)
  await page.locator('.decision .stage').filter({ hasText: 'Qwen' }).waitFor()
  const create = async (summary, description) => {
    const r = await page.request.post(project + '/simulator', {
      headers, data: { action: 'create', summary, description, labels: [], notify: false }
    })
    assert.equal(r.status(), 200)
    return (await r.json()).key
  }
  // Match a training example without the explicit VPN label that triggers a rule.
  const certain = await check(await create('VPN connection times out', ''))
  assert.equal(certain.classifier_stage, 'word')
  assert.equal(certain.route, 'network')
  const deferred = await check(await create('Unclassified', 'Пример '.repeat(400)))
  assert.equal(deferred.classifier_stage, 'qwen_input_too_long')
  assert.equal(deferred.decision, 'review')
  assert.equal(deferred.route, null)
  const rule = await check('STD-101')
  assert.equal(rule.route, 'network')
  assert(!rule.classifier_stage)
  const conflict = await check('STD-103')
  assert.equal(conflict.decision, 'review')
  assert(!conflict.classifier_stage)
  await page.getByLabel('Issue key').fill('STD-105')
  await models(page)
  await button(page.locator('#model-verify'), 'Check issue').click()
  assert.equal(await page.getByLabel('Issue key').inputValue(), 'STD-105')
  await checkViewer(page, active.revision, name)
  await models(page)
  page.once('dialog', d => d.accept())
  const restored = await submit(page, 'rollback', button(page, 'Roll back'))
  assert.equal(restored.model, baseline.model)
  assert.deepEqual(errors, [])
  console.log('Hybrid workflow, conflict recovery, permissions, rule priority, rollback and EN/RU layouts OK')
} finally { await browser.close() }
