// Mutates STD and creates temporary accounts. Use a fresh disposable simulator only.
import assert from 'node:assert/strict'
import { randomBytes } from 'node:crypto'
import { mkdirSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const port = Number(process.env.ARIADNE_TEST_PORT)
const password = process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
assert(Number.isInteger(port) && port > 10000 && port <= 65535 && password)
const base = 'http://127.0.0.1:' + port
const project = base + '/api/projects/STD'
const headers = { 'X-Ariadne': '1' }
const output = fileURLToPath(new URL('../.local/screenshots/route-metadata/', import.meta.url))
const { chromium } = createRequire(new URL('../frontend/package.json', import.meta.url))('playwright-core')
const browser = await chromium.launch({ channel: process.env.BROWSER_CHANNEL || 'chrome', headless: true })
const errors = []
const button = (scope, name) => scope.getByRole('button', { name, exact: true })
const tab = (page, name) => button(page.locator('.tabs'), name)
const route = (page, id) => page.locator('#route-catalog [data-route-id="' + id + '"]')
const field = (page, key) => page.locator('#catalog-' + key)

async function login(user, secret) {
  const page = await browser.newPage({ viewport: { width: 1440, height: 980 } })
  page.setDefaultTimeout(15000)
  page.on('pageerror', e => errors.push(e.name))
  await page.goto(base + '/workspace')
  await page.getByLabel('Username').fill(user)
  await page.getByLabel('Password').fill(secret)
  await button(page, 'Sign in').click()
  const picker = page.locator('.picker select')
  await picker.waitFor()
  if (await picker.inputValue() !== 'STD') await picker.selectOption('STD')
  return page
}

async function state(page) {
  const response = await page.request.get(project, { headers })
  assert.equal(response.status(), 200)
  return response.json()
}

async function save(page, expected = 200) {
  const [response] = await Promise.all([
    page.waitForResponse(r => r.url() === project && r.request().method() === 'PUT'),
    button(page, 'Save profile').click()
  ])
  assert.equal(response.status(), expected)
  if (expected === 200) return response.json()
  await page.locator('.flash[role=alert]').waitFor()
}

async function layout(page, lang, theme, width) {
  await page.setViewportSize({ width, height: 900 })
  await page.locator('.language button[lang="' + lang + '"]').click()
  await page.locator('[data-theme-picker]').selectOption(theme)
  await page.evaluate(() => document.fonts.ready)
  const catalog = page.locator('#route-catalog')
  assert.equal(await page.locator('html').getAttribute('lang'), lang)
  assert.equal(await page.locator('html').getAttribute('data-theme'), theme)
  await catalog.getByRole('heading', { name: lang === 'ru' ? 'Описания маршрутов' : 'Route descriptions' }).waitFor()
  await catalog.getByLabel(lang === 'ru' ? 'Когда выбирать этот маршрут' : 'When to use this route').waitFor()
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
  assert(await catalog.evaluate(el => el.scrollWidth <= el.clientWidth + 1))
  mkdirSync(output, { recursive: true })
  // Fit the whole editor below the sticky save bar for a single capture.
  const height = Math.ceil((await catalog.boundingBox()).height) + 200
  await page.setViewportSize({ width, height: Math.max(900, height) })
  await catalog.evaluate(el => el.scrollIntoView({block:'start'}))
  await catalog.screenshot({ path: join(output, [lang, theme, width].join('-') + '.png') })
  await page.setViewportSize({ width, height: 900 })
  const steps = page.locator('#profile-steps')
  await steps.screenshot({ path: join(output, ['steps', lang, theme, width].join('-') + '.png') })
  const ids = ['profile-fields', 'profile-history', 'profile-routes', 'route-catalog', 'profile-rules', 'profile-related']
  assert.deepEqual(await steps.locator('button').evaluateAll(nodes => nodes.map(n => n.getAttribute('aria-controls'))), ids)
  await steps.locator('button').first().click()
  for (const [index, id] of ids.entries()) {
    const section = page.locator('#' + id + ':focus')
    await section.waitFor()
    assert(await section.evaluate(el => el.scrollWidth <= el.clientWidth + 1), id)
    if (index < ids.length - 1) await section.locator('.step-links .next').click()
    else await section.locator('.step-links button').click()
  }
  await page.locator('#profile-steps:focus button[aria-controls="route-catalog"]').click()
  await page.locator('#route-catalog:focus').waitFor()
  const bar = await page.locator('.savebar').boundingBox()
  assert((await catalog.boundingBox()).y >= bar.y + bar.height, 'Catalog heading hidden behind save bar')
}

async function permissions(admin, saved, role) {
  const user = role + '_' + randomBytes(5).toString('hex')
  const secret = randomBytes(24).toString('hex')
  async function enable(enabled) {
    const data = { user, roles: { STD: role }, enabled, password: enabled ? secret : undefined }
    assert.equal((await admin.request.post(base + '/api/access/users', { headers, data })).status(), 200)
  }
  await enable(true)
  try {
    const page = await login(user, secret)
    if (role === 'viewer') {
      await tab(page, 'Models').click()
      await page.locator('#model-compare').waitFor()
      for (const name of ['Profile', 'YAML']) assert.equal(await tab(page, name).count(), 0)
      assert.equal(await page.locator('#model-catalog-link, #route-catalog').count(), 0)
      const data = { revision: saved.revision, profile: { ...saved.profile, route_metadata: {} } }
      assert.equal((await page.request.put(project, { headers, data })).status(), 403)
    } else {
      await tab(page, 'Profile').click()
      await route(page, 'network').click()
      assert(await button(page, 'Continue to model setup').isHidden())
      assert(await button(page, 'Preview history').isHidden())
      assert.equal(await field(page, 'name').inputValue(), saved.profile.route_metadata.network.name)
      await field(page, 'name').fill('Remote connectivity')
      const updated = await save(page)
      assert.equal(updated.profile.route_metadata.network.name, 'Remote connectivity')
    }
    await page.close()
  } finally { await enable(false) }
}

try {
  const page = await login('admin', password)
  const initial = await state(page)
  assert(initial.simulator && !initial.profile.connection && !initial.trained &&
    !Object.keys(initial.profile.route_metadata ?? {}).length && !initial.profile.write_enabled,
    'Requires fresh disposable STD')
  await tab(page, 'Models').click()
  await page.locator('#model-catalog-link').click()
  await route(page, 'network').click()
  const metadata = {
    name: 'Удалённый доступ',
    description: 'VPN: tunnel failures and disconnects.\nПодключение к сети из дома.',
    keywords: ['VPN', 'туннель'],
    exclude: ['Password reset', 'Оплата']
  }
  for (const [k, v] of Object.entries(metadata)) {
    await field(page, k).fill(Array.isArray(v) ? v.join('\n') : v)
  }
  const saveButton = button(page, 'Save profile')
  assert(await button(page, 'Continue to model setup').isHidden())
  for (const [k, invalid] of [['keywords', 'VPN\n vpn '], ['exclude', ' ТУННЕЛЬ '],
    ['keywords', 'VPN\u2028VPN'], ['exclude', Array.from({ length: 13 }, (_, i) => String(i)).join('\n')]]) {
    await field(page, k).fill(invalid)
    await page.locator('#route-catalog [role=alert]').first().waitFor()
    assert(await saveButton.isDisabled())
    assert.equal(await field(page, 'description').inputValue(), metadata.description)
    await field(page, k).fill(metadata[k].join('\n'))
  }
  await field(page, 'search').fill('no-such-route')
  await page.getByText('No matching routes.', { exact: true }).waitFor()
  assert(await field(page, 'name').isHidden())
  await field(page, 'search').fill('ТУННЕЛЬ')
  assert(await route(page, 'billing').isHidden())
  assert(await route(page, 'network').isVisible())
  await field(page, 'search').fill('billing')
  assert(await route(page, 'network').isHidden())
  await route(page, 'billing').click()
  assert.equal(await field(page, 'description').inputValue(), '')
  await field(page, 'search').fill('')
  await field(page, 'missing').check()
  assert(await route(page, 'network').isHidden())
  await field(page, 'missing').uncheck()
  await route(page, 'network').click()
  await layout(page, 'ru', 'dark', 320)
  assert.equal(await field(page, 'name').inputValue(), metadata.name)
  await layout(page, 'en', 'light', 1440)
  await tab(page, 'YAML').click()
  const editor = page.getByLabel('Profile draft')
  assert((await editor.inputValue()).includes('route_metadata:'))
  assert.equal((await state(page)).revision, initial.revision)
  await tab(page, 'Profile').click()
  await route(page, 'network').click()
  assert.equal(await field(page, 'description').inputValue(), metadata.description)
  const saved = await save(page)
  assert.deepEqual(saved.profile.route_metadata, { network: metadata })
  assert.deepEqual(saved.profile.routes, initial.profile.routes)
  assert.deepEqual(saved.profile.rules, initial.profile.rules)
  // The backend must enforce the same constraints even if a client bypasses the form.
  for (const bad of [{ keywords: ['Vpn', ' vpn '] }, { keywords: ['Ошибка'], exclude: [' ОШИБКА '] },
    { name: 'A'.repeat(121) }, { description: 'Я'.repeat(1001) }]) {
    const data = { revision: saved.revision, profile: { ...saved.profile, route_metadata: { network: bad } } }
    assert.equal((await page.request.put(project, { headers, data })).status(), 400)
  }
  assert.equal((await state(page)).revision, saved.revision)
  await tab(page, 'YAML').click()
  const [download] = await Promise.all([page.waitForEvent('download'), button(page, 'Export saved YAML').click()])
  const chunks = []
  for await (const chunk of await download.createReadStream()) chunks.push(chunk)
  assert.equal(Buffer.concat(chunks).toString('utf8'), saved.yaml)
  const invalidYaml = saved.yaml.replace('route_metadata:', 'route_metadata:\n  unknown_id: {name: Unknown}')
  await editor.fill(invalidYaml)
  await save(page, 400)
  assert.equal(await editor.inputValue(), invalidYaml)
  assert.equal((await state(page)).revision, saved.revision)
  const yaml = saved.yaml.replace(metadata.name, 'Remote access')
  page.once('dialog', dialog => dialog.accept())
  await page.locator('input[type=file]').setInputFiles({
    name: 'STD.yaml', mimeType: 'application/yaml', buffer: Buffer.from(yaml)
  })
  await page.waitForFunction(value => document.querySelector('textarea')?.value === value, yaml)
  const imported = await save(page)
  assert.deepEqual(imported.profile.route_metadata.network, { ...metadata, name: 'Remote access' })
  const exportSft = await page.request.post(project + '/experiments/sft', {
    headers, data: { revision: imported.revision }
  })
  assert.equal(exportSft.status(), 200)
  const { system, rows } = await exportSft.json()
  const training = rows.filter(row => row.split === 'train')
  assert(training.length > 0)
  for (const prompt of [system, ...training.map(row => row.system)]) {
    assert(prompt.includes('Remote access') && prompt.includes('туннель') && prompt.includes('Password reset'))
  }
  assert(rows.every(row => !row.user.includes('Подключение к сети из дома.')))
  await button(page, 'Continue to model setup').click()
  await page.locator('#model-catalog-coverage').filter({ hasText: '1 / 2' }).waitFor()
  await tab(page, 'Check issue').click()
  await page.getByLabel('Issue key').fill('STD-101')
  const [prediction] = await Promise.all([
    page.waitForResponse(r => r.url() === project + '/check'),
    page.locator('.issue-form form button[type=submit]').click()
  ])
  assert.equal((await prediction.json()).route, 'network')
  await page.getByRole('heading', { name: 'Remote access · network', exact: true }).waitFor()
  await permissions(page, imported, 'viewer')
  await permissions(page, imported, 'project_admin')
  await page.reload()
  await tab(page, 'Profile').click()
  await route(page, 'network').click()
  assert.equal(await field(page, 'name').inputValue(), 'Remote connectivity')
  page.once('dialog', dialog => dialog.dismiss())
  await field(page, 'clear').click()
  assert.equal(await field(page, 'name').inputValue(), 'Remote connectivity')
  page.once('dialog', dialog => dialog.accept())
  await field(page, 'clear').click()
  assert.equal(await field(page, 'name').inputValue(), '')
  const cleared = await save(page)
  assert.deepEqual(cleared.profile.route_metadata ?? {}, {})
  assert.deepEqual(cleared.profile.routes, initial.profile.routes)
  assert.deepEqual(cleared.profile.rules, initial.profile.rules)
  assert.deepEqual(errors, [])
  console.log('Route metadata editing, validation, YAML, permissions, clearing and EN/RU layouts OK')
} finally { await browser.close() }
