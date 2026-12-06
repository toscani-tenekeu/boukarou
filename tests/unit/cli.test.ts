// The `boukarou` command line (server/cli.ts) against its own throw-away data directory.
import './setup.ts'
import { Database } from 'bun:sqlite'
import { existsSync, mkdtempSync, readFileSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { describe, expect, test } from 'bun:test'
import { root } from '../../server/config.ts'

const dataDir = mkdtempSync(join(tmpdir(), 'boukarou-cli-'))
const env = {
  ...process.env,
  NODE_ENV: 'production',
  BOUKAROU_DATA_DIR: dataDir,
  BOUKAROU_LXC_BINARY: '/bin/false',
  BOUKAROU_PROJECT: 'boukarou-cli-test',
  BOUKAROU_NETWORK: 'bkclibr0',
}

function cli(...args: string[]) {
  const p = Bun.spawnSync(['bun', join(root, 'server/cli.ts'), ...args], { env, stdout: 'pipe', stderr: 'pipe', stdin: 'ignore' })
  return { code: p.exitCode, out: p.stdout.toString(), err: p.stderr.toString() }
}

const passwordFrom = (out: string) => /password: (\S+)/.exec(out)?.[1] ?? ''
const adminHash = () => {
  const db = new Database(join(dataDir, 'panel.db'), { readonly: true })
  try {
    return db.query<{ password_hash: string }, []>("SELECT password_hash FROM users WHERE role = 'admin'").get()!.password_hash
  } finally {
    db.close()
  }
}

describe('boukarou CLI', () => {
  test('without a command it prints the usage and exits 0; an unknown command exits 1', () => {
    const help = cli()
    expect(help.code).toBe(0)
    for (const c of ['reset-admin-password', 'reset-password', 'users', 'set-public-host', 'info', 'doctor', 'update', 'logs', 'uninstall']) {
      expect(help.out).toContain(c)
    }
    expect(cli('no-such-command').code).toBe(1)
  })

  test('init creates the single administrator with a random password, once', async () => {
    const first = cli('init')
    expect(first.code).toBe(0)
    expect(first.out).toContain('Administrator created.')
    const password = passwordFrom(first.out)
    expect(password).toHaveLength(20)
    const file = join(dataDir, 'initial-admin-password')
    expect(readFileSync(file, 'utf8').trim()).toBe(password)
    expect(statSync(file).mode & 0o777).toBe(0o600)
    expect(await Bun.password.verify(password, adminHash())).toBe(true)

    const again = cli('init')
    expect(again.out).toContain('Administrator already exists.')
    expect(passwordFrom(again.out)).toBe(password)
  })

  test('reset-admin-password sets a new password, removes the initial file and signs everyone out', async () => {
    const db = new Database(join(dataDir, 'panel.db'))
    db.query("INSERT INTO sessions(id, user_id, created_at, expires_at, last_seen_at) SELECT 'stale', id, 0, 9e15, 9e15 FROM users WHERE role = 'admin'").run()
    db.query("UPDATE users SET totp_enabled = 1, totp_secret = 'ABC', disabled = 1 WHERE role = 'admin'").run()
    db.close()

    const r = cli('reset-admin-password')
    expect(r.code).toBe(0)
    expect(r.out).toContain('Administrator password reset.')
    expect(r.out).toContain('username: admin')
    const password = passwordFrom(r.out)
    expect(password).toHaveLength(20)
    expect(await Bun.password.verify(password, adminHash())).toBe(true)
    expect(existsSync(join(dataDir, 'initial-admin-password'))).toBe(false)

    const check = new Database(join(dataDir, 'panel.db'), { readonly: true })
    expect(check.query("SELECT 1 FROM sessions WHERE id = 'stale'").get()).toBeNull()
    expect(check.query("SELECT totp_enabled, totp_secret, disabled FROM users WHERE role = 'admin'").get()).toEqual({
      totp_enabled: 0,
      totp_secret: null,
      disabled: 0,
    })
    check.close()
  })

  test('reset-password gives a user a new password they must change', async () => {
    const db = new Database(join(dataDir, 'panel.db'))
    db.query("INSERT INTO users(username, password_hash, role, created_at) VALUES('carol', 'x', 'user', 0)").run()
    db.close()
    const r = cli('reset-password', 'carol')
    expect(r.code).toBe(0)
    const password = /New password for carol: (\S+)/.exec(r.out)?.[1] ?? ''
    expect(password).toHaveLength(16)
    const check = new Database(join(dataDir, 'panel.db'), { readonly: true })
    const row = check.query<{ password_hash: string; must_change_password: number }, []>("SELECT * FROM users WHERE username = 'carol'").get()!
    check.close()
    expect(row.must_change_password).toBe(1)
    expect(await Bun.password.verify(password, row.password_hash)).toBe(true)
    expect(cli('reset-password', 'nobody').code).toBe(1)
  })

  test('users lists the accounts', () => {
    const r = cli('users')
    expect(r.out).toMatch(/^admin\s+admin/m)
    expect(r.out).toMatch(/^carol\s+user/m)
  })

  test('set-public-host validates and stores the address shown in SSH commands', () => {
    expect(cli('set-public-host', 'bad host!').code).toBe(1)
    expect(cli('set-public-host').code).toBe(1)
    const r = cli('set-public-host', '203.0.113.10')
    expect(r.code).toBe(0)
    expect(cli('info').out).toContain('public address : 203.0.113.10')
  })

  test('info shows the paths and LXD settings in use', () => {
    const r = cli('info')
    expect(r.code).toBe(0)
    expect(r.out).toContain(`data directory : ${dataDir}`)
    expect(r.out).toContain('LXD project    : boukarou-cli-test')
    expect(r.out).toContain('LXD network    : bkclibr0')
  })
})
