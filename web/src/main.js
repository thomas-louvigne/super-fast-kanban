import { defaultKeymap } from '@codemirror/commands'
import { markdown } from '@codemirror/lang-markdown'
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language'
import { EditorView, drawSelection, keymap } from '@codemirror/view'
import { tags } from '@lezer/highlight'
import { yCollab, yUndoManagerKeymap } from 'y-codemirror.next'
import { IndexeddbPersistence } from 'y-indexeddb'
import { WebsocketProvider } from 'y-websocket'
import * as Y from 'yjs'
import { append, move, parse, patch, rewrite } from './board.js'
import { t, translatePage } from './i18n.js'

translatePage()

const $ = id => document.getElementById(id)
const el = (tag, props, ...children) => {
  const node = Object.assign(document.createElement(tag), props)
  node.append(...children)
  return node
}
const json = (method, body) => ({
  method,
  headers: { 'content-type': 'application/json' },
  body: JSON.stringify(body),
})

const TEMPLATE = `# ${t('New board')}\n\n## ${t('To do')}\n\n- [ ] ${t('First card')}\n\n## ${t('In progress')}\n\n## ${t('Done')}\n`
const slug = location.pathname.slice(1)

$('create').onclick = async () => {
  $('create').disabled = true
  try {
    const res = await fetch('/api/docs', json('POST', { content: TEMPLATE }))
    if (res.ok) return location.assign('/' + (await res.json()).slug)
    $('home-message').textContent = res.status === 429
      ? t('Too many boards created in a row. Try again in a minute.')
      : t('The server could not create the board. Try again later.')
  } catch {
    $('home-message').textContent = t('Server unreachable. Check your connection and try again.')
  }
  $('create').disabled = false
}

function home(message) {
  if (message) $('home-message').textContent = message
  $('home').hidden = false
}

if (!slug) home()
else {
  try {
    const [doc, me] = await Promise.all([fetch('/api/docs/' + slug), fetch('/api/me')])
    if (doc.status === 404) home(t('This board does not exist. Check the link, or create a new board.'))
    else if (!doc.ok || !me.ok) home(t('The board could not be opened. Reload the page in a moment.'))
    else open((await doc.json()).format, await me.json())
  } catch {
    home(t('Server unreachable. Check your connection and reload the page.'))
  }
}

function open(format, me) {
  const doc = new Y.Doc()
  const text = doc.getText('content')
  // Keeps offline edits if the tab is closed before reconnecting.
  const local = new IndexeddbPersistence(slug, doc)
  const provider = new WebsocketProvider(location.origin.replace(/^http/, 'ws'), slug, doc)
  const { awareness } = provider
  $('app').hidden = false

  // --- Text editor

  const BOARD = 'board'
  const undoManager = new Y.UndoManager(text, { trackedOrigins: new Set([BOARD]) })
  const color = name => `var(--${name})`
  const view = new EditorView({
    parent: $('text'),
    doc: text.toString(),
    extensions: [
      keymap.of([...yUndoManagerKeymap, ...defaultKeymap]),
      drawSelection(),
      EditorView.lineWrapping,
      EditorView.contentAttributes.of({ 'aria-label': t('Board text') }),
      format === 'md' ? markdown() : [],
      syntaxHighlighting(HighlightStyle.define([
        { tag: tags.heading, fontWeight: '700' },
        { tag: tags.strong, fontWeight: '700' },
        { tag: tags.emphasis, fontStyle: 'italic' },
        { tag: [tags.link, tags.url, tags.monospace], color: color('accent') },
        { tag: [tags.processingInstruction, tags.atom], color: color('muted') },
      ])),
      EditorView.theme({
        '&.cm-focused': { outline: 'none' },
        '.cm-scroller': { font: '14px/1.6 ui-monospace, monospace' },
        '.cm-content': { padding: '16px 0', caretColor: color('accent') },
        '.cm-line': { padding: '0 16px' },
        '.cm-cursor': { borderLeftColor: color('accent'), borderLeftWidth: '2px' },
        '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground':
          { background: 'color-mix(in srgb, var(--accent) 25%, transparent)' },
      }),
      yCollab(text, awareness, { undoManager }),
    ],
  })

  // --- People and connection

  const announce = user =>
    awareness.setLocalStateField('user', { name: user.name, color: user.color, colorLight: user.color + '40' })
  announce(me)
  $('name').value = me.name
  $('name').onchange = () => $('me').requestSubmit()
  $('me').onsubmit = async event => {
    event.preventDefault()
    if ($('name').value.trim() === me.name) return
    try {
      const res = await fetch('/api/me', json('PUT', { name: $('name').value }))
      if (!res.ok) throw res
      me = await res.json()
      announce(me)
    } catch {
      flash(t('Your name could not be changed.'))
    }
    $('name').value = me.name
  }

  awareness.on('change', () => {
    const others = new Map()
    for (const [id, { user }] of awareness.getStates()) {
      if (id !== doc.clientID && user?.name) others.set(user.name + user.color, user)
    }
    $('people').replaceChildren(...[...others.values()].map(user => {
      const dot = el('i')
      dot.style.background = user.color
      return el('li', { title: user.name }, dot, el('span', { textContent: user.name }))
    }))
  })

  let full = false, timer
  const status = () => {
    const online = provider.wsconnected
    $('status').className = online ? '' : 'warn'
    $('status').textContent = (
      online ? t('Online')
        : full ? t('Board full: your latest additions are not shared. Delete some text.')
          : t('Offline: your changes will be sent when you reconnect'))
  }
  const flash = (message, undoable = false) => {
    const [text, undo] = $('toast').children
    text.textContent = message
    undo.hidden = !undoable
    clearTimeout(timer)
    if (message) timer = setTimeout(flash, 10_000, '')
  }
  provider.on('connection-close', event => { full = event?.code === 1009 })
  provider.on('status', status)
  $('status').textContent = t('Connecting…')

  $('share').onclick = async () => {
    try {
      await navigator.clipboard.writeText(location.href)
      flash(t('Link copied'))
    } catch {
      flash(t('Cannot copy here: copy the address from your browser'))
    }
  }

  const show = name => {
    $('app').dataset.view = name
    for (const b of $('views').children) b.ariaPressed = b.dataset.view === name
    view.requestMeasure()
  }
  for (const b of $('views').children) {
    b.onclick = () => show(localStorage.view = b.dataset.view)
  }
  show(format === 'md' ? localStorage.view ?? 'board' : 'text')

  // --- Board
  // Elements refer to the text through a Yjs position, which follows its
  // character whatever others type meanwhile.

  const position = index => Y.createRelativePositionFromTypeIndex(text, index)
  const key = pos => JSON.stringify(pos)
  const current = () => {
    const src = text.toString()
    const { columns, ...board } = parse(src)
    const find = (items, pos) => {
      const index = Y.createAbsolutePositionFromRelativePosition(pos, doc)?.index
      const item = items.find(i => i.start === index)
      // Once its character is deleted, a position slides to the next one.
      return item && key(position(index)) === key(pos) ? item : undefined
    }
    return {
      src,
      board,
      column: pos => find(columns, pos),
      card: pos => find(columns.flatMap(c => c.cards), pos),
    }
  }
  const edit = (edits, message) => {
    undoManager.stopCapturing()
    doc.transact(() => {
      for (const { at, remove, insert } of edits) {
        if (remove) text.delete(at, remove)
        if (insert) text.insert(at, insert)
      }
    }, BOARD)
    flash(message, true)
  }
  const undo = () => {
    undoManager.undo()
    flash('')
  }
  $('toast').querySelector('button').onclick = () => {
    undo()
    $('board').focus()
  }
  document.addEventListener('keydown', e => {
    // Fields with some text, and the editor, have their own undo.
    if (!(e.ctrlKey || e.metaKey) || e.altKey || e.target.value || e.target.closest('.cm-editor')) return
    const name = e.key.toLowerCase()
    if (name === 'z' && !e.shiftKey) undo()
    else if (name === 'y' || name === 'z') undoManager.redo()
    else return
    e.preventDefault()
  })

  let dragged = null, drop = null, focusNext = null, editing = null

  function moveCard(cardPos, columnPos, beforePos) {
    const now = current()
    const card = now.card(cardPos), column = now.column(columnPos)
    const before = beforePos && now.card(beforePos)
    if (!card || !column || (beforePos && !before)) return
    const result = move(now.src, card, column, before)
    if (!result) return
    edit(result.edits, t('Card moved to {}', column.name))
    focusNext = key(position(result.start))
  }

  function goTo(pos) {
    const card = current().card(pos)
    if (!card) return
    if ($('app').dataset.view === 'board') show(matchMedia('(max-width: 800px)').matches ? 'text' : 'both')
    const line = view.state.doc.lineAt(card.start)
    view.dispatch({
      selection: { anchor: line.to },
      effects: EditorView.scrollIntoView(line.from, { y: 'center' }),
    })
    view.focus()
  }

  /** One menu for the whole page, filled when it opens. */
  function menuButton(label, items) {
    const button = el('button', { className: 'more', type: 'button', ariaLabel: t('Actions: {}', label) },
      $('more').content.cloneNode(true))
    button.onclick = () => {
      const menu = $('menu')
      menu.replaceChildren(...items().map(([textContent, action]) => {
        const entry = el('button', { textContent })
        entry.onclick = () => { menu.hidePopover(); action() }
        return entry
      }))
      menu.showPopover()
      const box = button.getBoundingClientRect(), { offsetWidth, offsetHeight } = menu
      menu.style.left = `${Math.max(8, box.right - offsetWidth)}px`
      menu.style.top = `${Math.max(8, Math.min(box.bottom + 4, innerHeight - offsetHeight - 8))}px`
      menu.firstChild.focus()
    }
    return button
  }
  $('menu').onkeydown = e => {
    const step = { ArrowDown: 'nextSibling', ArrowUp: 'previousSibling' }[e.key]
    if (!step) return
    e.preventDefault()
    document.activeElement[step]?.focus()
  }

  /** Swaps a heading for a field until Enter, Escape or leaving it. */
  function rename(heading, label, value, save) {
    if (heading.hidden) return
    const input = el('input', { value, ariaLabel: label, autocomplete: 'off' })
    const close = keep => {
      if (!input.isConnected || !heading.hidden) return
      const focused = document.activeElement === input
      heading.hidden = false
      input.remove()
      if (focused) heading.querySelector('.rename').focus()
      const name = input.value.trim()
      if (keep && name && name !== value) save(name)
    }
    input.onblur = () => close(true)
    input.onkeydown = e => {
      if (e.isComposing) return
      if (e.key === 'Enter' || e.key === 'Escape') close(e.key === 'Enter')
    }
    heading.hidden = true
    heading.after(input)
    input.select()
  }

  function editCard(pos) {
    editing?.save()
    const card = current().card(pos)
    if (!card) return
    const title = el('input', { value: card.title, ariaLabel: t('Title'), required: true, autocomplete: 'off' })
    const body = el('textarea', { value: card.body, ariaLabel: t('Description'), placeholder: t('Description') })
    const cancel = el('button', { type: 'button', textContent: t('Cancel') })
    const form = el('form', { className: 'editor' }, title, body,
      el('div', {}, el('button', { className: 'primary', textContent: t('Save') }), cancel))
    const node = el('li', {}, form)
    node.dataset.key = key(pos)
    const close = () => {
      editing = null
      focusNext = key(pos)
      schedule()
    }
    const save = () => {
      const now = current(), target = now.card(pos), name = title.value.trim()
      const column = now.column(editing.column) ?? parse(now.src).columns[0]
      if (target) {
        // Only what was changed here, to keep what others did meanwhile.
        const edits = rewrite(now.src, target,
          name && name !== card.title ? name : undefined,
          body.value.trimEnd() !== card.body ? body.value : undefined)
        if (edits.length) edit(edits, t('Card changed'))
      } else if (column) {
        const block = `- [${card.done ? 'x' : ' '}] ${name || card.title}\n`
        const [{ insert }] = rewrite(block, { bodyAt: block.length, end: block.length }, undefined, body.value)
        edit([append(now.src, column, block + insert)], t('Card added'))
      }
      close()
    }
    cancel.onclick = close
    form.onsubmit = e => { e.preventDefault(); save() }
    form.onkeydown = e => {
      if (e.isComposing) return
      if (e.key === 'Escape') close()
      if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) form.requestSubmit()
    }
    const home = parse(text.toString()).columns.findLast(c => c.start < card.start)
    editing = { key: key(pos), node, save, column: position(home.start), lost: false }
    draw()
    title.focus()
  }

  function drawCard(card) {
    const { pos } = card
    const name = el('span', { className: 'name', role: 'button', tabIndex: 0 }, card.title || t('Untitled'))
    name.onclick = () => editCard(pos)
    name.onkeydown = e => {
      if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); editCard(pos) }
    }
    const done = el('input', { type: 'checkbox', checked: card.done, ariaLabel: t('Done: {}', card.title) })
    done.onchange = () => {
      const now = current().card(pos)
      if (now) edit([{ at: now.start + 3, remove: 1, insert: done.checked ? 'x' : ' ' }], t('Card changed'))
    }
    const more = menuButton(card.title, () => [
      [t('Edit'), () => editCard(pos)],
      ...parse(text.toString()).columns
        .map(c => ({ name: c.name, pos: position(c.start) }))
        .filter(c => key(c.pos) !== item.closest('.column').dataset.key)
        .map(c => [t('Move to {}', c.name), () => moveCard(pos, c.pos)]),
      [t('See in the text'), () => goTo(pos)],
      [t('Delete'), () => {
        const now = current().card(pos)
        if (now) edit([{ at: now.start, remove: now.end - now.start, insert: '' }], t('Card deleted'))
      }],
    ])
    const item = el('li', { className: card.done ? 'card done' : 'card', draggable: true }, done, name, more)
    item.dataset.key = card.key
    item.pos = pos
    if (card.body) item.append(el('p', { textContent: card.body }))
    item.ondragstart = e => {
      dragged = pos
      e.dataTransfer.effectAllowed = 'move'
      e.dataTransfer.setData('text/plain', card.title)
      item.classList.add('dragged')
    }
    item.ondragend = () => {
      dragged = null
      clearDrop()
      draw()
    }
    return item
  }

  function clearDrop() {
    drop = null
    for (const n of document.querySelectorAll('.drop-before, .drop-end')) n.classList.remove('drop-before', 'drop-end')
  }

  /** Gives `parent` these children without touching the ones already in place. */
  function sync(parent, nodes) {
    const wanted = new Set(nodes)
    for (const child of [...parent.children]) if (!wanted.has(child)) child.remove()
    nodes.forEach((node, i) => {
      if (parent.children[i] !== node) parent.insertBefore(node, parent.children[i] ?? null)
    })
  }

  function drawColumn(node, column) {
    if (!node) {
      const input = el('input', { placeholder: t('Add a card'), autocomplete: 'off' })
      const form = el('form', {}, input)
      const name = el('button', { className: 'rename', type: 'button' })
      const heading = el('h2', {}, name, el('span'))
      const startRename = name.onclick = () => rename(heading, t('Rename'), name.textContent, next => {
        const now = current().column(node.pos)
        if (now) edit([patch(now.nameAt, now.name, next)], t('Column renamed'))
      })
      const more = menuButton('', () => [
        [t('Rename'), startRename],
        [t('Delete column and its cards'), () => {
          const now = current().column(node.pos)
          if (now) edit([{ at: now.start, remove: now.end - now.start, insert: '' }], t('Column deleted'))
        }],
      ])
      node = el('section', { className: 'column' },
        el('div', { className: 'head' }, heading, more), el('ul', { className: 'cards' }), form)
      form.onsubmit = e => {
        e.preventDefault()
        const now = current(), target = now.column(node.pos), title = input.value.trim()
        if (!title || !target) return
        edit([append(now.src, target, `- [ ] ${title}\n`)], t('Card added'))
        input.value = ''
      }
      node.ondragover = e => {
        if (!dragged) return
        e.preventDefault()
        clearDrop()
        const before = [...node.querySelectorAll('.card')].find(c => {
          const box = c.getBoundingClientRect()
          return e.clientY < box.top + box.height / 2
        })
        drop = { before: before?.pos }
        if (before) before.classList.add('drop-before')
        else node.querySelector('.cards').classList.add('drop-end')
      }
      node.ondragleave = e => { if (!node.contains(e.relatedTarget)) clearDrop() }
      node.ondrop = e => {
        if (!dragged || !drop) return
        e.preventDefault()
        moveCard(dragged, node.pos, drop.before)
      }
    }
    node.pos = column.pos
    node.dataset.key = column.key
    node.querySelector('.rename').textContent = column.name
    node.querySelector('h2 span').textContent = column.cards.length
    node.querySelector('.more').ariaLabel = t('Actions: {}', column.name)
    node.querySelector(':scope > form input').ariaLabel = t('Add a card to {}', column.name)
    const list = node.querySelector('.cards')
    const old = new Map([...list.children].map(n => [n.dataset.key, n]))
    const cards = column.cards.map(card => {
      if (card.key === editing?.key) return editing.node
      const look = JSON.stringify([card.title, card.body, card.done])
      const kept = old.get(card.key)
      return kept?.look === look ? kept : Object.assign(drawCard(card), { look })
    })
    if (editing?.lost && key(editing.column) === column.key) cards.push(editing.node)
    sync(list, cards)
    return node
  }

  function draw() {
    // Redrawing would cancel a drag in progress; `ondragend` catches up.
    if (dragged) return
    const { title, columns } = format === 'md' ? parse(text.toString()) : { columns: [] }
    $('title').firstChild.disabled = format !== 'md'
    $('title').firstChild.textContent = title || t('Untitled')
    document.title = `${title || t('Untitled')} · fast-kanban`
    $('add-column').hidden = format !== 'md'
    $('hint').textContent = format !== 'md'
      ? t('The board only reads markdown for now. Edit this org-mode file in the text.')
      : columns.length ? ''
        : provider.synced || text.length ? t('Add a column here, or write “## To do” in the text.')
          : t('Loading…')
    for (const item of columns.flatMap(c => [c, ...c.cards])) {
      item.pos = position(item.start)
      item.key = key(item.pos)
    }
    if (editing && !editing.lost && !columns.some(c => c.cards.some(k => k.key === editing.key))) {
      editing.lost = true
      if (!columns.some(c => c.key === key(editing.column))) editing.column = columns[0]?.pos
      flash(t('Someone moved or deleted this card. Saving will add it again.'))
    }

    const active = document.activeElement
    const focusKey = focusNext ?? active.closest('.card')?.dataset.key
    const selector = active.matches('.card input') ? 'input' : active.matches('.card .more') ? '.more' : '.name'
    const inBoard = focusNext || $('columns').contains(active)
    focusNext = null
    // By identity, never by rank: a draft must stay in its own column.
    const old = new Map([...$('columns').children].map(n => [n.dataset.key, n]))
    sync($('columns'), columns.map(column => drawColumn(old.get(column.key), column)))
    if (!inBoard || (active !== document.body && active.isConnected)) return
    const target = [...document.querySelectorAll('.card')].find(c => c.dataset.key === focusKey)
    ;(target?.querySelector(selector) ?? $('board')).focus()
  }

  $('title').firstChild.onclick = () => {
    const { board } = current()
    rename($('title'), t('Rename'), board.title, next => {
      const now = current().board
      edit([now.title ? patch(now.titleAt, now.title, next) : { at: 0, remove: 0, insert: `# ${next}\n\n` }],
        t('Board renamed'))
    })
  }

  $('add-column').onsubmit = event => {
    event.preventDefault()
    const input = $('add-column').querySelector('input')
    const name = input.value.trim()
    if (!name) return
    const src = text.toString()
    const gap = !src ? '' : src.endsWith('\n\n') ? '' : src.endsWith('\n') ? '\n' : '\n\n'
    edit([{ at: src.length, remove: 0, insert: `${gap}## ${name}\n` }], t('Column added'))
    input.value = ''
    $('add-column').scrollIntoView({ inline: 'end' })
  }

  let frame = 0
  const schedule = () => { frame ||= requestAnimationFrame(() => { frame = 0; draw() }) }
  text.observe(event => {
    // The undo offered by the message would no longer be for that action.
    if (event.transaction.local && event.transaction.origin !== BOARD) flash('')
    schedule()
  })
  provider.on('sync', schedule)
  local.on('synced', schedule)
  draw()
}
