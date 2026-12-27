import { defaultKeymap } from '@codemirror/commands'
import { markdown } from '@codemirror/lang-markdown'
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language'
import { EditorView, drawSelection, keymap } from '@codemirror/view'
import { tags } from '@lezer/highlight'
import { yCollab, yUndoManagerKeymap } from 'y-codemirror.next'
import { IndexeddbPersistence } from 'y-indexeddb'
import { WebsocketProvider } from 'y-websocket'
import * as Y from 'yjs'
import { append, move, parse } from './board.js'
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

  let message = '', full = false, timer
  const status = () => {
    const online = provider.wsconnected
    $('status').className = online ? '' : 'warn'
    $('status').textContent = message || (
      online ? t('Online')
        : full ? t('Board full: your latest additions are not shared. Delete some text.')
          : t('Offline: your changes will be sent when you reconnect'))
  }
  const flash = textContent => {
    message = textContent
    clearTimeout(timer)
    timer = setTimeout(() => { message = ''; status() }, 4000)
    status()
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
  }
  for (const b of $('views').children) b.onclick = () => show(b.dataset.view)
  show(format === 'md' ? 'board' : 'text')

  // --- Board
  // Elements refer to the text through a Yjs position, which follows its
  // character whatever others type meanwhile.

  const position = index => Y.createRelativePositionFromTypeIndex(text, index)
  const key = pos => JSON.stringify(pos)
  const current = () => {
    const src = text.toString()
    const { columns } = parse(src)
    const find = (items, pos) => {
      const index = Y.createAbsolutePositionFromRelativePosition(pos, doc)?.index
      const item = items.find(i => i.start === index)
      // Once its character is deleted, a position slides to the next one.
      return item && key(position(index)) === key(pos) ? item : undefined
    }
    return {
      src,
      column: pos => find(columns, pos),
      card: pos => find(columns.flatMap(c => c.cards), pos),
    }
  }
  const edit = edits => {
    undoManager.stopCapturing()
    doc.transact(() => {
      for (const { at, remove, insert } of edits) {
        if (remove) text.delete(at, remove)
        if (insert) text.insert(at, insert)
      }
    }, BOARD)
  }

  let dragged = null, drop = null, focusNext = null, drawn = ''

  function moveCard(cardPos, columnPos, beforePos) {
    const now = current()
    const card = now.card(cardPos), column = now.column(columnPos)
    const before = beforePos && now.card(beforePos)
    if (!card || !column || (beforePos && !before)) return
    const result = move(now.src, card, column, before)
    if (!result) return
    edit(result.edits)
    focusNext = key(position(result.start))
  }

  function goTo(pos) {
    const card = current().card(pos)
    if (!card) return
    show('text')
    const line = view.state.doc.lineAt(card.start)
    view.dispatch({
      selection: { anchor: line.to },
      effects: EditorView.scrollIntoView(line.from, { y: 'center' }),
    })
    view.focus()
  }

  function drawCard(card, column, columns) {
    const { pos } = card
    const name = el('span', { className: 'name', role: 'button', tabIndex: 0, title: t('Edit in the text') },
      card.title || t('Untitled'))
    name.onclick = () => goTo(pos)
    name.onkeydown = e => {
      if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); goTo(pos) }
    }
    const done = el('input', { type: 'checkbox', checked: card.done, ariaLabel: t('Done: {}', card.title) })
    done.onchange = () => {
      const now = current().card(pos)
      if (now) edit([{ at: now.start + 3, remove: 1, insert: done.checked ? 'x' : ' ' }])
    }
    const item = el('li', { className: card.done ? 'card done' : 'card', draggable: true }, done, name)
    item.dataset.key = card.key
    item.pos = pos
    if (card.body) item.append(el('p', { textContent: card.body }))
    if (columns.length > 1) {
      const target = el('select', { ariaLabel: t('Move: {}', card.title) },
        el('option', { textContent: t('Move…'), value: '' }),
        ...columns.map((c, i) => el('option', { textContent: c.name, value: i, disabled: c === column })))
      target.onchange = () => moveCard(pos, columns[target.value].pos)
      item.append(target)
    }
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

  function drawColumn(node, column, columns) {
    if (!node) {
      const input = el('input', { placeholder: t('Add a card'), autocomplete: 'off' })
      const form = el('form', {}, input)
      node = el('section', { className: 'column' }, el('h2'), el('ul', { className: 'cards' }), form)
      form.onsubmit = e => {
        e.preventDefault()
        const now = current(), target = now.column(node.pos), title = input.value.trim()
        if (!title || !target) return
        edit([append(now.src, target, `- [ ] ${title}\n`)])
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
    node.querySelector('h2').replaceChildren(column.name, el('span', { textContent: column.cards.length }))
    node.querySelector('form input').ariaLabel = t('Add a card to {}', column.name)
    node.querySelector('.cards').replaceChildren(...column.cards.map(c => drawCard(c, column, columns)))
    return node
  }

  function draw() {
    // Redrawing would cancel a drag in progress; `ondragend` catches up.
    if (dragged) return
    const { title, columns } = format === 'md' ? parse(text.toString()) : { columns: [] }
    $('title').textContent = title || t('Untitled')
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
    const next = JSON.stringify(columns, ['name', 'key', 'cards', 'title', 'body', 'done'])
    if (next === drawn) return
    drawn = next

    const active = document.activeElement
    const card = active.closest?.('.card')
    const focusKey = focusNext ?? card?.dataset.key
    const selector = card ? active.localName : '.name'
    focusNext = null
    // Column nodes are reused so that a card being typed is not lost.
    const old = [...$('columns').children]
    old.slice(columns.length).forEach(node => node.remove())
    columns.forEach((column, i) => {
      const node = drawColumn(old[i], column, columns)
      if (!old[i]) $('columns').append(node)
    })
    if (focusKey) {
      const target = [...document.querySelectorAll('.card')].find(c => c.dataset.key === focusKey)
      target?.querySelector(selector)?.focus()
    }
  }

  $('add-column').onsubmit = event => {
    event.preventDefault()
    const input = $('add-column').querySelector('input')
    const name = input.value.trim()
    if (!name) return
    const src = text.toString()
    const gap = !src ? '' : src.endsWith('\n\n') ? '' : src.endsWith('\n') ? '\n' : '\n\n'
    edit([{ at: src.length, remove: 0, insert: `${gap}## ${name}\n` }])
    input.value = ''
    $('add-column').scrollIntoView({ inline: 'end' })
  }

  let frame = 0
  const schedule = () => { frame ||= requestAnimationFrame(() => { frame = 0; draw() }) }
  text.observe(schedule)
  provider.on('sync', schedule)
  local.on('synced', schedule)
  draw()
}
