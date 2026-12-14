// Smoke test of the web interface in Chromium, against a running server.
// Needs the server's environment (BOUKAROU_DATA_DIR, PORT); the test tagged @lxd also needs LXD.
// From web/: bun run test:ui (without LXD: bun run test:ui --grep-invert @lxd)
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { expect, request, test, type APIRequestContext } from '@playwright/test'

const dataDir = process.env.BOUKAROU_DATA_DIR
if (!dataDir) throw new Error('BOUKAROU_DATA_DIR is not set. Run with the same environment as the server (see .github/workflows/e2e.yml).')
const adminPassword = () => readFileSync(join(dataDir, 'initial-admin-password'), 'utf8').trim()
const CHANGE = { 'x-boukarou': '1' }

test.describe.configure({ mode: 'serial' })

async function signIn(page: import('@playwright/test').Page, username: string, password: string) {
  await page.goto('/login')
  await page.getByLabel('Username').fill(username)
  await page.getByLabel('Password').fill(password)
  await page.getByRole('button', { name: 'Sign in' }).click()
}

test('the sign-in page renders', async ({ page }) => {
  await page.goto('/')
  await expect(page).toHaveURL(/\/login$/)
  await expect(page).toHaveTitle('Sign in · Boukarou')
  await expect(page.getByLabel('Username')).toBeVisible()
  await expect(page.getByLabel('Password')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Sign in' })).toBeDisabled()
})

test('a wrong password shows an error and stays on the sign-in page', async ({ page }) => {
  await signIn(page, 'admin', 'definitely-not-the-password')
  await expect(page.getByText('Wrong username or password.')).toBeVisible()
  await expect(page).toHaveURL(/\/login$/)
})

test('the administrator signs in and opens the admin console', async ({ page }) => {
  await signIn(page, 'admin', adminPassword())
  await expect(page.getByRole('heading', { level: 2, name: 'My containers' })).toBeVisible()
  await page.goto('/admin')
  await expect(page.getByRole('heading', { level: 2, name: 'Overview' })).toBeVisible()
  await page.goto('/admin/users')
  await expect(page.getByRole('heading', { level: 2, name: 'Users' })).toBeVisible()
  await expect(page.getByText('admin', { exact: true }).first()).toBeVisible()
})

test('@lxd a user signs in, sees their container on the dashboard and uses the console', async ({ page, baseURL }) => {
  const admin: APIRequestContext = await request.newContext({ baseURL })
  expect((await admin.post('/api/auth/login', { data: { username: 'admin', password: adminPassword() }, headers: CHANGE })).ok()).toBe(true)
  const created = await admin.post('/api/admin/users', {
    data: { username: 'ui-user', password: 'ui-user-password-1', mustChange: false, limits: { max_instances: 1 } },
    headers: CHANGE,
  })
  expect(created.status()).toBe(201)
  const userId = (await created.json()).user.id

  await signIn(page, 'ui-user', 'ui-user-password-1')
  await expect(page.getByText('No containers yet')).toBeVisible()

  // The browser's own session creates the container, as the New container form does.
  const r = await page.request.post('/api/instances', {
    data: { name: 'ui-alpine', imageId: 'alpine-3.24', cpu: 1, memoryMb: 256, diskGb: 2 },
    headers: CHANGE,
  })
  expect(r.status()).toBe(201)
  const id = (await r.json()).instance.id as string

  await page.reload()
  const link = page.getByRole('link', { name: 'ui-alpine' })
  await expect(link).toBeVisible()
  await link.click()
  await expect(page).toHaveURL(new RegExp(`/c/${id}`))
  await expect(page.getByRole('heading', { level: 2, name: 'ui-alpine' })).toBeVisible()

  // Wait for provisioning, then type in the browser console.
  await expect
    .poll(async () => (await (await page.request.get(`/api/instances/${id}`)).json()).instance.status, { timeout: 12 * 60_000, intervals: [5000] })
    .toBe('running')
  await page.goto(`/c/${id}/console`)
  const terminal = page.locator('.xterm')
  await expect(terminal).toBeVisible()
  await terminal.click()
  await page.keyboard.type('echo ui-$((6*7))\n')
  await expect(page.locator('.xterm-rows')).toContainText('ui-42', { timeout: 30_000 })

  // Clean up through the API.
  const del = await page.request.delete(`/api/instances/${id}`, { data: { confirm: 'ui-alpine' }, headers: CHANGE })
  expect(del.status()).toBe(200)
  await page.goto('/')
  await expect(page.getByText('No containers yet')).toBeVisible()
  expect((await admin.delete(`/api/admin/users/${userId}`, { data: { confirm: 'ui-user' }, headers: CHANGE })).status()).toBe(200)
  await admin.dispose()
})
