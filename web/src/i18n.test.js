import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { LANGUAGES, pickLanguage } from './i18n.js'

test('every text is translated, and no translation is stale', () => {
  const read = path => readFileSync(new URL(path, import.meta.url), 'utf8')
  const html = read('../index.html').match(/<body>.*<\/div>/s)[0]
  const used = new Set([
    ...[...read('main.js').matchAll(/\bt\('([^']+)'/g)].map(m => m[1]),
    ...[...html.matchAll(/(?:aria-label|placeholder)="([^"]+)"/g)].map(m => m[1]),
    ...[...html.matchAll(/>([^<>]+)</g)].map(m => m[1].trim()).filter(Boolean),
  ])
  for (const [code, texts] of Object.entries(LANGUAGES)) {
    assert.deepEqual([...used].sort(), Object.keys(texts).sort(), code)
    for (const [text, translation] of Object.entries(texts)) {
      for (const kept of ['{}', 'abc1-def2-ghi3', '## ', '…']) {
        assert.equal(translation.includes(kept), text.includes(kept), `${code}: ${text}`)
      }
    }
  }
})

test('language: the first one of the browser that is translated, or English', () => {
  for (const [wanted, code] of [
    [['de-AT', 'en'], 'de'], [['pt-PT'], 'pt'], [['zh-Hans-CN'], 'zh'], [['en-GB', 'fr'], 'en'], [['ca', 'es'], 'es'], [['ja'], 'en'], [[], 'en'],
  ]) assert.equal(pickLanguage(wanted), code, wanted.join())
})
