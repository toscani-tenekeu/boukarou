import './setup.ts'
import { randomUUID } from 'node:crypto'
import { describe, expect, setSystemTime, test } from 'bun:test'
import { config } from '../../server/config.ts'
import { allSettings, db, DEFAULT_SETTINGS, getSetting, now, setSetting, tx } from '../../server/db.ts'
import { normalizeDomain } from '../../server/domains.ts'
import { HttpError } from '../../server/errors.ts'
import { availableImages, IMAGES, imageById } from '../../server/images.ts'
import * as lxd from '../../server/lxd.ts'
import { period, series } from '../../server/metrics.ts'

describe('configuration from the environment', () => {
  test('uses the scratch project, bridge and data directory', () => {
    expect(config.project).toBe('boukarou-unit')
    expect(config.network).toBe('bkunitbr0')
    expect(config.manageUfw).toBe(false)
    expect(config.dbFile).toBe(`${config.dataDir}/panel.db`)
  })
})

describe('LXD helpers', () => {
  test('mapStatus', () => {
    expect(lxd.mapStatus('Running')).toBe('running')
    expect(lxd.mapStatus('STOPPED')).toBe('stopped')
    expect(lxd.mapStatus('Frozen')).toBe('frozen')
    expect(lxd.mapStatus('Error')).toBe('failed')
    expect(lxd.mapStatus('Starting')).toBe('unknown')
    expect(lxd.mapStatus(undefined)).toBe('unknown')
  })

  test('addressesOf picks the first global IPv4 and IPv6, ignoring loopback and link-local', () => {
    const state: lxd.LxdState = {
      network: {
        lo: { addresses: [{ family: 'inet', scope: 'global', address: '127.0.0.9' }] },
        eth0: {
          addresses: [
            { family: 'inet6', scope: 'link', address: 'fe80::1' },
            { family: 'inet', scope: 'global', address: '10.20.30.40' },
            { family: 'inet6', scope: 'global', address: 'fd42::40' },
            { family: 'inet', scope: 'global', address: '10.20.30.41' },
          ],
        },
      },
    }
    expect(lxd.addressesOf(state)).toEqual({ ipv4: '10.20.30.40', ipv6: 'fd42::40' })
    expect(lxd.addressesOf(null)).toEqual({ ipv4: null, ipv6: null })
  })

  test('the console command stays inside the panel project and never uses a host shell', () => {
    const cmd = lxd.shellCommand('web-1')
    expect(cmd[0]).toBe('/bin/false') // BOUKAROU_LXC_BINARY
    expect(cmd.slice(1, 3)).toEqual(['exec', 'web-1'])
    expect(cmd).toContain('--project')
    expect(cmd[cmd.indexOf('--project') + 1]).toBe('boukarou-unit')
    expect(cmd).toContain('--force-interactive')
  })

  test('a failing lxc surfaces as an LxdError, not a crash', async () => {
    await expect(lxd.run(['list'])).rejects.toBeInstanceOf(lxd.LxdError)
    expect(await lxd.getInstance('anything')).toBeNull()
    expect((await lxd.runtimeInfo()).ok).toBe(false)
    expect(await lxd.supportsDiskQuota()).toBe(false)
  })
})

describe('custom domain names', () => {
  test('are normalised to lower-case ASCII', () => {
    expect(normalizeDomain(' App.Example.COM. ')).toBe('app.example.com')
    expect(normalizeDomain('café.example.com')).toBe('xn--caf-dma.example.com')
  })

  test.each(['', 'localhost', 'example', '-a.example.com', 'a..example.com', 'a_b.example.com', 'example.123', '1.2.3.4', 'a b.com', `${'a'.repeat(64)}.com`])(
    'refuses %p',
    (value) => {
      expect(() => normalizeDomain(value)).toThrow(HttpError)
    },
  )
})

describe('settings', () => {
  test('fall back to defaults and can be changed', () => {
    expect(getSetting('ssh_port_start')).toBe('2200')
    expect(getSetting('no-such-setting')).toBe('')
    setSetting('public_host', '203.0.113.7')
    expect(getSetting('public_host')).toBe('203.0.113.7')
    expect(allSettings()).toMatchObject({ ...DEFAULT_SETTINGS, public_host: '203.0.113.7' })
    setSetting('public_host', '')
  })

  test('tx rolls back everything when the function throws', () => {
    expect(() =>
      tx(() => {
        setSetting('acme_email', 'rollback@example.com')
        throw new Error('boom')
      }),
    ).toThrow('boom')
    expect(getSetting('acme_email')).toBe('')
    tx(() => setSetting('acme_email', 'kept@example.com'))
    expect(getSetting('acme_email')).toBe('kept@example.com')
    setSetting('acme_email', '')
  })
})

describe('image catalogue', () => {
  test('ids are unique and every image has an LXD alias', () => {
    expect(new Set(IMAGES.map((i) => i.id)).size).toBe(IMAGES.length)
    for (const i of IMAGES) expect(i.alias).toMatch(/^(ubuntu|images):\S+$/)
    expect(imageById('ubuntu-24.04')?.alias).toBe('ubuntu:24.04')
    expect(imageById('nope')).toBeNull()
    expect(imageById(undefined)).toBeNull()
  })

  test('images the administrator turned off are not offered', () => {
    setSetting('disabled_images', JSON.stringify(['ubuntu-22.04', 'arch']))
    const ids = availableImages().map((i) => i.id)
    expect(ids).not.toContain('ubuntu-22.04')
    expect(ids).not.toContain('arch')
    expect(ids).toContain('ubuntu-24.04')
    setSetting('disabled_images', 'not json')
    expect(availableImages()).toHaveLength(IMAGES.length)
    setSetting('disabled_images', '[]')
  })
})

describe('metrics', () => {
  test('the traffic period is the UTC calendar month', () => {
    expect(period(Date.UTC(2026, 10, 30, 23, 59))).toBe('2026-11')
    expect(period(Date.UTC(2026, 11, 1, 0, 0))).toBe('2026-12')
  })

  test('series returns raw points for short ranges and averages long ones', () => {
    const t0 = Date.UTC(2026, 0, 1)
    setSystemTime(new Date(t0))
    const uid = Number(
      db.query("INSERT INTO users(username, password_hash, role, created_at) VALUES('metrics-owner', 'x', 'user', ?)").run(now()).lastInsertRowid,
    )
    const id = randomUUID()
    db.query(
      "INSERT INTO instances(id,user_id,name,image,cpu,memory_mb,disk_gb,status,created_at,updated_at) VALUES(?,?,?,'ubuntu-24.04',1,512,5,'running',?,?)",
    ).run(id, uid, `m${id.slice(0, 8)}`, now(), now())
    const insert = db.query(
      'INSERT INTO metrics(instance_id, at, cpu_pct, mem_used, mem_total, disk_used, rx_bps, tx_bps, processes) VALUES(?,?,?,?,?,?,?,?,?)',
    )
    // One reading a minute for 6 hours: CPU alternates 10 and 30.
    for (let m = 0; m < 360; m++) insert.run(id, t0 - (360 - m) * 60_000, m % 2 ? 30 : 10, 1000, 4000, 500, 100, 200, 7)

    const hour = series(id, 3600e3)
    expect(hour.length).toBe(60)
    expect(hour[0]).toMatchObject({ memUsed: 1000, memTotal: 4000, diskUsed: 500, rx: 100, tx: 200, processes: 7 })

    // 6-minute buckets of six readings each: every average is exactly 20.
    const six = series(id, 6 * 3600e3, 60)
    expect(six.length).toBe(60)
    for (const p of six) expect(p.cpu).toBe(20)
    expect(series(randomUUID(), 3600e3)).toEqual([])
    setSystemTime()
  })
})
