import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'

const luminance = hex => {
  const [r, g, b] = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map(v => (v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4))
  return .2126 * r + .7152 * g + .0722 * b
}
const contrast = (a, b) => {
  const [low, high] = [luminance(a), luminance(b)].sort((x, y) => x - y)
  return (high + .05) / (low + .05)
}

test('every palette is readable, day and night', () => {
  const css = readFileSync(new URL('../style.css', import.meta.url), 'utf8')
  const blocks = [...css.matchAll(/^(:root|\[data-palette=\w+\]) \{(.*?)^\}/gms)]
  assert.equal(blocks.length, 5)
  for (const [, name, body] of blocks) {
    for (const mode of [1, 2]) {
      const colors = Object.fromEntries(
        [...body.matchAll(/--([\w-]+): light-dark\((#\w{6}), (#\w{6})\)/g)].map(m => [m[1], m[1 + mode]]))
      const pairs = [['on-accent', 'accent'], ['warn', 'panel'], ['warn', 'card']]
      for (const text of ['ink', 'muted', 'accent']) for (const back of ['ground', 'panel', 'card']) pairs.push([text, back])
      for (const [text, back] of pairs) {
        const ratio = contrast(colors[text], colors[back])
        assert.ok(ratio >= 4.5, `${name} ${mode === 1 ? 'day' : 'night'}: ${text} on ${back} is ${ratio.toFixed(2)}`)
      }
    }
  }
})
