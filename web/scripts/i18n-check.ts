// Lists strings passed to t() that have no French translation in src/lib/fr.ts.
// Exits with status 1 when any are missing, so CI can rely on it. Run from web/: bun run i18n
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';

export function missingTranslations(root = 'src') {
  const fr = readFileSync(join(root, 'lib/fr.ts'), 'utf8');
  const files: string[] = [];
  const walk = (d: string) => {
    for (const f of readdirSync(d)) {
      const p = join(d, f);
      if (statSync(p).isDirectory()) {
        if (!p.includes(join('components', 'ui'))) walk(p);
      } else if (/\.(tsx?)$/.test(f) && !p.endsWith('fr.ts')) files.push(p);
    }
  };
  walk(root);
  // Comments are not user-facing text. Line comments only at the start of a line or after
  // whitespace, so URLs such as https://... inside strings are left alone.
  const stripComments = (s: string) => s.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|\s)\/\/.*$/gm, '$1');
  const keys = new Set<string>();
  for (const f of files) {
    const s = stripComments(readFileSync(f, 'utf8'));
    for (const m of s.matchAll(/\bt\(\s*(['"])((?:\\.|(?!\1).)*)\1/g)) keys.add(m[2]!.replace(/\\'/g, "'"));
    for (const m of s.matchAll(/(?:label|hint|title): '([^']+)'/g)) keys.add(m[1]!);
    // [key, 'Label'] tuples. A bare lowercase word is an identifier (a status list), not text.
    for (const m of s.matchAll(/\['[a-z]+', '([^']+)'\]/g)) if (!/^[a-z]+$/.test(m[1]!)) keys.add(m[1]!);
  }
  const has = (k: string) =>
    fr.includes(JSON.stringify(k)) ||
    fr.includes(`'${k.replace(/'/g, "\\'")}'`) ||
    fr.includes(`"${k}"`) ||
    new RegExp(`^\\s*${k.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}:`, 'm').test(fr);
  return [...keys].sort().filter((k) => !has(k));
}

// Run directly (bun scripts/i18n-check.ts [root]), not when imported.
if (/i18n-check\.ts$/.test(process.argv[1] ?? '')) {
  const missing = missingTranslations(process.argv[2] ?? 'src');
  for (const k of missing) console.log(k);
  if (missing.length) {
    console.error(`\n${missing.length} string(s) without a French translation in src/lib/fr.ts`);
    process.exit(1);
  }
  console.log('All interface strings have a French translation.');
}
