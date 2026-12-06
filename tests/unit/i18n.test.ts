import './setup.ts'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, test } from 'bun:test'
import { root } from '../../server/config.ts'
import { translate } from '../../server/i18n.ts'
import { missingTranslations } from '../../scripts/i18n-check.ts'
import { fr } from '../../web/src/lib/fr.ts'

describe('web interface (web/src/lib/fr.ts)', () => {
  test('every string passed to t() has a French translation', () => {
    expect(missingTranslations(join(root, 'web/src'))).toEqual([])
  })

  test('translations are not empty and keep the {placeholders} of the English text', () => {
    for (const [en, text] of Object.entries(fr)) {
      expect(text.trim().length, en).toBeGreaterThan(0)
      const vars = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort()
      expect(vars(text), en).toEqual(vars(en))
    }
  })
})

describe('API error messages (server/i18n.ts)', () => {
  // Every literal message the server can return, read from the source.
  const literal = new Set<string>()
  for (const file of readdirSync(join(root, 'server')).filter((f) => f.endsWith('.ts'))) {
    const source = readFileSync(join(root, 'server', file), 'utf8')
    for (const m of source.matchAll(/(?:new HttpError\(\s*\d+,|fail\(\s*\d+,)\s*(['"])((?:\\.|(?!\1).)*)\1/g)) literal.add(m[2]!.replace(/\\'/g, "'"))
  }

  test('the scan finds the messages', () => {
    expect(literal.size).toBeGreaterThan(40)
    expect(literal).toContain('Wrong username or password.')
  })

  test.each([...literal].sort())('%p has a French version', (message) => {
    expect(translate(message, 'fr')).not.toBe(message)
  })

  test.each([
    ['This exceeds your vCPU limit (2 used of 2).', 'Cela dépasse votre limite de vCPU (2 utilisés sur 2).'],
    ['This exceeds your instance limit (1 used of 1).', 'Cela dépasse votre limite de conteneurs (1 sur 1).'],
    ['This exceeds your memory (MB) limit (512 used of 1024).', 'Cela dépasse votre limite de mémoire (512 Mo utilisés sur 1024).'],
    ['This exceeds your disk (GB) limit (5 used of 10).', 'Cela dépasse votre limite de disque (5 Go utilisés sur 10).'],
    ['You can keep 1 snapshot(s) per container. Delete one first.', 'Vous pouvez garder 1 instantané(s) par conteneur. Supprimez-en un d’abord.'],
    ['Another operation is running (snapshot). Try again in a moment.', 'Une autre opération est en cours (snapshot). Réessayez dans un instant.'],
    ['The container is stopped.', 'Le conteneur est dans l’état « stopped ».'],
    ['Invalid value for max_cpu.', 'Valeur invalide pour max_cpu.'],
    ['Invalid default for max_cpu.', 'Valeur invalide pour max_cpu.'],
    ['app.example.com is reserved.', 'app.example.com est réservé.'],
    ['Your account allows 2 domain(s).', 'Votre compte autorise 2 domaine(s).'],
  ])('templated %p', (en, expected) => {
    expect(translate(en, 'fr')).toBe(expected)
  })

  test('English and unknown languages are passed through', () => {
    expect(translate('Wrong username or password.', null)).toBe('Wrong username or password.')
    expect(translate('Wrong username or password.', 'de')).toBe('Wrong username or password.')
    expect(translate('Some LXD error', 'fr')).toBe('Some LXD error')
    expect(translate(null, 'fr')).toBeNull()
  })
})
