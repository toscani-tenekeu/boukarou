import './setup.ts'
import { randomUUID } from 'node:crypto'
import { describe, expect, test } from 'bun:test'
import { hashPasswordSync } from '../../server/auth.ts'
import { db, now, userById, type UserRow } from '../../server/db.ts'
import { HttpError } from '../../server/errors.ts'
import * as inst from '../../server/instances.ts'

type Limits = Partial<Pick<UserRow, 'max_instances' | 'max_cpu' | 'max_memory_mb' | 'max_disk_gb' | 'max_snapshots'>>

function makeUser(username: string, limits: Limits = {}, role: 'admin' | 'user' = 'user') {
  const r = db
    .query(
      `INSERT INTO users(username, password_hash, role, created_at, max_instances, max_cpu, max_memory_mb, max_disk_gb, max_snapshots)
       VALUES(?,?,?,?,?,?,?,?,?)`,
    )
    .run(
      username,
      hashPasswordSync('irrelevant-password'),
      role,
      now(),
      limits.max_instances ?? null,
      limits.max_cpu ?? null,
      limits.max_memory_mb ?? null,
      limits.max_disk_gb ?? null,
      limits.max_snapshots ?? null,
    )
  return userById(Number(r.lastInsertRowid))!
}

let port = 40000
function addInstance(user: UserRow, cpu: number, memory_mb: number, disk_gb: number) {
  const id = randomUUID()
  db.query(
    `INSERT INTO instances(id,user_id,name,image,cpu,memory_mb,disk_gb,status,ssh_port,created_at,updated_at)
     VALUES(?,?,?,?,?,?,?,'running',?,?,?)`,
  ).run(id, user.id, `c${id.slice(0, 8)}`, 'ubuntu-24.04', cpu, memory_mb, disk_gb, port++, now(), now())
  return id
}

function httpError(fn: () => unknown) {
  try {
    fn()
  } catch (error) {
    if (error instanceof HttpError) return error
    throw error
  }
  throw new Error('expected an HttpError')
}

async function httpErrorAsync(fn: () => Promise<unknown>) {
  try {
    await fn()
  } catch (error) {
    if (error instanceof HttpError) return error
    throw error
  }
  throw new Error('expected an HttpError')
}

describe('usage', () => {
  test('sums containers, vCPU, memory and disk per user, optionally leaving one out', () => {
    const u = makeUser('usage-sum')
    expect(inst.usage(u.id)).toEqual({ instances: 0, cpu: 0, memory_mb: 0, disk_gb: 0 })
    const a = addInstance(u, 1, 512, 5)
    addInstance(u, 2, 1024, 10)
    expect(inst.usage(u.id)).toEqual({ instances: 2, cpu: 3, memory_mb: 1536, disk_gb: 15 })
    expect(inst.usage(u.id, a)).toEqual({ instances: 1, cpu: 2, memory_mb: 1024, disk_gb: 10 })
  })
})

describe('assertQuota', () => {
  test('allows exactly up to each limit and refuses one more', () => {
    const u = makeUser('quota-edge', { max_instances: 2, max_cpu: 3, max_memory_mb: 2048, max_disk_gb: 20 })
    addInstance(u, 1, 1024, 10)
    expect(() => inst.assertQuota(u, { cpu: 2, memory_mb: 1024, disk_gb: 10, newInstance: true })).not.toThrow()

    const cpu = httpError(() => inst.assertQuota(u, { cpu: 3, memory_mb: 1, disk_gb: 1, newInstance: true }))
    expect(cpu.status).toBe(403)
    expect(cpu.code).toBe('quota')
    expect(cpu.message).toBe('This exceeds your vCPU limit (1 used of 3).')
    expect(httpError(() => inst.assertQuota(u, { cpu: 1, memory_mb: 1025, disk_gb: 1, newInstance: true })).message).toContain('memory (MB)')
    expect(httpError(() => inst.assertQuota(u, { cpu: 1, memory_mb: 1, disk_gb: 11, newInstance: true })).message).toContain('disk (GB)')

    addInstance(u, 1, 512, 5)
    const count = httpError(() => inst.assertQuota(u, { cpu: 0, memory_mb: 0, disk_gb: 0, newInstance: true }))
    expect(count.message).toBe('This exceeds your instance limit (2 used of 2).')
  })

  test('a limit of zero forbids, an empty limit is unlimited', () => {
    const none = makeUser('quota-zero', { max_instances: 0 })
    expect(httpError(() => inst.assertQuota(none, { cpu: 1, memory_mb: 128, disk_gb: 1, newInstance: true })).code).toBe('quota')
    const free = makeUser('quota-free')
    for (let i = 0; i < 5; i++) addInstance(free, 64, 65536, 500)
    expect(() => inst.assertQuota(free, { cpu: 256, memory_mb: 1 << 20, disk_gb: 10_000, newInstance: true })).not.toThrow()
  })

  test('a resize counts the other containers only and does not count a new instance', () => {
    const u = makeUser('quota-resize', { max_instances: 1, max_cpu: 4 })
    const id = addInstance(u, 2, 512, 5)
    expect(() => inst.assertQuota(u, { cpu: 4, memory_mb: 512, disk_gb: 5, newInstance: false, exceptId: id })).not.toThrow()
    expect(httpError(() => inst.assertQuota(u, { cpu: 5, memory_mb: 512, disk_gb: 5, newInstance: false, exceptId: id })).code).toBe('quota')
  })

  test('the administrator has no limits even when columns are set', () => {
    const a = makeUser('quota-admin', { max_instances: 0, max_cpu: 0 }, 'admin')
    expect(() => inst.assertQuota(a, { cpu: 64, memory_mb: 99999, disk_gb: 999, newInstance: true })).not.toThrow()
  })
})

describe('createInstance input validation (before anything reaches LXD)', () => {
  const valid = { name: 'web-1', imageId: 'ubuntu-24.04', cpu: 1, memoryMb: 512, diskGb: 5 }

  test.each([
    [{ name: 'my web' }, 'bad_name'],
    [{ name: 'ab' }, 'bad_name'],
    [{ name: '1web' }, 'bad_name'],
    [{ name: 'web-' }, 'bad_name'],
    [{ name: 'web_1' }, 'bad_name'],
    [{ name: 'a'.repeat(33) }, 'bad_name'],
    [{ imageId: 'windows-11' }, 'bad_image'],
    [{ imageId: undefined }, 'bad_image'],
    [{ cpu: 0 }, 'bad_cpu'],
    [{ cpu: 1.5 }, 'bad_cpu'],
    [{ cpu: 257 }, 'bad_cpu'],
    [{ cpu: 'two' }, 'bad_cpu'],
    [{ memoryMb: 127 }, 'bad_memory'],
    [{ diskGb: 0 }, 'bad_disk'],
    [{ sshKey: 'not a key' }, 'bad_key'],
    [{ sshKey: 'ssh-ed25519 AAAA\nssh-rsa AAAA' }, 'bad_key'],
  ] as [Record<string, unknown>, string][])('%o is refused with %s', async (patch, code) => {
    const u = makeUser(`val-${code}-${Math.random().toString(36).slice(2, 8)}`)
    const error = await httpErrorAsync(() => inst.createInstance(u, { ...valid, ...patch }))
    expect(error.status).toBe(400)
    expect(error.code).toBe(code)
    expect(inst.usage(u.id).instances).toBe(0)
  })

  test('a request over the limit is refused and nothing is recorded', async () => {
    const u = makeUser('val-quota', { max_instances: 1 })
    addInstance(u, 1, 512, 5)
    const error = await httpErrorAsync(() => inst.createInstance(u, valid))
    expect(error.status).toBe(403)
    expect(error.code).toBe('quota')
    expect(inst.usage(u.id).instances).toBe(1)
  })

  test('container names must be unique', async () => {
    const owner = makeUser('val-dup-owner')
    addInstance(owner, 1, 512, 5)
    const taken = db.query<{ name: string }, [number]>('SELECT name FROM instances WHERE user_id = ?').get(owner.id)!.name
    const u = makeUser('val-dup')
    const error = await httpErrorAsync(() => inst.createInstance(u, { ...valid, name: taken }))
    expect(error.code).toBe('name_taken')
  })
})

describe('name patterns', () => {
  test('snapshot names', () => {
    for (const ok of ['snap1', 'before-upgrade', 'v1.2_final', 'A']) expect(inst.SNAP_RE.test(ok)).toBe(true)
    for (const bad of ['', '-x', '.x', 'a/b', 'a b', '../x', 'x'.repeat(64)]) expect(inst.SNAP_RE.test(bad)).toBe(false)
  })

  test('SSH public keys', () => {
    const body = 'AAAAC3NzaC1lZDI1NTE5AAAAIGx1Y2t5IGtleSBmb3IgdGVzdHMgb25seSAxMjM0'
    for (const ok of [
      `ssh-ed25519 ${body}`,
      `ssh-ed25519 ${body} me@laptop`,
      `ssh-rsa ${body}`,
      `ecdsa-sha2-nistp256 ${body}`,
      `sk-ssh-ed25519@openssh.com ${body}`,
    ]) {
      expect(inst.SSH_KEY_RE.test(ok)).toBe(true)
    }
    for (const bad of ['', body, `ssh-foo ${body}`, `ssh-ed25519 ${body} a\nb`, `ssh-ed25519 ${body}; rm -rf /`]) {
      expect(inst.SSH_KEY_RE.test(bad)).toBe(false)
    }
  })
})

describe('one operation at a time per container', () => {
  test('a second lock is refused until the first is released', () => {
    const unlock = inst.lockInstance('lock-test', 'snapshot')
    expect(inst.busyOp('lock-test')).toBe('snapshot')
    const error = httpError(() => inst.lockInstance('lock-test', 'delete'))
    expect(error.status).toBe(409)
    expect(error.code).toBe('busy')
    unlock()
    expect(inst.busyOp('lock-test')).toBeNull()
    inst.lockInstance('lock-test', 'delete')()
  })
})

describe('public instance shape', () => {
  test('never exposes the one-time root password', () => {
    const u = makeUser('shape-inst')
    const id = addInstance(u, 1, 512, 5)
    db.query("UPDATE instances SET root_password_once = 'secret-once-123' WHERE id = ?").run(id)
    const pub = inst.publicInstance(inst.getRow(id)!)
    expect(JSON.stringify(pub)).not.toContain('secret-once-123')
    expect(pub.passwordPending).toBe(true)
    expect(pub.image).toEqual({ id: 'ubuntu-24.04', family: 'ubuntu', name: 'Ubuntu', version: '24.04 LTS' })
  })
})
