import assert from 'node:assert/strict'
import test from 'node:test'
import { addTask, append, bestName, mention, move, moveColumn, parse, readSlug, rewrite } from './board.js'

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
  assert.equal(columns[0].cards[0].body, 'détail\n\nsuite')
  assert.equal(columns[0].cards[1].done, true)
  assert.deepEqual(parse('').columns, [])
  assert.deepEqual(shape('## A\n- [ ] x\n  ```\n  ## code\n## B\n'), [['A', 'x'], ['B']])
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

test('every column move keeps every line and lands where asked', () => {
  const sorted = s => s.split(/\r?\n/).filter(Boolean).sort()
  for (const src of [SRC, SRC + '\n\n', SRC.replaceAll('\n', '\r\n'), '## A\n## B\n- [ ] x\n# Titre\ntexte\n## C']) {
    const { columns } = parse(src)
    for (const column of columns) {
      for (const before of [...columns, undefined]) {
        const names = columns.filter(c => c !== column).map(c => c.name)
        const at = before ? columns.filter(c => c !== column).indexOf(before) : names.length
        const result = moveColumn(src, columns, column, before)
        if (!result) continue
        const out = apply(src, result.edits)
        assert.deepEqual(sorted(out), sorted(src))
        names.splice(at, 0, column.name)
        assert.deepEqual(parse(out).columns.map(c => c.name), names)
        assert.equal(parse(out).columns[at].start, result.start)
        assert.deepEqual(parse(out).columns[at].cards.map(c => c.title), column.cards.map(c => c.title))
      }
    }
  }
  const open = '## A\n\n## B\n```\ncode'
  const [a, b] = parse(open).columns
  assert.equal(moveColumn(open, [a, b], b, a), null)
  assert.equal(moveColumn(open, [a, b], a, undefined), null)
})

test('append after a paragraph or without final newline', () => {
  for (const src of ['## A', '## A\n', '## A\ntexte', '## A\n- [ ] x', '## A\n\n## B\n']) {
    const edit = append(src, parse(src).columns[0], '- [ ] new\n')
    assert.equal(parse(apply(src, [edit])).columns[0].cards.at(-1).title, 'new', src)
  }
})

test('rewrite changes one card and nothing else', () => {
  const bodies = [undefined, '', 'une ligne', 'a\n\n  - [ ] imbriqué\nb', '## pas un titre', '```\nouvert']
  for (const src of [SRC, SRC.replace('a 🎉', '🎊'), '## A\n- [ ]\n', '## A\n- [ ] x\n\t- y\n- [ ] z\n## B\n']) {
    const cards = parse(src).columns.flatMap(c => c.cards)
    for (const [i, card] of cards.entries()) {
      for (const title of [undefined, 'neuf', '🎉', 'a 🎊']) {
        for (const body of bodies) {
          const out = apply(src, rewrite(src, card, { title, body }))
          assert.deepEqual(parse(out).columns.map(c => c.name), parse(src).columns.map(c => c.name))
          const want = cards.map(c => [c.title, c.body])
          // Subtasks typed in a description stop being part of it.
          want[i] = [title ?? card.title, (body ?? card.body).replace('  - [ ] imbriqué\n', '')]
          assert.deepEqual(parse(out).columns.flatMap(c => c.cards).map(c => [c.title, c.body]), want)
        }
      }
    }
  }
})

const TASKS = `## A
- [ ] carte @Zoé @[Clever Owl]
  note
  - [ ] un
    précision
    - [x] sous un
  - [x] deux
  \`\`\`
  - [ ] code
  \`\`\`
- [ ] demander à @Bob son avis, ou a@b.fr
`

test('subtasks and assignees', () => {
  const [card, other] = parse(TASKS).columns[0].cards
  assert.deepEqual([card.title, card.people], ['carte', ['Zoé', 'Clever Owl']])
  assert.deepEqual([other.title, other.people], ['demander à @Bob son avis, ou a@b.fr', []])
  assert.deepEqual(card.tasks.map(t => [t.title, t.done]), [['un', false], ['sous un', true], ['deux', true]])
  assert.equal(card.body, 'note\n```\n- [ ] code\n```')
  assert.equal(TASKS.slice(card.tasks[0].lineAt, card.tasks[0].end), '  - [ ] un\n    précision\n    - [x] sous un\n')

  const people = ['Zoé', 'Jean Paul', 'a]b', 'x@y']
  const out = apply(TASKS, rewrite(TASKS, card, { people, body: 'neuf' }))
  const [changed] = parse(out).columns[0].cards
  assert.deepEqual([changed.title, changed.people], ['carte', ['Zoé', 'Jean Paul', 'ab', 'x@y']])
  assert.equal(changed.body, 'neuf')
  assert.deepEqual(changed.tasks.map(t => t.title), ['un', 'sous un', 'deux'])
  assert.equal(mention('Zoé'), '@Zoé')
})

test('add a subtask', () => {
  for (const src of [TASKS, '## A\n- [ ] x', '## A\n- [ ] x\n\n- [ ] y\n', '## A\n- [ ] x\n\t- [ ] t\n## B\n']) {
    const { cards } = parse(src).columns[0]
    const after = parse(apply(src, [addTask(src, cards[0], 'neuf')])).columns
    assert.equal(after[0].cards[0].tasks.at(-1).title, 'neuf')
    assert.equal(after[0].cards.length, cards.length)
  }
})

test('best name: beginning, then any word, then anywhere', () => {
  const names = ['Calm Lizard', 'Élodie', 'Zoé Martin', 'Lizard King']
  for (const [typed, best] of [['zo', 'Zoé Martin'], ['ZOÉ', 'Zoé Martin'], ['el', 'Élodie'], ['liz', 'Lizard King'], ['mar', 'Zoé Martin'], ['odi', 'Élodie'], ['x', undefined]]) {
    assert.equal(bestName(names, typed), best, typed)
  }
})

test('board code from a link', () => {
  const slug = 'abc1-def2-ghi3'
  for (const link of [slug, ` ${slug}\n`, 'ABC1-def2-GHI3', `/${slug}`, `https://k.example/${slug}`, `k.example/${slug}/?a=1#b`, `https://aaaa-bbbb-cccc.example/${slug}`]) {
    assert.equal(readSlug(link), slug, link)
  }
  for (const link of ['', 'abc1-def2', `${slug}x`, `x${slug}`, 'https://k.example/', `${slug}.example`]) assert.equal(readSlug(link), undefined, link)
})
