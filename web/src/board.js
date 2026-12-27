// Reads a kanban out of markdown and computes edits on that text.
// Offsets are UTF-16 indexes, shared by JS strings, Y.Text and CodeMirror.

const HEADING = /^(##?)\s+(.*?)\s*$/
const CARD = /^[-*+] \[([ xX])\]\s?(.*)$/
const FENCE = /^\s*(```|~~~)/

export function parse(src) {
  const board = { title: '', titleAt: 0, columns: [] }
  let column = null, card = null, fenced = '', start = 0
  for (const raw of src.split(/(?<=\n)/)) {
    const end = start + raw.length
    const line = raw.trimEnd()
    const indented = /^\s/.test(line)
    // A code block opened inside a card cannot outlive it.
    if (fenced === 'card' && line && !indented) fenced = ''
    const heading = !fenced && line.match(HEADING)
    const item = !fenced && line.match(CARD)
    if (FENCE.test(line)) fenced = fenced ? '' : indented && card ? 'card' : 'column'
    if (heading) {
      card = column = null
      const nameAt = start + line.length - heading[2].length
      if (heading[1] === '##') {
        board.columns.push(column = { name: heading[2], nameAt, start, end, prose: false, cards: [] })
      } else if (!board.title) {
        Object.assign(board, { title: heading[2], titleAt: nameAt })
      }
    } else if (column && line) {
      if (item) {
        const titleAt = start + line.length - item[2].length
        card = { start, end, done: item[1] !== ' ', title: item[2], titleAt, bodyAt: end, body: '' }
        column.cards.push(card)
      } else if (card && indented) {
        card.end = end
        card.body = dedent(src.slice(card.bodyAt, end))
      } else {
        card = null
      }
      column.end = end
      column.prose = !card
    }
    start = end
  }
  return board
}

const indentOf = block => {
  const indents = block.split('\n').filter(l => l.trim()).map(l => l.match(/^\s*/)[0])
  return indents.reduce((a, b) => (b.length < a.length ? b : a), indents[0] ?? '  ')
}

const dedent = block => {
  const { length } = indentOf(block)
  return block.split('\n').map(l => l.slice(length).trimEnd()).join('\n').trimEnd()
}

/** Turns `old`, found at `at`, into `next`, touching only what differs. */
export function patch(at, old, next) {
  // By code point: Yjs breaks characters whose surrogates get separated.
  const a = [...old], b = [...next]
  let head = 0, tail = 0
  while (head < a.length && head < b.length && a[head] === b[head]) head++
  while (tail < a.length - head && tail < b.length - head && a.at(-1 - tail) === b.at(-1 - tail)) tail++
  return {
    at: at + a.slice(0, head).join('').length,
    remove: a.slice(head, a.length - tail).join('').length,
    insert: b.slice(head, b.length - tail).join(''),
  }
}

/** Changes the title and the description of a card; `undefined` keeps one. */
export function rewrite(src, card, title, body) {
  const edits = []
  if (body !== undefined) {
    const old = src.slice(card.bodyAt, card.end), indent = indentOf(old)
    let block = body.trimEnd().split('\n').map(l => (l.trim() ? indent + l.trimEnd() : '') + '\n').join('')
    if (!body.trim()) block = ''
    else if (src[card.bodyAt - 1] !== '\n') block = '\n' + block
    edits.push(patch(card.bodyAt, old, block))
  }
  if (title !== undefined) {
    edits.push(patch(card.titleAt, card.title, (src[card.titleAt - 1] === ']' ? ' ' : '') + title))
  }
  return edits
}

/** Inserts lines at the end of a column. */
export function append(src, column, block) {
  let gap = src[column.end - 1] === '\n' ? '' : '\n'
  // Without a blank line, markdown would glue the card to the paragraph.
  if (column.prose) gap += '\n'
  return { at: column.end, remove: 0, insert: gap + block, start: column.end + gap.length }
}

/** Moves a card before another one, or to the end of the column. */
export function move(src, card, column, before) {
  const at = before ? before.start : column.end
  if (at === card.start || at === card.end) return null
  let block = src.slice(card.start, card.end)
  if (!block.endsWith('\n')) block += '\n'
  const removal = { at: card.start, remove: card.end - card.start, insert: '' }
  const insertion = before
    ? { at, remove: 0, insert: block, start: at }
    : append(src, column, block)
  // Last first, so that offsets stay valid while applying.
  const edits = at > card.start ? [insertion, removal] : [removal, insertion]
  const start = insertion.start - (at > card.start ? removal.remove : 0)
  return { edits, start }
}
