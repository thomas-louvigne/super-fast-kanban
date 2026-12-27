// Reads a kanban out of markdown and computes edits on that text.
// Offsets are UTF-16 indexes, shared by JS strings, Y.Text and CodeMirror.

const HEADING = /^(##?)\s+(.*?)\s*$/
const CARD = /^[-*+] \[([ xX])\]\s?(.*)$/
const FENCE = /^\s*(```|~~~)/

export function parse(src) {
  const board = { title: '', columns: [] }
  let column = null, card = null, fenced = false, start = 0
  for (const raw of src.split(/(?<=\n)/)) {
    const end = start + raw.length
    const line = raw.trimEnd()
    const heading = !fenced && line.match(HEADING)
    const item = !fenced && line.match(CARD)
    if (FENCE.test(line)) fenced = !fenced
    if (heading) {
      card = column = null
      if (heading[1] === '#') board.title ||= heading[2]
      else board.columns.push(column = { name: heading[2], start, end, prose: false, cards: [] })
    } else if (column && line) {
      if (item) {
        card = { start, end, done: item[1] !== ' ', title: item[2], body: '' }
        column.cards.push(card)
      } else if (card && /^\s/.test(line)) {
        card.end = end
        card.body += (card.body && '\n') + line.trim()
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
