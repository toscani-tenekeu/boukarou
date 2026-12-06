// Imported first by every unit test: the server modules read these at import time.
// A throw-away data directory, and an `lxc` that always fails, so no test can touch a real LXD.
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

export const dataDir = (process.env.BOUKAROU_DATA_DIR ??= mkdtempSync(join(tmpdir(), 'boukarou-unit-')))
process.env.BOUKAROU_LXC_BINARY = '/bin/false'
process.env.BOUKAROU_MANAGE_UFW = 'false'
process.env.BOUKAROU_PROJECT = 'boukarou-unit'
process.env.BOUKAROU_NETWORK = 'bkunitbr0'
