import './setup.ts'
import { afterEach, describe, expect, setSystemTime, test } from 'bun:test'
import * as auth from '../../server/auth.ts'
import { db, now, userById } from '../../server/db.ts'
import { totp } from '../lib/client.ts'

function makeUser(username: string, role: 'admin' | 'user' = 'user', password = 'correct horse battery') {
  const r = db
    .query("INSERT INTO users(username, password_hash, role, created_at, max_instances, max_cpu) VALUES(?, ?, ?, ?, 3, 4)")
    .run(username, auth.hashPasswordSync(password), role, now())
  return userById(Number(r.lastInsertRowid))!
}

afterEach(() => setSystemTime())

describe('password hashing', () => {
  test('hashes with Argon2id and verifies only the right password', async () => {
    const hash = await auth.hashPassword('a long secret phrase')
    expect(hash.startsWith('$argon2id$')).toBe(true)
    expect(await auth.verifyPassword('a long secret phrase', hash)).toBe(true)
    expect(await auth.verifyPassword('a long secret phrasE', hash)).toBe(false)
    expect(await auth.verifyPassword('', hash)).toBe(false)
  })

  test('two hashes of the same password differ (salted)', async () => {
    expect(await auth.hashPassword('same password')).not.toBe(await auth.hashPassword('same password'))
  })

  test('a missing or malformed stored hash never verifies and never throws', async () => {
    expect(await auth.verifyPassword('x', null)).toBe(false)
    expect(await auth.verifyPassword('x', undefined)).toBe(false)
    expect(await auth.verifyPassword('x', '')).toBe(false)
    expect(await auth.verifyPassword('x', 'not-a-hash')).toBe(false)
  })

  test('the sync hash used by the CLI verifies with the async verifier', async () => {
    expect(await auth.verifyPassword('from the cli', auth.hashPasswordSync('from the cli'))).toBe(true)
  })
})

describe('generated passwords', () => {
  test('have the requested length and avoid look-alike characters', () => {
    for (const length of [10, 16, 20, 64]) {
      const p = auth.generatePassword(length)
      expect(p).toHaveLength(length)
      expect(p).toMatch(/^[a-km-zA-HJ-NP-Z2-9]+$/)
      expect(p).not.toMatch(/[01lIO]/)
    }
  })

  test('are different every time', () => {
    const seen = new Set(Array.from({ length: 200 }, () => auth.generatePassword(20)))
    expect(seen.size).toBe(200)
  })
})

describe('input validation', () => {
  test('usernames', () => {
    for (const ok of ['bob', 'alice.smith', 'a_b-c', 'x23', 'a'.repeat(32)]) expect(auth.USERNAME_RE.test(ok)).toBe(true)
    for (const bad of ['', 'ab', '1bob', 'Bob', 'bob smith', 'bob@x', '-bob', 'a'.repeat(33), 'émile']) {
      expect(auth.USERNAME_RE.test(bad)).toBe(false)
    }
  })

  test('passwords are 10 to 200 characters of text', () => {
    expect(auth.validPassword('1234567890')).toBe(true)
    expect(auth.validPassword('x'.repeat(200))).toBe(true)
    expect(auth.validPassword('123456789')).toBe(false)
    expect(auth.validPassword('x'.repeat(201))).toBe(false)
    expect(auth.validPassword(1234567890)).toBe(false)
    expect(auth.validPassword(null)).toBe(false)
  })
})

describe('sessions', () => {
  test('a new session resolves to its user and records the sign-in time', () => {
    const u = makeUser('sess-basic')
    const token = auth.createSession(u.id, '10.0.0.1', 'test agent')
    expect(token.length).toBeGreaterThanOrEqual(40)
    expect(auth.sessionUser(token)?.id).toBe(u.id)
    expect(userById(u.id)!.last_login_at).not.toBeNull()
  })

  test('only a hash of the token is stored', () => {
    const u = makeUser('sess-hash')
    const token = auth.createSession(u.id, '10.0.0.1', '')
    expect(db.query('SELECT 1 FROM sessions WHERE id = ?').get(token)).toBeNull()
    expect(db.query<{ n: number }, [number]>('SELECT COUNT(*) AS n FROM sessions WHERE user_id = ?').get(u.id)!.n).toBe(1)
  })

  test('unknown, empty and destroyed tokens give no user', () => {
    const u = makeUser('sess-destroy')
    const token = auth.createSession(u.id, '', '')
    expect(auth.sessionUser(null)).toBeNull()
    expect(auth.sessionUser('nope')).toBeNull()
    auth.destroySession(token)
    expect(auth.sessionUser(token)).toBeNull()
  })

  test('sessions end after 24 hours idle and after 7 days in total', () => {
    const u = makeUser('sess-expiry')
    const start = Date.now()
    setSystemTime(new Date(start))
    const idle = auth.createSession(u.id, '', '')
    setSystemTime(new Date(start + 25 * 3600_000))
    expect(auth.sessionUser(idle)).toBeNull()

    setSystemTime(new Date(start))
    const active = auth.createSession(u.id, '', '')
    // Used every 20 hours: never idle, but still capped at 7 days.
    for (let h = 20; h < 7 * 24; h += 20) {
      setSystemTime(new Date(start + h * 3600_000))
      expect(auth.sessionUser(active)?.id).toBe(u.id)
    }
    setSystemTime(new Date(start + 7 * 24 * 3600_000 + 60_000))
    expect(auth.sessionUser(active)).toBeNull()
  })

  test('a disabled account loses its sessions', () => {
    const u = makeUser('sess-disabled')
    const token = auth.createSession(u.id, '', '')
    db.query('UPDATE users SET disabled = 1 WHERE id = ?').run(u.id)
    expect(auth.sessionUser(token)).toBeNull()
    expect(db.query('SELECT 1 FROM sessions WHERE user_id = ?').get(u.id)).toBeNull()
  })

  test('destroyUserSessions can keep the current session', () => {
    const u = makeUser('sess-revoke')
    const keep = auth.createSession(u.id, '', '')
    const other = auth.createSession(u.id, '', '')
    auth.destroyUserSessions(u.id, keep)
    expect(auth.sessionUser(keep)?.id).toBe(u.id)
    expect(auth.sessionUser(other)).toBeNull()
    auth.destroyUserSessions(u.id)
    expect(auth.sessionUser(keep)).toBeNull()
  })

  test('cookies', () => {
    expect(auth.cookieToken('a=1; boukarou_session=abc%3D; b=2')).toBe('abc=')
    expect(auth.cookieToken('boukarou_session=x=y')).toBe('x=y')
    expect(auth.cookieToken('other=1')).toBeNull()
    expect(auth.cookieToken(null)).toBeNull()
    const set = auth.sessionCookie('tok', true)
    expect(set).toContain('boukarou_session=tok')
    expect(set).toContain('HttpOnly')
    expect(set).toContain('SameSite=Lax')
    expect(set).toContain('Secure')
    expect(set).toContain(`Max-Age=${7 * 24 * 3600}`)
    expect(auth.sessionCookie('tok', false)).not.toContain('Secure')
    expect(auth.sessionCookie(null, false)).toContain('Max-Age=0')
  })
})

describe('sign-in throttling', () => {
  test('ten failures in 15 minutes block the key until the window passes', () => {
    const start = Date.now()
    setSystemTime(new Date(start))
    const key = `ip:throttle-${Math.random()}`
    for (let i = 0; i < 9; i++) auth.recordFailure(key)
    expect(auth.isThrottled(key)).toBe(false)
    auth.recordFailure(key)
    expect(auth.isThrottled(key)).toBe(true)
    expect(auth.isThrottled('ip:someone-else', key)).toBe(true)
    expect(auth.isThrottled('ip:someone-else')).toBe(false)
    setSystemTime(new Date(start + 16 * 60_000))
    expect(auth.isThrottled(key)).toBe(false)
  })

  test('clearFailures resets the count', () => {
    const key = `u:clear-${Math.random()}`
    for (let i = 0; i < 10; i++) auth.recordFailure(key)
    expect(auth.isThrottled(key)).toBe(true)
    auth.clearFailures(key)
    expect(auth.isThrottled(key)).toBe(false)
  })
})

describe('two-factor sign-in (TOTP)', () => {
  // RFC 6238 appendix B, SHA-1 secret "12345678901234567890".
  const RFC_SECRET = 'GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ' // gitleaks:allow (public RFC test vector)

  test('matches the RFC 6238 test vectors', () => {
    const vectors: [number, string][] = [
      [59, '287082'],
      [1111111109, '081804'],
      [1234567890, '005924'],
      [2000000000, '279037'],
    ]
    for (const [seconds, code] of vectors) {
      setSystemTime(new Date(seconds * 1000))
      expect(totp(RFC_SECRET)).toBe(code)
      expect(auth.verifyTotp(RFC_SECRET, code)).toBe(true)
    }
  })

  test('accepts one step of clock drift, not two', () => {
    const t = 1_700_000_000_000
    setSystemTime(new Date(t))
    expect(auth.verifyTotp(RFC_SECRET, totp(RFC_SECRET, t - 30_000))).toBe(true)
    expect(auth.verifyTotp(RFC_SECRET, totp(RFC_SECRET, t + 30_000))).toBe(true)
    expect(auth.verifyTotp(RFC_SECRET, totp(RFC_SECRET, t - 90_000))).toBe(false)
  })

  test('rejects malformed codes and missing secrets', () => {
    expect(auth.verifyTotp(RFC_SECRET, '12345')).toBe(false)
    expect(auth.verifyTotp(RFC_SECRET, 'abcdef')).toBe(false)
    expect(auth.verifyTotp(RFC_SECRET, null)).toBe(false)
    expect(auth.verifyTotp(null, '123456')).toBe(false)
  })

  test('new secrets are 32 base32 characters (160 bits) and work end to end', () => {
    const secret = auth.newTotpSecret()
    expect(secret).toMatch(/^[A-Z2-7]{32}$/)
    expect(auth.verifyTotp(secret, totp(secret))).toBe(true)
    expect(auth.totpUri(secret, 'bob', 'Boukarou (host)')).toBe(
      `otpauth://totp/Boukarou%20(host):bob?secret=${secret}&issuer=Boukarou%20(host)&digits=6&period=30`,
    )
  })

  test('a two-factor ticket works once and expires after 5 minutes', () => {
    const start = Date.now()
    setSystemTime(new Date(start))
    const ticket = auth.issueTwoFactorTicket(42)
    expect(auth.consumeTwoFactorTicket(ticket, true)).toBe(42)
    expect(auth.consumeTwoFactorTicket(ticket)).toBe(42)
    expect(auth.consumeTwoFactorTicket(ticket)).toBeNull()
    const late = auth.issueTwoFactorTicket(7)
    setSystemTime(new Date(start + 5 * 60_000 + 1000))
    expect(auth.consumeTwoFactorTicket(late)).toBeNull()
  })
})

describe('public user shape', () => {
  test('never exposes the password hash or TOTP secret', () => {
    const u = makeUser('shape-user')
    const pub = auth.publicUser(u)!
    expect(JSON.stringify(pub)).not.toContain(u.password_hash)
    expect(pub).not.toHaveProperty('password_hash')
    expect(pub).not.toHaveProperty('totp_secret')
    expect(pub.limits.max_instances).toBe(3)
    expect(pub.limits.max_cpu).toBe(4)
    expect(pub.limits.max_memory_mb).toBeNull()
  })

  test('the administrator is always shown as unlimited', () => {
    const a = makeUser('shape-admin', 'admin')
    expect(Object.values(auth.publicUser(a)!.limits).every((v) => v === null)).toBe(true)
    expect(auth.publicUser(null)).toBeNull()
  })
})
