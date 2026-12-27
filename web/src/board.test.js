import assert from 'node:assert/strict'
import test from 'node:test'
import { append, move, parse } from './board.js'

const apply = (src, edits) =>
  edits.reduce((s, e) => s.slice(0, e.at) + e.insert + s.slice(e.at + e.remove), src)
const shape = src => parse(src).columns.map(c => [c.name, ...c.cards.map(k => k.title)])

const SRC = `# Projet

## À faire

- [ ] a 🎉
  détail

  suite
- [x] b

## Vide

## Notes
Un paragraphe
\`\`\`
## pas une colonne
\`\`\`
- [ ] c`

test('parse', () => {
  const { title, columns } = parse(SRC)
  assert.equal(title, 'Projet')
  assert.deepEqual(shape(SRC), [['À faire', 'a 🎉', 'b'], ['Vide'], ['Notes', 'c']])
  assert.equal(columns[0].cards[0].body, 'détail\nsuite')
  assert.equal(columns[0].cards[1].done, true)
  assert.deepEqual(parse(''), { title: '', columns: [] })
})

test('every move keeps every line and lands where asked', () => {
  const sorted = s => s.split('\n').filter(Boolean).sort()
  for (const src of [SRC, SRC + '\n', SRC.replaceAll('\n', '\r\n')]) {
    const { columns } = parse(src)
    for (const card of columns.flatMap(c => c.cards)) {
      for (const [i, column] of columns.entries()) {
        for (const before of [...column.cards, null]) {
          const result = move(src, card, column, before)
          if (!result) continue
          const out = apply(src, result.edits)
          assert.deepEqual(sorted(out.replaceAll('\r', '')), sorted(src.replaceAll('\r', '')))
          const cards = parse(out).columns[i].cards
          const at = cards.findIndex(c => c.start === result.start)
          assert.equal(cards[at]?.title, card.title)
          assert.equal(cards[at].body, card.body)
          assert.equal(cards[at + 1]?.title, before?.title)
        }
      }
    }
  }
})

test('append after a paragraph or without final newline', () => {
  for (const src of ['## A', '## A\n', '## A\ntexte', '## A\n- [ ] x', '## A\n\n## B\n']) {
    const edit = append(src, parse(src).columns[0], '- [ ] new\n')
    assert.equal(parse(apply(src, [edit])).columns[0].cards.at(-1).title, 'new', src)
  }
})
