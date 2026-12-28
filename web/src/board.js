// Reads a kanban out of markdown and computes edits on that text.
// Offsets are UTF-16 indexes, shared by JS strings, Y.Text and CodeMirror.

const HEADING = /^(##?)\s+(.*?)\s*$/
const CARD = /^[-*+] \[([ xX])\]\s?(.*)$/
const TASK = /^(\s+)[-*+] \[([ xX])\]\s?(.*)$/
const PEOPLE = /(?:\s+@(?:\[[^\]]+\]|[^\s@[\]]+))+$/
const FENCE = /^\s*(```|~~~)/

/** Assignees are the `@name` or `@[full name]` ending a title. */
function readTitle(raw, at) {
  const found = raw.match(PEOPLE)?.[0] ?? ''
  const people = [...found.matchAll(/@(?:\[([^\]]+)\]|(\S+))/g)].map(m => m[1] ?? m[2])
  return { title: raw.slice(0, raw.length - found.length), people, rawTitle: raw, titleAt: at }
}

export const mention = name => (/^[^\s@[\]]+$/.test(name) ? `@${name}` : `@[${name.replace(/[[\]]/g, '')}]`)

/** The board code in a pasted link, or typed alone. */
export const readSlug = link =>
  link.trim().toLowerCase().match(/(?:^|\/)([a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4})\/?(?:[?#].*)?$/)?.[1]

/** The name that best completes what was typed, ignoring case and accents. */
export function bestName(names, typed) {
  const plain = s => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()
  const start = plain(typed)
  return names.find(n => plain(n).startsWith(start))
    ?? names.find(n => plain(n).split(/\s+/).some(word => word.startsWith(start)))
    ?? names.find(n => plain(n).includes(start))
}

export function parse(src) {
  const board = { title: '', titleAt: 0, columns: [] }
  let column = null, card = null, fenced = '', start = 0, owners = []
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
        owners = []
        card = {
          start, end, done: item[1] !== ' ', bodyAt: end, body: '', tasks: [], notes: '', taskLines: '',
          ...readTitle(item[2], start + line.length - item[2].length),
        }
        column.cards.push(card)
      } else if (card && indented) {
        card.end = end
        const task = !fenced && !FENCE.test(line) && line.match(TASK)
        const depth = line.match(/^\s*/)[0].length
        // Deeper lines belong to the subtasks above them.
        owners = owners.filter(t => t.indent.length < depth)
        for (const owner of owners) owner.end = end
        if (task) {
          const from = start + task[1].length
          const found = { start: from, lineAt: start, end, indent: task[1], done: task[2] !== ' ', title: task[3] }
          found.titleAt = start + line.length - task[3].length
          card.tasks.push(found)
          owners.push(found)
        }
        if (owners.length) card.taskLines += raw
        else {
          card.notes += raw
          card.body = dedent(card.notes)
        }
      } else {
        card = null
      }
      column.end = end
      column.prose = !card
    } else if (card && !owners.length) {
      card.notes += raw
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

const lines = text => (text && !text.endsWith('\n') ? text + '\n' : text)

/** Changes the title, assignees and description of a card, keeping what is left out. */
export function rewrite(src, card, { title, people, body }) {
  const edits = []
  if (body !== undefined) {
    const old = src.slice(card.bodyAt, card.end), indent = indentOf(old)
    const notes = body.trim()
      ? body.trimEnd().split('\n').map(l => (l.trim() ? indent + l.trimEnd() : '') + '\n').join('')
      : ''
    let block = notes + lines(card.taskLines)
    if (block && src[card.bodyAt - 1] !== '\n') block = '\n' + block
    edits.push(patch(card.bodyAt, old, block))
  }
  if (title !== undefined || people) {
    const next = [title ?? card.title, ...(people ?? card.people).map(mention)].join(' ')
    edits.push(patch(card.titleAt, card.rawTitle, (src[card.titleAt - 1] === ']' ? ' ' : '') + next))
  }
  return edits
}

export function addTask(src, card, title) {
  const indent = card.tasks[0]?.indent ?? indentOf(src.slice(card.bodyAt, card.end))
  const gap = src[card.end - 1] === '\n' ? '' : '\n'
  return { at: card.end, remove: 0, insert: `${gap}${indent}- [ ] ${title}\n` }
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
  return relocate(removal, insertion)
}

/** Moves a column, with all its text, before another one, or to the end. */
export function moveColumn(src, columns, column, before) {
  const last = columns.at(-1)
  if (before === column || before === columns[columns.indexOf(column) + 1]) return null
  // A code block left open in the last column would swallow what gets placed after it.
  const open = parse(src.slice(last.start) + '\n## x').columns.length < 2
  if (open && (column === last || !before)) return null
  const block = lines(src.slice(column.start, column.end))
  const blank = src.slice(column.end).match(/^(?:[^\S\n]*\n)*/)[0]
  const removal = { at: column.start, remove: column.end - column.start + blank.length, insert: '' }
  const gap = src[last.end - 1] === '\n' ? '\n' : '\n\n'
  return relocate(removal, before
    ? { at: before.start, remove: 0, insert: block + '\n', start: before.start }
    : { at: last.end, remove: 0, insert: gap + block, start: last.end + gap.length })
}

/** Orders both edits last first, so that offsets stay valid while applying. */
function relocate(removal, insertion) {
  const later = insertion.at > removal.at
  return {
    edits: later ? [insertion, removal] : [removal, insertion],
    start: insertion.start - (later ? removal.remove : 0),
  }
}
