import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { FR } from './i18n.js'

test('every text is translated, and no translation is stale', () => {
  const read = path => readFileSync(new URL(path, import.meta.url), 'utf8')
  const html = read('../index.html').match(/<body>.*<\/div>/s)[0]
  const used = new Set([
    ...[...read('main.js').matchAll(/\bt\('([^']+)'/g)].map(m => m[1]),
    ...[...html.matchAll(/(?:aria-label|placeholder)="([^"]+)"/g)].map(m => m[1]),
    ...[...html.matchAll(/>([^<>]+)</g)].map(m => m[1].trim()).filter(Boolean),
  ])
  assert.deepEqual([...used].sort(), Object.keys(FR).sort())
})
