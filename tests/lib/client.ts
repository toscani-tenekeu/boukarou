// A small HTTP client for the Boukarou API that keeps the session cookie, like a browser would.
import { createHmac } from 'node:crypto'

export interface ApiResponse<T = any> {
  status: number
  data: T
  headers: Headers
}

export class Client {
  cookie = ''
  constructor(
    readonly base: string,
    readonly lang?: string,
  ) {}

  async request<T = any>(method: string, path: string, body?: unknown, extra: Record<string, string> = {}): Promise<ApiResponse<T>> {
    const headers: Record<string, string> = { ...extra }
    if (this.cookie) headers.cookie = this.cookie
    if (this.lang) headers['x-lang'] = this.lang
    if (method !== 'GET' && method !== 'HEAD' && !('x-boukarou' in extra)) headers['x-boukarou'] = '1'
    if (body !== undefined) headers['content-type'] = 'application/json'
    const res = await fetch(this.base + path, {
      method,
      headers,
      body: body === undefined ? undefined : typeof body === 'string' ? body : JSON.stringify(body),
      redirect: 'manual',
    })
    const set = res.headers.get('set-cookie')
    if (set) {
      const value = set.split(';')[0]!
      this.cookie = value.endsWith('=') ? '' : value
    }
    const text = await res.text()
    let data: any = text
    try {
      data = JSON.parse(text)
    } catch {
      // Not JSON (static files): keep the text.
    }
    return { status: res.status, data, headers: res.headers }
  }

  get = <T = any>(path: string) => this.request<T>('GET', path)
  post = <T = any>(path: string, body: unknown = {}) => this.request<T>('POST', path, body)
  put = <T = any>(path: string, body: unknown = {}) => this.request<T>('PUT', path, body)
  patch = <T = any>(path: string, body: unknown = {}) => this.request<T>('PATCH', path, body)
  del = <T = any>(path: string, body: unknown = {}) => this.request<T>('DELETE', path, body)

  async login(username: string, password: string) {
    const r = await this.post('/api/auth/login', { username, password })
    if (r.status !== 200) throw new Error(`login ${username} failed: ${r.status} ${JSON.stringify(r.data)}`)
    return r
  }
}

/** Waits until GET /api/health answers, or throws after `timeoutMs`. */
export async function waitForHealth(base: string, timeoutMs = 30_000) {
  const deadline = Date.now() + timeoutMs
  let last = ''
  while (Date.now() < deadline) {
    try {
      const r = await fetch(`${base}/api/health`)
      if (r.ok) return (await r.json()) as { ok: boolean; version: string }
      last = `status ${r.status}`
    } catch (error) {
      last = (error as Error).message
    }
    await Bun.sleep(250)
  }
  throw new Error(`server did not become healthy: ${last}`)
}

/** RFC 6238 TOTP (SHA-1, 6 digits, 30 s), written separately from the server's code. */
export function totp(base32Secret: string, at = Date.now()) {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'
  let bits = ''
  for (const c of base32Secret.replace(/=+$/, '').toUpperCase()) bits += alphabet.indexOf(c).toString(2).padStart(5, '0')
  const bytes: number[] = []
  for (let i = 0; i + 8 <= bits.length; i += 8) bytes.push(parseInt(bits.slice(i, i + 8), 2))
  const counter = Buffer.alloc(8)
  counter.writeBigUInt64BE(BigInt(Math.floor(at / 30_000)))
  const mac = createHmac('sha1', Buffer.from(bytes)).update(counter).digest()
  const offset = mac[mac.length - 1]! & 0xf
  const code = (mac.readUInt32BE(offset) & 0x7fffffff) % 1_000_000
  return code.toString().padStart(6, '0')
}

/** A free TCP port on 127.0.0.1. */
export function freePort() {
  const server = Bun.listen({ hostname: '127.0.0.1', port: 0, socket: { data() {} } })
  const port = server.port
  server.stop(true)
  return port
}

/** Opens the browser console of a container, types a command and waits for `until` in the output. */
export function consoleRun(base: string, cookie: string, id: string, command: string, until: RegExp, timeoutMs = 60_000) {
  const ws = new WebSocket(`${base.replace(/^http/, 'ws')}/api/instances/${id}/terminal?cols=160&rows=40`, { headers: { cookie } })
  ws.binaryType = 'arraybuffer'
  let output = ''
  return new Promise<string>((resolve, reject) => {
    const timer = setTimeout(() => {
      ws.close()
      reject(new Error(`console: no ${until} within ${timeoutMs} ms. Output:\n${output}`))
    }, timeoutMs)
    ws.onopen = () => {
      ws.send(JSON.stringify({ t: 'r', c: 160, r: 40 }))
      ws.send(JSON.stringify({ t: 'i', d: `${command}\n` }))
    }
    ws.onmessage = (event) => {
      output += typeof event.data === 'string' ? event.data : new TextDecoder().decode(event.data as ArrayBuffer)
      if (until.test(output)) {
        clearTimeout(timer)
        ws.close()
        resolve(output)
      }
    }
    ws.onerror = () => {
      clearTimeout(timer)
      reject(new Error(`console websocket error. Output:\n${output}`))
    }
    ws.onclose = (event) => {
      clearTimeout(timer)
      if (!until.test(output)) reject(new Error(`console closed (${event.code}) before ${until}. Output:\n${output}`))
    }
  })
}
