// End-to-end test of the main features against a running Boukarou server and a real LXD.
//
// It needs the same environment as the server it talks to (see .github/workflows/e2e.yml):
//   NODE_ENV=production PORT=<port> BOUKAROU_PROJECT=<scratch project> BOUKAROU_NETWORK=<scratch bridge>
//   BOUKAROU_MANAGE_UFW=false BOUKAROU_DATA_DIR=<scratch dir>
// and `lxc`, `ssh`, `ssh-keygen` and `sshpass` on the PATH. It creates and deletes real containers:
// run it only on a throw-away machine such as a CI runner, never on a server you care about.
import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterAll, describe, expect, test } from 'bun:test'
import { Client, consoleRun as openConsole } from '../lib/client.ts'

const env = process.env
for (const name of ['PORT', 'BOUKAROU_PROJECT', 'BOUKAROU_NETWORK', 'BOUKAROU_DATA_DIR']) {
  if (!env[name]) throw new Error(`${name} is not set. Run this test with the same environment as the server (see .github/workflows/e2e.yml).`)
}
const base = `http://127.0.0.1:${env.PORT}`
const project = env.BOUKAROU_PROJECT!
const dataDir = env.BOUKAROU_DATA_DIR!
const repo = join(import.meta.dir, '..', '..')

const MINUTE = 60_000
const sh = (cmd: string[], extraEnv: Record<string, string> = {}) => {
  const p = Bun.spawnSync(cmd, { stdout: 'pipe', stderr: 'pipe', stdin: 'ignore', env: { ...process.env, ...extraEnv } })
  return { code: p.exitCode, out: p.stdout.toString(), err: p.stderr.toString() }
}
// --project goes before any `--`, so it is never passed to a command run with `lxc exec`.
const lxc = (command: string, ...args: string[]) => sh(['lxc', command, '--project', project, ...args])

// ---- helpers -----------------------------------------------------------------

interface Instance {
  id: string
  name: string
  status: string
  progress: string | null
  error: string | null
  sshPort: number
  ipv4: string | null
  cpu: number
  memoryMb: number
  diskGb: number
}

async function waitForStatus(c: Client, id: string, wanted: string, timeoutMs: number) {
  const deadline = Date.now() + timeoutMs
  let last: Instance | null = null
  while (Date.now() < deadline) {
    const r = await c.get(`/api/instances/${id}`)
    last = r.data.instance
    if (last?.status === wanted && !r.data.instance.busy) return r.data as { instance: Instance; live: { status: string; ipv4: string | null } | null }
    if (last?.status === 'failed') throw new Error(`${last.name} failed: ${last.error}`)
    await Bun.sleep(3000)
  }
  throw new Error(`timed out waiting for ${wanted}; last state: ${JSON.stringify(last)}`)
}

const consoleRun = (c: Client, id: string, command: string, until: RegExp) => openConsole(base, c.cookie, id, command, until)

const sshOptions = ['-o', 'StrictHostKeyChecking=no', '-o', 'UserKnownHostsFile=/dev/null', '-o', 'ConnectTimeout=10', '-o', 'LogLevel=ERROR']

async function sshWithKey(port: number, command: string, tries = 10) {
  let last = { code: -1 as number | null, out: '', err: '' }
  for (let i = 0; i < tries; i++) {
    last = sh(['ssh', ...sshOptions, '-o', 'BatchMode=yes', '-i', keyFile, '-p', String(port), 'root@127.0.0.1', command])
    if (last.code === 0) return last.out
    await Bun.sleep(3000)
  }
  throw new Error(`ssh with key failed: ${last.err}`)
}

async function sshWithPassword(port: number, password: string, command: string, tries = 10) {
  let last = { code: -1 as number | null, out: '', err: '' }
  for (let i = 0; i < tries; i++) {
    last = sh(['sshpass', '-e', 'ssh', ...sshOptions, '-o', 'PubkeyAuthentication=no', '-p', String(port), 'root@127.0.0.1', command], {
      SSHPASS: password,
    })
    if (last.code === 0) return last.out
    await Bun.sleep(3000)
  }
  throw new Error(`ssh with password failed: ${last.err}`)
}

// ---- state shared by the steps -------------------------------------------------

const admin = new Client(base)
const user = new Client(base)
const keyDir = mkdtempSync(join(tmpdir(), 'boukarou-e2e-key-'))
const keyFile = join(keyDir, 'id_ed25519')
let adminPassword = ''
let userId = 0
const userPassword = 'e2e-user-password-1'
const c: Record<'ubuntu' | 'debian' | 'alpine', Instance> = {} as never

afterAll(() => {
  // Leave nothing behind, even when a step failed.
  for (const name of ['e2e-ubuntu', 'e2e-debian', 'e2e-alpine']) lxc('delete', name, '--force')
})

// ---- the scenario --------------------------------------------------------------

describe('Boukarou on LXD', () => {
  test('the server is up and LXD is ready with the scratch project and bridge', async () => {
    const health = await new Client(base).get('/api/health')
    expect(health.data.ok).toBe(true)
    expect(lxc('project', 'show', project).code).toBe(0)
    expect(sh(['lxc', 'network', 'show', env.BOUKAROU_NETWORK!]).code).toBe(0)
    const profile = lxc('profile', 'show', 'default').out
    expect(profile).toContain(`network: ${env.BOUKAROU_NETWORK}`)
  })

  test('admin bootstrap: initial password, wrong password refused, sign-in works', async () => {
    adminPassword = readFileSync(join(dataDir, 'initial-admin-password'), 'utf8').trim()
    expect(adminPassword).toHaveLength(20)
    const wrong = await new Client(base).post('/api/auth/login', { username: 'admin', password: `${adminPassword}x` })
    expect(wrong.status).toBe(401)
    expect(wrong.data.code).toBe('bad_credentials')
    const r = await admin.login('admin', adminPassword)
    expect(r.data.user.role).toBe('admin')

    const overview = await admin.get('/api/admin/overview')
    expect(overview.data.runtime).toMatchObject({ ok: true })
    expect(overview.data.project).toBe(project)
    expect(overview.data.pool.total).toBeGreaterThan(0)
  })

  test('the administrator creates a user with limits', async () => {
    const r = await admin.post('/api/admin/users', {
      username: 'e2e-user',
      password: userPassword,
      mustChange: false,
      limits: { max_instances: 2, max_cpu: 2, max_memory_mb: 1024, max_disk_gb: 10, max_snapshots: 1, max_domains: 1 },
    })
    expect(r.status).toBe(201)
    userId = r.data.user.id
  })

  test('the user signs in, sees the images and no admin console', async () => {
    const r = await user.login('e2e-user', userPassword)
    expect(r.data.user).toMatchObject({ role: 'user', limits: { max_instances: 2, max_cpu: 2 } })
    expect((await user.get('/api/admin/overview')).status).toBe(404)
    const images = (await user.get('/api/images')).data.images.map((i: { id: string }) => i.id)
    for (const id of ['ubuntu-24.04', 'debian-12', 'alpine-3.24']) expect(images).toContain(id)
  })

  test('containers are created from Ubuntu 24.04, Debian 12 and Alpine 3.24', async () => {
    expect(sh(['ssh-keygen', '-q', '-t', 'ed25519', '-N', '', '-C', 'e2e', '-f', keyFile]).code).toBe(0)
    const sshKey = readFileSync(`${keyFile}.pub`, 'utf8').trim()
    const ubuntu = await user.post('/api/instances', { name: 'e2e-ubuntu', imageId: 'ubuntu-24.04', cpu: 1, memoryMb: 512, diskGb: 4, sshKey })
    expect(ubuntu.status).toBe(201)
    expect(ubuntu.data.instance.status).toBe('creating')
    c.ubuntu = ubuntu.data.instance
    const debian = await user.post('/api/instances', { name: 'e2e-debian', imageId: 'debian-12', cpu: 1, memoryMb: 512, diskGb: 4 })
    expect(debian.status).toBe(201)
    c.debian = debian.data.instance
    // The administrator has no limits.
    const alpine = await admin.post('/api/instances', { name: 'e2e-alpine', imageId: 'alpine-3.24', cpu: 4, memoryMb: 256, diskGb: 2 })
    expect(alpine.status).toBe(201)
    c.alpine = alpine.data.instance
    expect(new Set([c.ubuntu.sshPort, c.debian.sshPort, c.alpine.sshPort]).size).toBe(3)
  })

  test('limits: a third container and a duplicate name are refused', async () => {
    const third = await user.post('/api/instances', { name: 'e2e-third', imageId: 'debian-12', cpu: 1, memoryMb: 128, diskGb: 1 })
    expect(third.status).toBe(403)
    expect(third.data).toMatchObject({ code: 'quota', error: 'This exceeds your instance limit (2 used of 2).' })
    const dup = await admin.post('/api/instances', { name: 'e2e-ubuntu', imageId: 'debian-12', cpu: 1, memoryMb: 128, diskGb: 1 })
    expect(dup.status).toBe(409)
  })

  test(
    'all three containers finish provisioning and run',
    async () => {
      for (const [k, client] of [['ubuntu', user], ['debian', user], ['alpine', admin]] as const) {
        const r = await waitForStatus(client, c[k].id, 'running', 20 * MINUTE)
        c[k] = r.instance
        expect(r.live?.status).toBe('running')
        expect(r.instance.ipv4).toMatch(/^\d+\.\d+\.\d+\.\d+$/)
        expect(r.live?.ipv4).toBe(r.instance.ipv4)
        expect(lxc('list', c[k].name, '--format', 'csv', '-c', 's').out.trim()).toBe('RUNNING')
      }
      // Resources were applied to the LXD instances.
      expect(lxc('config', 'get', 'e2e-ubuntu', 'limits.cpu').out.trim()).toBe('1')
      expect(lxc('config', 'get', 'e2e-ubuntu', 'limits.memory').out.trim()).toBe('512MiB')
      expect(lxc('config', 'get', 'e2e-ubuntu', 'user.boukarou.id').out.trim()).toBe(c.ubuntu.id)
    },
    25 * MINUTE,
  )

  test('listings: the user sees their two containers and usage, the admin sees all three', async () => {
    const mine = await user.get('/api/overview')
    expect(mine.data.instances.map((i: Instance) => i.name).sort()).toEqual(['e2e-debian', 'e2e-ubuntu'])
    expect(mine.data.usage).toEqual({ instances: 2, cpu: 2, memoryMb: 1024, diskGb: 8 })
    const all = await admin.get('/api/admin/instances')
    const names = all.data.instances
      .filter((i: Instance) => i.name.startsWith('e2e-'))
      .map((i: Instance & { owner: { username: string } }) => `${i.name}:${i.owner.username}`)
      .sort()
    expect(names).toEqual(['e2e-alpine:admin', 'e2e-debian:e2e-user', 'e2e-ubuntu:e2e-user'])
    const detail = await admin.get(`/api/admin/users/${userId}`)
    expect(detail.data.user.usage).toMatchObject({ instances: 2, cpu: 2 })
    // Another user's container is invisible.
    expect((await user.get(`/api/instances/${c.alpine.id}`)).status).toBe(404)
  })

  test('the generated root password is revealed once, to the owner only', async () => {
    expect((await admin.post(`/api/instances/${c.debian.id}/initial-password`)).status).toBe(403)
    const first = await user.post(`/api/instances/${c.debian.id}/initial-password`)
    expect(first.data.password).toMatch(/^\S{18}$/)
    expect((await user.post(`/api/instances/${c.debian.id}/initial-password`)).data.password).toBeNull()
    const out = await sshWithPassword(c.debian.sshPort, first.data.password, 'cat /etc/os-release')
    expect(out).toContain('ID=debian')
  }, 3 * MINUTE)

  test('SSH works with the key given at creation', async () => {
    const out = await sshWithKey(c.ubuntu.sshPort, '. /etc/os-release && echo "$ID $VERSION_ID"')
    expect(out.trim()).toBe('ubuntu 24.04')
  }, 2 * MINUTE)

  test('the browser console runs commands in the container (Ubuntu, Alpine)', async () => {
    const out = await consoleRun(user, c.ubuntu.id, 'echo console-$((6*7)) && hostname', /console-42/)
    expect(out).toContain('console-42')
    const alpine = await consoleRun(admin, c.alpine.id, 'cat /etc/alpine-release; echo alpine-$((40+2))', /alpine-42/)
    expect(alpine).toMatch(/3\.24/)
  }, 3 * MINUTE)

  test('the console refuses another user, anonymous and cross-site connections', async () => {
    const url = `${base}/api/instances/${c.alpine.id}/terminal`
    expect((await fetch(url, { headers: { cookie: user.cookie } })).status).toBe(404)
    expect((await fetch(url)).status).toBe(401)
    expect((await fetch(url, { headers: { cookie: admin.cookie, origin: 'https://evil.example' } })).status).toBe(403)
  })

  test('power actions: stop, start, restart, freeze, unfreeze', async () => {
    const act = async (action: string) => {
      const r = await user.post(`/api/instances/${c.debian.id}/actions`, { action })
      expect(r.status, `${action}: ${JSON.stringify(r.data)}`).toBe(200)
      return r.data.instance.status as string
    }
    const lxdStatus = () => lxc('list', 'e2e-debian', '--format', 'csv', '-c', 's').out.trim()
    expect(await act('stop')).toBe('stopped')
    expect(lxdStatus()).toBe('STOPPED')
    expect((await user.post(`/api/instances/${c.debian.id}/actions`, { action: 'stop' })).data.code).toBe('bad_state')
    expect(await act('start')).toBe('running')
    expect(lxdStatus()).toBe('RUNNING')
    expect(await act('restart')).toBe('running')
    expect(lxdStatus()).toBe('RUNNING')
    expect(await act('freeze')).toBe('frozen')
    expect(lxdStatus()).toBe('FROZEN')
    expect(await act('unfreeze')).toBe('running')
    expect(lxdStatus()).toBe('RUNNING')
    expect((await user.post(`/api/instances/${c.debian.id}/actions`, { action: 'explode' })).status).toBe(404)
  }, 5 * MINUTE)

  test('limits: resizing beyond the vCPU or disk limit is refused; within the limit it applies', async () => {
    const cpu = await user.post(`/api/instances/${c.ubuntu.id}/resize`, { cpu: 2 })
    expect(cpu.status).toBe(403)
    expect(cpu.data.error).toBe('This exceeds your vCPU limit (1 used of 2).')
    expect((await user.post(`/api/instances/${c.ubuntu.id}/resize`, { diskGb: 7 })).data.code).toBe('quota')
    expect((await user.post(`/api/instances/${c.ubuntu.id}/resize`, { diskGb: 3 })).data.code).toBe('disk_shrink')
    const ok = await user.post(`/api/instances/${c.ubuntu.id}/resize`, { memoryMb: 384, diskGb: 5 })
    expect(ok.status).toBe(200)
    expect(ok.data.instance).toMatchObject({ memoryMb: 384, diskGb: 5 })
    expect(lxc('config', 'get', 'e2e-ubuntu', 'limits.memory').out.trim()).toBe('384MiB')
    const detail = await user.get(`/api/instances/${c.ubuntu.id}`)
    if (detail.data.diskQuotaEnforced) expect(lxc('config', 'device', 'get', 'e2e-ubuntu', 'root', 'size').out.trim()).toBe('5GiB')
  })

  test('snapshots: create, limit, restore and delete', async () => {
    const id = c.ubuntu.id
    await sshWithKey(c.ubuntu.sshPort, 'echo before > /root/marker')
    expect((await user.post(`/api/instances/${id}/snapshots`, { name: 'bad name' })).data.code).toBe('bad_snapshot')
    const created = await user.post(`/api/instances/${id}/snapshots`, { name: 'snap1' })
    expect(created.status).toBe(201)
    const list = (await user.get(`/api/instances/${id}/snapshots`)).data.snapshots
    expect(list.map((s: { name: string }) => s.name)).toEqual(['snap1'])
    expect(lxc('info', 'e2e-ubuntu').out).toContain('snap1')
    const second = await user.post(`/api/instances/${id}/snapshots`, { name: 'snap2' })
    expect(second.status).toBe(403)
    expect(second.data.code).toBe('quota')

    await sshWithKey(c.ubuntu.sshPort, 'echo after > /root/marker')
    const restored = await user.post(`/api/instances/${id}/snapshots/snap1/restore`)
    expect(restored.status, JSON.stringify(restored.data)).toBe(200)
    // The file written after the snapshot is gone: the container is back in the snapshot's state.
    let marker = lxc('exec', 'e2e-ubuntu', '--', 'cat', '/root/marker')
    for (let i = 0; i < 10 && marker.code !== 0; i++) {
      await Bun.sleep(2000)
      marker = lxc('exec', 'e2e-ubuntu', '--', 'cat', '/root/marker')
    }
    const state = `exit ${marker.code}: ${marker.err}\n${lxc('list', 'e2e-ubuntu', '--format', 'csv', '-c', 'ns').out}`
    expect(marker.out.trim(), state).toBe('before')
    expect((await user.get(`/api/instances/${id}`)).data.instance.status).toBe('running')

    expect((await user.del(`/api/instances/${id}/snapshots/snap1`)).status).toBe(200)
    expect((await user.get(`/api/instances/${id}/snapshots`)).data.snapshots).toEqual([])
  }, 5 * MINUTE)

  test('the root password can be reset and works over SSH', async () => {
    const r = await user.post(`/api/instances/${c.debian.id}/root-password`)
    expect(r.status).toBe(200)
    const out = await sshWithPassword(c.debian.sshPort, r.data.password, 'whoami')
    expect(out.trim()).toBe('root')
  }, 3 * MINUTE)

  test('metrics are collected and the activity log is filled', async () => {
    const deadline = Date.now() + 3 * MINUTE
    let points: { memUsed: number; processes: number }[] = []
    while (Date.now() < deadline) {
      points = (await user.get(`/api/instances/${c.ubuntu.id}/metrics?range=1h`)).data.points
      if (points.length) break
      await Bun.sleep(5000)
    }
    expect(points.length).toBeGreaterThan(0)
    expect(points.at(-1)!.memUsed).toBeGreaterThan(0)
    expect(points.at(-1)!.processes).toBeGreaterThan(0)
    for (const range of ['6h', '24h', '7d', 'bogus']) expect((await user.get(`/api/instances/${c.ubuntu.id}/metrics?range=${range}`)).status).toBe(200)

    const events = (await user.get(`/api/instances/${c.ubuntu.id}/events`)).data.events.map((e: { action: string }) => e.action)
    for (const a of ['instance.create', 'instance.ready', 'instance.resize', 'snapshot.create', 'snapshot.restore', 'snapshot.delete', 'terminal.open']) {
      expect(events).toContain(a)
    }
    const overview = await admin.get('/api/admin/overview')
    expect(overview.data.counts.running).toBeGreaterThanOrEqual(3)
  }, 4 * MINUTE)

  test('custom domains report that nginx and certbot are missing on this host', async () => {
    const r = await user.get(`/api/instances/${c.ubuntu.id}/domains`)
    expect(r.data.available).toBe(false)
    expect(r.data.reason).toContain('nginx')
    const add = await user.post(`/api/instances/${c.ubuntu.id}/domains`, { domain: 'app.example.com', port: 80 })
    expect(add.status).toBe(503)
  })

  test('reinstall gives a fresh system', async () => {
    await consoleRun(admin, c.alpine.id, 'touch /root/old-file && echo touched-$((1+1))', /touched-2/)
    expect((await admin.post(`/api/instances/${c.alpine.id}/reinstall`, { confirm: 'wrong' })).data.code).toBe('confirm')
    const r = await admin.post(`/api/instances/${c.alpine.id}/reinstall`, { confirm: 'e2e-alpine', imageId: 'alpine-3.24' })
    expect(r.status).toBe(200)
    await waitForStatus(admin, c.alpine.id, 'running', 10 * MINUTE)
    expect(lxc('exec', 'e2e-alpine', '--', 'ls', '/root').code).toBe(0)
    expect(lxc('exec', 'e2e-alpine', '--', 'ls', '/root/old-file').err).toContain('No such file')
  }, 12 * MINUTE)

  test('containers are deleted, with their SSH ports', async () => {
    expect((await user.del(`/api/instances/${c.ubuntu.id}`, { confirm: 'nope' })).data.code).toBe('confirm')
    for (const [k, client] of [['ubuntu', user], ['debian', user], ['alpine', admin]] as const) {
      const r = await client.del(`/api/instances/${c[k].id}`, { confirm: c[k].name })
      expect(r.status, JSON.stringify(r.data)).toBe(200)
      expect((await client.get(`/api/instances/${c[k].id}`)).status).toBe(404)
    }
    expect(lxc('list', '--format', 'csv', '-c', 'n').out).not.toContain('e2e-')
    expect((await admin.get('/api/admin/instances')).data.instances.filter((i: Instance) => i.name.startsWith('e2e-'))).toEqual([])
    expect((await user.get('/api/overview')).data.usage).toEqual({ instances: 0, cpu: 0, memoryMb: 0, diskGb: 0 })
  }, 5 * MINUTE)

  test('the user signs out; the old session no longer works', async () => {
    const cookie = user.cookie
    expect((await user.post('/api/auth/logout')).status).toBe(200)
    const replay = new Client(base)
    replay.cookie = cookie
    expect((await replay.get('/api/overview')).status).toBe(401)
  })

  test('the administrator deletes the user', async () => {
    expect((await admin.del(`/api/admin/users/${userId}`, { confirm: 'e2e-user' })).status).toBe(200)
    expect((await new Client(base).post('/api/auth/login', { username: 'e2e-user', password: userPassword })).status).toBe(401)
  })

  test('reset-admin-password on the command line replaces the password and signs the admin out', async () => {
    const p = Bun.spawnSync(['bun', 'server/cli.ts', 'reset-admin-password'], { cwd: repo, stdout: 'pipe', stderr: 'pipe' })
    const out = p.stdout.toString()
    expect(p.exitCode, p.stderr.toString()).toBe(0)
    const fresh = /password: (\S+)/.exec(out)?.[1] ?? ''
    expect(fresh).toHaveLength(20)
    expect((await admin.get('/api/admin/overview')).status).toBe(401)
    expect((await new Client(base).post('/api/auth/login', { username: 'admin', password: adminPassword })).status).toBe(401)
    const again = new Client(base)
    expect((await again.login('admin', fresh)).data.user.role).toBe('admin')
  })
})
