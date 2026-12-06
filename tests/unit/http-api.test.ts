// The HTTP API of a real server process, started without LXD (`lxc` is /bin/false).
// Everything that does not need containers is covered here; tests/e2e covers the rest on LXD.
import './setup.ts'
import { Database } from 'bun:sqlite'
import { randomUUID } from 'node:crypto'
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterAll, beforeAll, describe, expect, test } from 'bun:test'
import type { Subprocess } from 'bun'
import { root } from '../../server/config.ts'
import { Client, consoleRun, freePort, totp, waitForHealth } from '../lib/client.ts'

const dataDir = mkdtempSync(join(tmpdir(), 'boukarou-http-'))
const webDist = mkdtempSync(join(tmpdir(), 'boukarou-dist-'))
mkdirSync(join(webDist, 'assets'))
writeFileSync(join(webDist, 'index.html'), '<!doctype html><title>Boukarou test shell</title>')
writeFileSync(join(webDist, 'assets', 'app-123.js'), 'console.log(1)')

// A stand-in for `lxc`: every LXD call fails, except `exec`, which runs its command locally.
// That is enough to drive the browser console (a PTY and a websocket) without LXD.
const fakeLxc = join(mkdtempSync(join(tmpdir(), 'boukarou-fake-lxc-')), 'lxc')
writeFileSync(
  fakeLxc,
  `#!/bin/sh
[ "$1" = exec ] || { echo "Error: fake lxc: no LXD here" >&2; exit 1; }
while [ $# -gt 0 ] && [ "$1" != "--" ]; do shift; done
shift
cd "\${TMPDIR:-/tmp}" && exec "$@"
`,
)
chmodSync(fakeLxc, 0o755)

const port = freePort()
const base = `http://127.0.0.1:${port}`
let server: Subprocess
let output = ''
let adminPassword = ''
const admin = new Client(base)

beforeAll(async () => {
  server = Bun.spawn(['bun', join(root, 'server/index.ts')], {
    env: {
      ...process.env,
      NODE_ENV: 'production',
      PORT: String(port),
      HOST: '127.0.0.1',
      BOUKAROU_DATA_DIR: dataDir,
      BOUKAROU_WEB_DIST: webDist,
      BOUKAROU_LXC_BINARY: fakeLxc,
      BOUKAROU_MANAGE_UFW: 'false',
      BOUKAROU_PROJECT: 'boukarou-http-test',
      BOUKAROU_NETWORK: 'bkhttpbr0',
    },
    stdout: 'pipe',
    stderr: 'pipe',
  })
  const collect = async (stream: ReadableStream<Uint8Array>) => {
    for await (const chunk of stream) output += new TextDecoder().decode(chunk)
  }
  void collect(server.stdout as ReadableStream<Uint8Array>)
  void collect(server.stderr as ReadableStream<Uint8Array>)
  await waitForHealth(base)
  adminPassword = readFileSync(join(dataDir, 'initial-admin-password'), 'utf8').trim()
})

afterAll(() => {
  server?.kill()
})

describe('server start', () => {
  test('health answers with the version from package.json', async () => {
    const pkg = await Bun.file(join(root, 'package.json')).json()
    const r = await new Client(base).get('/api/health')
    expect(r.status).toBe(200)
    expect(r.data).toEqual({ ok: true, version: pkg.version })
  })

  test('the first start creates the administrator and keeps the password out of the log', () => {
    expect(adminPassword).toHaveLength(20)
    expect(output).toContain('Administrator account "admin" created')
    expect(output).not.toContain(adminPassword)
    expect(output).toContain('LXD is not ready')
  })
})

describe('sign-in', () => {
  test('a wrong password is refused with 401 and no cookie', async () => {
    const c = new Client(base)
    const r = await c.post('/api/auth/login', { username: 'admin', password: 'wrong-password' })
    expect(r.status).toBe(401)
    expect(r.data.code).toBe('bad_credentials')
    expect(c.cookie).toBe('')
    expect((await c.post('/api/auth/login', { username: 'nobody', password: 'whatever-123' })).status).toBe(401)
  })

  test('the administrator signs in with the initial password; the cookie is HttpOnly', async () => {
    const r = await admin.login('Admin', adminPassword)
    expect(r.data.user).toMatchObject({ username: 'admin', role: 'admin', mustChangePassword: false })
    const cookie = r.headers.get('set-cookie')!
    expect(cookie).toContain('HttpOnly')
    expect(cookie).toContain('SameSite=Lax')
    expect((await admin.get('/api/auth/me')).data.user.username).toBe('admin')
  })

  test('changes need the x-boukarou header (CSRF protection)', async () => {
    const r = await admin.request('POST', '/api/admin/users', { username: 'csrf-user' }, { 'x-boukarou': '0' })
    expect(r.status).toBe(403)
    expect(r.data.code).toBe('csrf')
  })

  test('without a session, protected routes answer 401', async () => {
    const anon = new Client(base)
    for (const path of ['/api/overview', '/api/images', '/api/admin/users']) {
      expect((await anon.get(path)).status).toBe(401)
    }
    expect((await anon.get('/api/auth/me')).data.user).toBeNull()
  })

  test('the administrator password cannot be changed from the web', async () => {
    const r = await admin.post('/api/account/password', { current: adminPassword, password: 'another-password-1' })
    expect(r.status).toBe(403)
    expect(r.data.code).toBe('admin_cli_only')
  })

  test('errors come back in French with x-lang: fr', async () => {
    const r = await new Client(base, 'fr').post('/api/auth/login', { username: 'admin', password: 'nope-nope-nope' })
    expect(r.data.error).toBe('Nom d’utilisateur ou mot de passe incorrect.')
  })

  test('invalid JSON and oversized bodies are refused', async () => {
    expect((await admin.request('POST', '/api/admin/users', '{not json')).data.code).toBe('bad_json')
    const big = await admin.post('/api/admin/users', { username: 'big', note: 'x'.repeat(70 * 1024) })
    expect(big.status).toBe(413)
  })
})

describe('users and limits (admin console)', () => {
  let userId = 0
  const userPassword = 'first-password-123'

  test('the administrator creates a user with limits', async () => {
    const r = await admin.post('/api/admin/users', {
      username: 'alice',
      password: userPassword,
      limits: { max_instances: 2, max_cpu: 2, max_memory_mb: 1024, max_disk_gb: 10, max_snapshots: 1, traffic_gb: 50, max_domains: 0 },
      note: 'test account',
    })
    expect(r.status).toBe(201)
    userId = r.data.user.id
    expect(r.data.password).toBe(userPassword)
    expect(r.data.user).toMatchObject({
      username: 'alice',
      role: 'user',
      mustChangePassword: true,
      note: 'test account',
      limits: { max_instances: 2, max_cpu: 2, max_memory_mb: 1024, max_disk_gb: 10, max_snapshots: 1, traffic_gb: 50, max_domains: 0 },
      usage: { instances: 0, cpu: 0, memoryMb: 0, diskGb: 0, domains: 0 },
    })
  })

  test('bad usernames, duplicates, weak passwords and bad limits are refused', async () => {
    expect((await admin.post('/api/admin/users', { username: 'Al' })).data.code).toBe('bad_username')
    expect((await admin.post('/api/admin/users', { username: 'alice' })).status).toBe(409)
    expect((await admin.post('/api/admin/users', { username: 'bob', password: 'short' })).data.code).toBe('weak_password')
    expect((await admin.post('/api/admin/users', { username: 'bob', limits: { max_cpu: -1 } })).data.code).toBe('bad_limit')
    expect((await admin.post('/api/admin/users', { username: 'bob', limits: { max_cpu: 1.5 } })).data.code).toBe('bad_limit')
  })

  test('without a password the server generates one', async () => {
    const r = await admin.post('/api/admin/users', { username: 'generated', mustChange: false })
    expect(r.status).toBe(201)
    expect(r.data.password).toMatch(/^[a-km-zA-HJ-NP-Z2-9]{16}$/)
    expect(r.data.user.mustChangePassword).toBe(false)
  })

  test('the new user must choose a password before anything else', async () => {
    const alice = new Client(base)
    const r = await alice.login('alice', userPassword)
    expect(r.data.user.mustChangePassword).toBe(true)
    const blocked = await alice.get('/api/overview')
    expect(blocked.status).toBe(403)
    expect(blocked.data.code).toBe('must_change_password')
    expect((await alice.post('/api/account/password', { current: 'wrong-current', password: 'second-password-123' })).data.code).toBe('bad_current')
    expect((await alice.post('/api/account/password', { current: userPassword, password: 'short' })).data.code).toBe('weak_password')
    expect((await alice.post('/api/account/password', { current: userPassword, password: 'second-password-123' })).status).toBe(200)
    const overview = await alice.get('/api/overview')
    expect(overview.status).toBe(200)
    expect(overview.data.limits).toMatchObject({ max_instances: 2, max_cpu: 2 })
    expect(overview.data.instances).toEqual([])
  })

  test('a user cannot see the admin console', async () => {
    const alice = new Client(base)
    await alice.login('alice', 'second-password-123')
    for (const path of ['/api/admin/overview', '/api/admin/users', '/api/admin/settings', '/api/admin/events']) {
      expect((await alice.get(path)).status).toBe(404)
    }
    expect((await alice.patch(`/api/admin/users/${userId}`, { limits: { max_instances: 99 } })).status).toBe(404)
  })

  test('a user over the instance limit is refused before anything is built', async () => {
    await admin.patch(`/api/admin/users/${userId}`, { limits: { max_instances: 0 } })
    const alice = new Client(base)
    await alice.login('alice', 'second-password-123')
    const r = await alice.post('/api/instances', { name: 'over-limit', imageId: 'debian-12', cpu: 1, memoryMb: 256, diskGb: 2 })
    expect(r.status).toBe(403)
    expect(r.data.code).toBe('quota')
    expect(r.data.error).toBe('This exceeds your instance limit (0 used of 0).')
    expect((await alice.post('/api/instances', { name: 'Bad Name', imageId: 'debian-12', cpu: 1, memoryMb: 256, diskGb: 2 })).data.code).toBe('bad_name')
  })

  test('limits can be changed and cleared; the administrator stays unlimited', async () => {
    const r = await admin.patch(`/api/admin/users/${userId}`, { limits: { max_instances: 3, max_cpu: null } })
    expect(r.data.user.limits).toMatchObject({ max_instances: 3, max_cpu: null, max_memory_mb: 1024 })
    const adminId = (await admin.get('/api/auth/me')).data.user.id
    expect((await admin.patch(`/api/admin/users/${adminId}`, { limits: { max_cpu: 1 } })).data.code).toBe('admin_fixed')
    expect((await admin.patch(`/api/admin/users/${adminId}`, { disabled: true })).data.code).toBe('admin_fixed')
    expect((await admin.del(`/api/admin/users/${adminId}`, { confirm: 'admin' })).data.code).toBe('admin_fixed')
  })

  test('disabling a user signs them out and blocks sign-in', async () => {
    const alice = new Client(base)
    await alice.login('alice', 'second-password-123')
    await admin.patch(`/api/admin/users/${userId}`, { disabled: true })
    expect((await alice.get('/api/overview')).status).toBe(401)
    const r = await new Client(base).post('/api/auth/login', { username: 'alice', password: 'second-password-123' })
    expect(r.status).toBe(403)
    expect(r.data.code).toBe('disabled')
    await admin.patch(`/api/admin/users/${userId}`, { disabled: false })
  })

  test('an admin password reset forces a new password and ends sessions', async () => {
    const alice = new Client(base)
    await alice.login('alice', 'second-password-123')
    const r = await admin.post(`/api/admin/users/${userId}/reset-password`)
    expect(r.data.password).toHaveLength(16)
    expect((await alice.get('/api/overview')).status).toBe(401)
    const again = new Client(base)
    expect((await again.login('alice', r.data.password)).data.user.mustChangePassword).toBe(true)
  })

  test('sign-out ends the session on the server', async () => {
    const c = new Client(base)
    await c.login('generated', (await admin.post(`/api/admin/users/${(await admin.get('/api/admin/users')).data.users.find((u: { username: string }) => u.username === 'generated').id}/reset-password`)).data.password)
    const stolen = c.cookie
    expect((await c.post('/api/auth/logout')).status).toBe(200)
    expect(c.cookie).toBe('')
    const replay = new Client(base)
    replay.cookie = stolen
    expect((await replay.get('/api/auth/me')).data.user).toBeNull()
  })

  test('deleting a user needs the username typed', async () => {
    expect((await admin.del(`/api/admin/users/${userId}`, { confirm: 'nope' })).data.code).toBe('confirm')
    expect((await admin.del(`/api/admin/users/${userId}`, { confirm: 'alice' })).status).toBe(200)
    expect((await admin.get(`/api/admin/users/${userId}`)).status).toBe(404)
  })

  test('the activity log records what happened', async () => {
    const actions = (await admin.get('/api/admin/events')).data.events.map((e: { action: string }) => e.action)
    for (const a of ['admin.created', 'auth.login', 'user.create', 'user.update', 'user.reset_password', 'user.delete']) expect(actions).toContain(a)
  })
})

describe('two-factor sign-in', () => {
  test('a user turns it on, then sign-in needs the code', async () => {
    const created = await admin.post('/api/admin/users', { username: 'totp-user', password: 'totp-password-123', mustChange: false })
    expect(created.status).toBe(201)
    const u = new Client(base)
    await u.login('totp-user', 'totp-password-123')
    const setup = await u.post('/api/account/2fa/setup')
    expect(setup.data.uri).toStartWith('otpauth://totp/')
    expect((await u.post('/api/account/2fa/enable', { code: '000000' })).data.code).toBe('bad_code')
    expect((await u.post('/api/account/2fa/enable', { code: totp(setup.data.secret) })).status).toBe(200)

    const next = new Client(base)
    const step1 = await next.post('/api/auth/login', { username: 'totp-user', password: 'totp-password-123' })
    expect(step1.data.twoFactor).toBe(true)
    expect(next.cookie).toBe('')
    expect((await next.post('/api/auth/2fa', { ticket: step1.data.ticket, code: '000000' })).status).toBe(401)
    const step2 = await next.post('/api/auth/2fa', { ticket: step1.data.ticket, code: totp(setup.data.secret) })
    expect(step2.status).toBe(200)
    expect((await next.get('/api/auth/me')).data.user.totpEnabled).toBe(true)
    expect((await next.post('/api/auth/2fa', { ticket: step1.data.ticket, code: totp(setup.data.secret) })).data.code).toBe('ticket_expired')
  })
})

describe('settings', () => {
  test('are validated and saved', async () => {
    const s = (await admin.get('/api/admin/settings')).data
    expect(s.settings.ssh_port_start).toBe('2200')
    expect(s.images.length).toBeGreaterThan(10)
    expect((await admin.put('/api/admin/settings', { ssh_port_start: '80' })).data.code).toBe('bad_ports')
    expect((await admin.put('/api/admin/settings', { public_host: 'not a host!' })).data.code).toBe('bad_host')
    expect((await admin.put('/api/admin/settings', { acme_email: 'nope' })).data.code).toBe('bad_email')
    expect((await admin.put('/api/admin/settings', { default_max_cpu: '-2' })).data.code).toBe('bad_limit')
    expect((await admin.put('/api/admin/settings', { disabled_images: '{' })).data.code).toBe('bad_images')
    const ok = await admin.put('/api/admin/settings', {
      public_host: '198.51.100.4',
      default_max_cpu: '2',
      disabled_images: JSON.stringify(['arch', 'not-an-image']),
    })
    expect(ok.status).toBe(200)
    expect(ok.data.settings).toMatchObject({ public_host: '198.51.100.4', default_max_cpu: '2', disabled_images: '["arch"]' })
  })

  test('new users get the default limits; turned-off images are hidden', async () => {
    const r = await admin.post('/api/admin/users', { username: 'defaults', password: 'defaults-password-1', mustChange: false })
    expect(r.data.user.limits.max_cpu).toBe(2)
    const u = new Client(base)
    await u.login('defaults', 'defaults-password-1')
    const ids = (await u.get('/api/images')).data.images.map((i: { id: string }) => i.id)
    expect(ids).toContain('ubuntu-24.04')
    expect(ids).not.toContain('arch')
  })

  test('the admin overview reports LXD as not reachable instead of failing', async () => {
    const r = await admin.get('/api/admin/overview')
    expect(r.status).toBe(200)
    expect(r.data.runtime.ok).toBe(false)
    expect(r.data.project).toBe('boukarou-http-test')
    expect(r.data.network).toBe('bkhttpbr0')
    expect(r.data.counts.users).toBeGreaterThanOrEqual(3)
  })
})

describe('web interface files', () => {
  test('index.html for app routes, long caching for hashed assets, security headers', async () => {
    const page = await fetch(`${base}/admin/users`)
    expect(page.status).toBe(200)
    expect(await page.text()).toContain('Boukarou test shell')
    expect(page.headers.get('cache-control')).toBe('no-cache')
    expect(page.headers.get('x-frame-options')).toBe('DENY')
    expect(page.headers.get('content-security-policy')).toContain("frame-ancestors 'none'")
    const asset = await fetch(`${base}/assets/app-123.js`)
    expect(await asset.text()).toBe('console.log(1)')
    expect(asset.headers.get('cache-control')).toContain('immutable')
  })

  test('path traversal cannot read files outside the web build', async () => {
    for (const path of ['/%2e%2e/%2e%2e/%2e%2e/etc/passwd', '/..%2f..%2f..%2fetc%2fpasswd', '/assets/%2e%2e/%2e%2e/package.json']) {
      const text = await (await fetch(base + path)).text()
      expect(text).not.toContain('root:')
      expect(text).not.toContain('"name": "boukarou"')
    }
  })

  test('unknown API routes are 404, other methods on pages are 404', async () => {
    expect((await admin.get('/api/nope')).status).toBe(404)
    expect((await fetch(`${base}/`, { method: 'POST' })).status).toBe(404)
  })

  test('the console websocket refuses anonymous and cross-site connections', async () => {
    const id = '00000000-0000-0000-0000-000000000000'
    expect((await fetch(`${base}/api/instances/${id}/terminal`)).status).toBe(401)
    const cross = await fetch(`${base}/api/instances/${id}/terminal`, { headers: { origin: 'https://evil.example', cookie: admin.cookie } })
    expect(cross.status).toBe(403)
    expect((await fetch(`${base}/api/instances/${id}/terminal`, { headers: { cookie: admin.cookie } })).status).toBe(404)
  })
})

describe('browser console', () => {
  test('the websocket runs a shell in a pseudo-terminal for the owner of the container', async () => {
    // A container row as if it had been created; the fake lxc runs the shell locally.
    const id = randomUUID()
    const adminId = (await admin.get('/api/auth/me')).data.user.id
    const db = new Database(join(dataDir, 'panel.db'))
    db.query(
      "INSERT INTO instances(id,user_id,name,image,cpu,memory_mb,disk_gb,status,created_at,updated_at) VALUES(?,?,'console-test','debian-12',1,256,2,'running',0,0)",
    ).run(id, adminId)
    db.close()
    const out = await consoleRun(base, admin.cookie, id, 'echo console-$((6*7)); tty', /console-42[\s\S]*\/dev\/pts\//, 20_000)
    expect(out).toContain('console-42')
    const events = (await admin.get(`/api/instances/${id}/events`)).data.events.map((e: { action: string }) => e.action)
    expect(events).toContain('terminal.open')
  })
})
