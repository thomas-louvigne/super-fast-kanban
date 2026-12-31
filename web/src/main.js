import { autocompletion } from '@codemirror/autocomplete'
import { defaultKeymap } from '@codemirror/commands'
import { Compartment } from '@codemirror/state'
import { EditorView, drawSelection, keymap, lineNumbers } from '@codemirror/view'
import { yCollab, yUndoManagerKeymap } from 'y-codemirror.next'
import { IndexeddbPersistence } from 'y-indexeddb'
import { WebsocketProvider } from 'y-websocket'
import * as Y from 'yjs'
import { addTask, append, bestName, mention, move, moveColumn, parse, patch, readSlug, rewrite } from './board.js'
import { t, translatePage } from './i18n.js'
import { SYNTAXES, coloring } from './syntax.js'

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

// --- Preferences, kept by this browser and shared by its tabs

$('palette').append(...['Solarized', 'Gruvbox', 'Nord', 'Dracula'].map(name => new Option(name, name.toLowerCase())))
const systemNight = matchMedia('(prefers-color-scheme: dark)')
function showPrefs() {
  const { theme = '', palette = '', lineNumbers, plain } = localStorage
  document.documentElement.dataset.theme = theme || (systemNight.matches ? 'dark' : 'light')
  document.documentElement.dataset.palette = palette
  $('mode').value = theme
  $('palette').value = palette
  $('line-numbers').checked = !!lineNumbers
  $('coloring').checked = !plain
  $('syntax').disabled = !!plain
}
const remember = (name, value) => {
  if (value) localStorage[name] = value
  else delete localStorage[name]
  showPrefs()
}
$('mode').onchange = () => remember('theme', $('mode').value)
$('palette').onchange = () => remember('palette', $('palette').value)
$('line-numbers').onchange = () => remember('lineNumbers', $('line-numbers').checked)
$('coloring').onchange = () => remember('plain', !$('coloring').checked)
$('prefs').ontoggle = event => {
  const shown = [...document.querySelectorAll('.show-prefs')].find(button => button.offsetParent)
  if (event.newState === 'open') place($('prefs'), shown)
}
for (const button of document.querySelectorAll('.show-prefs')) button.title = button.ariaLabel
systemNight.onchange = showPrefs
addEventListener('storage', showPrefs)
showPrefs()

function place(popover, button) {
  const box = button.getBoundingClientRect(), { offsetWidth, offsetHeight } = popover
  popover.style.left = `${Math.max(8, box.right - offsetWidth)}px`
  popover.style.top = `${Math.max(8, Math.min(box.bottom + 4, innerHeight - offsetHeight - 8))}px`
}

const TEMPLATE = `# ${t('New Kanban')}\n\n## ${t('To do')} 📋\n\n- [ ] ${t('First card')}\n\n## ${t('In progress')} 🚀\n\n## ${t('Done')} 🥳\n`
const slug = location.pathname.slice(1)

async function create(content) {
  const buttons = $('new').children
  for (const button of buttons) button.disabled = true
  try {
    const res = await fetch('/api/docs', json('POST', { content }))
    if (res.ok) return location.assign('/' + (await res.json()).slug)
    $('home-message').textContent = res.status === 429
      ? t('Too many documents created in a row. Try again in a minute.')
      : t('The server could not create the document. Try again later.')
  } catch {
    $('home-message').textContent = t('Server unreachable. Check your connection and try again.')
  }
  for (const button of buttons) button.disabled = false
}
$('create').onclick = () => create(TEMPLATE)
$('create-text').onclick = () => create(`# ${t('New document')}\n\n`)

$('link').oninput = () => $('link').setCustomValidity('')
$('open').onsubmit = event => {
  event.preventDefault()
  const slug = readSlug($('link').value)
  if (slug) return location.assign('/' + slug)
  $('link').setCustomValidity(t('This is not a kanban or markdown file link. It ends with a code such as abc1-def2-ghi3.'))
  $('link').reportValidity()
}

function home(message) {
  if (message) $('home-message').textContent = message
  $('home').hidden = false
}

if (!slug) home()
else if (slug === 'why') {
  document.title = t('Why Super Fast Kanban?')
  $('why').hidden = false
} else {
  try {
    const [doc, me] = await Promise.all([fetch('/api/docs/' + slug), fetch('/api/me')])
    if (doc.status === 404) {
      $('link').value = slug
      home(t('This document does not exist. Check the link, or create a new one.'))
    }
    else if (!doc.ok || !me.ok) home(t('The document could not be opened. Reload the page in a moment.'))
    else open(await doc.json(), await me.json())
  } catch {
    home(t('Server unreachable. Check your connection and reload the page.'))
  }
}

function open({ format, content }, me) {
  const doc = new Y.Doc()
  const text = doc.getText('content')
  // Keeps offline edits if the tab is closed before reconnecting.
  const local = new IndexeddbPersistence(slug, doc)
  const provider = new WebsocketProvider(location.origin.replace(/^http/, 'ws'), slug, doc)
  const { awareness } = provider
  // Name -> color of everyone who opened this board, offered as assignees.
  const people = doc.getMap('people')
  $('app').hidden = false

  // --- Text editor

  const BOARD = 'board'
  const undoManager = new Y.UndoManager(text, { trackedOrigins: new Set([BOARD]) })
  const color = name => `var(--${name})`
  // The language is chosen for this document, the rest for every document.
  const SYNTAX = 'syntax:' + slug
  const byFormat = format === 'md' ? 'markdown' : 'org'
  $('syntax').append(...Object.entries(SYNTAXES).map(([name, { label }]) => new Option(label, name)))
  $('syntax-row').hidden = false
  const options = new Compartment()
  const chosen = () => {
    const name = localStorage[SYNTAX] in SYNTAXES ? localStorage[SYNTAX] : byFormat
    $('syntax').value = name
    return [localStorage.lineNumbers ? lineNumbers() : [], SYNTAXES[name].load(), localStorage.plain ? [] : coloring]
  }
  const view = new EditorView({
    parent: $('text'),
    doc: text.toString(),
    extensions: [
      keymap.of([...yUndoManagerKeymap, ...defaultKeymap]),
      options.of(chosen()),
      drawSelection(),
      EditorView.lineWrapping,
      EditorView.contentAttributes.of({ 'aria-label': t('Document text') }),
      EditorView.theme({
        '&.cm-focused': { outline: 'none' },
        '.cm-scroller': { font: '14px/1.6 ui-monospace, monospace' },
        '.cm-content': { padding: '16px 0', caretColor: color('accent') },
        '.cm-gutters': { background: 'none', color: color('muted'), border: 'none' },
        '.cm-line': { padding: '0 16px' },
        '.cm-cursor': { borderLeftColor: color('accent'), borderLeftWidth: '2px' },
        '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground':
          { background: 'color-mix(in srgb, var(--accent) 25%, transparent)' },
      }),
      autocompletion({
        override: [context => {
          const word = context.matchBefore(/(?<=\s)@[^\s@[\]]*/)
          if (!word) return null
          // The name being typed already reads as an assignee: do not offer it.
          const names = knownPeople().map(mention).filter(name => name !== word.text)
          return { from: word.from, options: names.map(label => ({ label })) }
        }],
      }),
      yCollab(text, awareness, { undoManager }),
    ],
  })

  $('syntax').onchange = () => remember(SYNTAX, $('syntax').value === byFormat ? '' : $('syntax').value)
  const applyPrefs = () => view.dispatch({ effects: options.reconfigure(chosen()) })
  // Bubbles here once each field has saved its choice.
  $('prefs').addEventListener('change', applyPrefs)
  addEventListener('storage', applyPrefs)

  // Shared by everyone: the server reads it to know when to delete the document.
  const settings = doc.getMap('settings')
  const showMonths = () => {
    const months = settings.get('months')
    $('months').value = ['1', '3'].includes(months) ? months : ''
  }
  $('months').onchange = () => settings.set('months', $('months').value)
  settings.observe(showMonths)
  showMonths()
  $('months-row').hidden = false

  // --- People and connection

  const online = () => [...awareness.getStates().values()].map(state => state.user).filter(user => user?.name)
  const knownPeople = () => {
    const assigned = parse(text.toString()).columns.flatMap(c => c.cards).flatMap(c => c.people)
    return [...new Set([...online().map(user => user.name), ...assigned, ...people.keys()])]
  }
  const colorOf = name => people.get(name) ?? online().find(user => user.name === name)?.color ?? ''
  // The name this browser last had on this board: its cards follow a change
  // made here, or on another board since the last visit.
  const NAME = 'name:' + slug
  function followName() {
    const old = localStorage[NAME]
    doc.transact(() => {
      if (old && old !== me.name) {
        people.delete(old)
        const src = text.toString()
        // Last first, so that offsets stay valid.
        for (const card of parse(src).columns.flatMap(c => c.cards).reverse()) {
          if (!card.people.includes(old)) continue
          const renamed = card.people.map(name => (name === old ? me.name : name))
          for (const { at, remove, insert } of rewrite(src, card, { people: renamed })) {
            text.delete(at, remove)
            text.insert(at, insert)
          }
        }
      }
      if (people.get(me.name) !== me.color) people.set(me.name, me.color)
    })
    localStorage[NAME] = me.name
  }
  // Another tab changed the name: without this, this one would change it back.
  addEventListener('storage', event => {
    if (event.key !== NAME || !event.newValue) return
    me = { ...me, name: event.newValue }
    announce(me)
    $('name').value = me.name
  })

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
      if (provider.synced) followName()
      flash(t('Name changed'))
    } catch {
      flash(t('Your name could not be changed.'))
    }
    $('name').value = me.name
  }

  awareness.on('change', () => {
    drawUsers()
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
        : full ? t('Document full: your latest additions are not shared. Delete some text.')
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

  const copy = async (what, done) => {
    try {
      await navigator.clipboard.writeText(what)
      flash(done)
    } catch {
      flash(t('Cannot copy here: copy the address from your browser'))
    }
  }
  $('actions').hidden = false
  // Capture: the menu closes, and gives the focus back, before the button acts.
  $('actions').addEventListener('click', () => $('prefs').hidePopover(), true)
  $('share').onclick = () => copy(location.href, t('Link copied'))
  $('share-ai').onclick = () => copy(
    // Not `location.href`, which may carry the user's identity token.
    `${t('Read {} first: it explains how to read and edit this kanban.', location.origin + '/llms.txt')}\n${location.origin}/${slug}`,
    t('Instructions copied. Paste them into your AI: it will be able to read and edit the kanban.'),
  )

  const show = name => {
    $('app').dataset.view = name
    for (const b of $('views').children) b.ariaPressed = b.dataset.view === name
    view.requestMeasure()
  }
  for (const b of $('views').children) {
    b.onclick = () => show(localStorage.view = b.dataset.view)
  }
  // Without columns it is a plain document, whoever opens its link.
  show(format === 'md' && parse(content).columns.length ? localStorage.view ?? 'board' : 'text')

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
      columns,
      column: pos => find(columns, pos),
      card: pos => find(columns.flatMap(c => c.cards), pos),
      task: pos => find(columns.flatMap(c => c.cards).flatMap(c => c.tasks), pos),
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

  let dragged = null, draggedColumn = null, drop = null, focusNext = null, editing = null, adding = null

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

  function placeColumn(node, beforePos) {
    // Its cards get new positions: an open form would lose track of its own.
    if (node.contains(editing?.node)) editing.save()
    const now = current()
    const column = now.column(node.pos), before = beforePos && now.column(beforePos)
    if (!column || (beforePos && !before)) return
    const result = moveColumn(now.src, now.columns, column, before)
    if (!result) return
    edit(result.edits, t('Column moved'))
    // Keeps the element, with the card title being typed in it.
    node.dataset.key = key(position(result.start))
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

  function drawUsers() {
    if (!$('users').matches(':popover-open')) return
    const here = new Set(online().map(user => user.name))
    const cards = parse(text.toString()).columns.flatMap(c => c.cards)
    const names = knownPeople().sort((a, b) => here.has(b) - here.has(a) || a.localeCompare(b))
    $('users').replaceChildren(el('ul', {}, ...names.map(name => {
      const dot = el('i')
      dot.style.background = colorOf(name)
      const count = cards.filter(card => card.people.includes(name)).length
      const facts = [name === me.name && t('You'), here.has(name) && t('Online'), count && t('Cards: {}', count)]
      return el('li', {}, dot, el('span', { textContent: name }), el('small', { textContent: facts.filter(Boolean).join(' · ') }))
    })))
  }
  let leaving
  $('show-users').onclick = () => $('users').showPopover()
  $('users').ontoggle = event => {
    if (event.newState !== 'open') return
    clearTimeout(leaving)
    drawUsers()
    place($('users'), $('users-icon'))
  }
  // With a mouse, hovering the icon is enough. The delay lets the pointer cross the gap to the list.
  for (const node of [$('users-icon'), $('users')]) {
    node.onpointerenter = event => {
      clearTimeout(leaving)
      if (event.pointerType === 'mouse' && !document.querySelector(':popover-open')) $('users').showPopover()
    }
    node.onpointerleave = event => {
      if (event.pointerType === 'mouse') leaving = setTimeout(() => $('users').hidePopover(), 200)
    }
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
      place(menu, button)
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

  /** A field completing known names, and the names picked so far. */
  function peopleField(names) {
    const picked = [...names]
    const input = el('input', { placeholder: t('Assign to…'), ariaLabel: t('Assign to…'), autocomplete: 'off' })
    input.setAttribute('list', 'names')
    const chips = el('ul', { className: 'people' })
    const redraw = () => {
      chips.replaceChildren(...picked.map(name => {
        const remove = el('button', { type: 'button', textContent: name, ariaLabel: t('Remove {}', name) })
        remove.onclick = () => { picked.splice(picked.indexOf(name), 1); redraw(); input.focus() }
        return el('li', {}, remove)
      }))
      $('names').replaceChildren(...knownPeople().filter(n => !picked.includes(n)).map(value => el('option', { value })))
    }
    const add = () => {
      const name = input.value.trim().replace(/^@/, '').replace(/[[\]]/g, '')
      if (name && !picked.includes(name)) picked.push(name)
      input.value = ''
      redraw()
    }
    input.onfocus = redraw
    // Not added on leaving: the new name would push Save away from the pointer. Saving adds it.
    input.onkeydown = e => {
      const typed = input.value.trim().replace(/^@/, '')
      if (e.isComposing || e.ctrlKey || e.metaKey || !typed) return
      if (e.key === 'Tab' && !e.shiftKey) {
        const best = bestName(knownPeople().filter(name => !picked.includes(name)), typed)
        // Once complete, Tab moves on as usual.
        if (!best || best === input.value) return
        e.preventDefault()
        input.value = best
      }
      if (e.key !== 'Enter') return
      e.preventDefault()
      add()
    }
    redraw()
    return { nodes: [chips, input], input, value: () => { add(); return picked } }
  }

  function editCard(pos, assign = false) {
    editing?.save()
    const card = current().card(pos)
    if (!card) return
    const title = el('input', { value: card.title, ariaLabel: t('Title'), required: true, autocomplete: 'off' })
    const body = el('textarea', { value: card.body, ariaLabel: t('Description'), placeholder: t('Description') })
    const assignees = peopleField(card.people)
    const tasks = el('div')
    const cancel = el('button', { type: 'button', textContent: t('Cancel') })
    const form = el('form', {}, title, body, ...assignees.nodes,
      el('div', {}, el('button', { className: 'primary', textContent: t('Save') }), cancel))
    const node = el('li', { className: 'editor' }, form, tasks)
    node.dataset.key = key(pos)
    const close = () => {
      editing = null
      focusNext = key(pos)
      schedule()
    }
    const save = () => {
      const now = current(), target = now.card(pos), name = title.value.trim()
      const column = now.column(editing.column) ?? parse(now.src).columns[0]
      const names = assignees.value()
      if (target) {
        // Only what was changed here, to keep what others did meanwhile.
        const edits = rewrite(now.src, target, {
          title: name && name !== card.title ? name : undefined,
          people: names.join('\n') !== card.people.join('\n') ? names : undefined,
          body: body.value.trimEnd() !== card.body ? body.value : undefined,
        })
        if (edits.length) edit(edits, t('Card changed'))
      } else if (column) {
        const block = `- [${card.done ? 'x' : ' '}] ${[name || card.title, ...names.map(mention)].join(' ')}\n`
        const empty = { bodyAt: block.length, end: block.length, taskLines: card.taskLines }
        const [{ insert }] = rewrite(block, empty, { body: body.value })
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
    editing = { key: key(pos), node, tasks, save, column: position(home.start), lost: false }
    draw()
    ;(assign ? assignees.input : title).focus()
  }

  /** Opens a field under the subtasks; it stays open to add several. */
  function startAdding(pos) {
    const node = el('input', { placeholder: t('Add a subtask'), ariaLabel: t('Add a subtask'), autocomplete: 'off' })
    const close = () => {
      if (adding?.node === node) adding = null
      node.remove()
    }
    node.onkeydown = e => {
      if (e.isComposing) return
      if (e.key === 'Escape') { close(); focusNext = key(pos); draw() }
      if (e.key !== 'Enter') return
      const now = current(), card = now.card(pos), title = node.value.trim()
      if (!title) return close()
      if (!card) return
      edit([addTask(now.src, card, title)], t('Subtask added'))
      node.value = ''
    }
    // Later, since redrawing the card moves the field and blurs it.
    node.onblur = () => setTimeout(() => { if (!node.value && document.activeElement !== node) close() }, 100)
    adding?.node.remove()
    adding = { key: key(pos), node }
    ;[...document.querySelectorAll('.card')].find(c => c.dataset.key === adding.key)?.append(node)
    node.focus()
  }

  function drawTasks(tasks) {
    const top = Math.min(...tasks.map(task => task.indent.length))
    return el('ul', { className: 'tasks' }, ...tasks.map(({ pos, title, done, indent }) => {
      const box = el('input', { type: 'checkbox', checked: done, ariaLabel: t('Done: {}', title) })
      box.onchange = () => {
        const now = current().task(pos)
        if (now) edit([{ at: now.start + 3, remove: 1, insert: box.checked ? 'x' : ' ' }], t('Subtask changed'))
      }
      const name = el('button', { className: 'rename', type: 'button', textContent: title || t('Untitled') })
      const holder = el('span', {}, name)
      const start = name.onclick = () => rename(holder, t('Rename'), title, next => {
        const now = current().task(pos)
        if (now) edit([patch(now.titleAt, now.title, next)], t('Subtask changed'))
      })
      const more = menuButton(title, () => [
        [t('Rename'), start],
        [t('Delete'), () => {
          const now = current().task(pos)
          if (now) edit([{ at: now.lineAt, remove: now.end - now.lineAt, insert: '' }], t('Subtask deleted'))
        }],
      ])
      const item = el('li', { className: done ? 'done' : '' }, box, holder, more)
      item.style.marginLeft = `${Math.min(indent.length - top, 8) * 6}px`
      return item
    }))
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
      [t('Assign…'), () => editCard(pos, true)],
      [t('Add a subtask'), () => startAdding(pos)],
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
    const bubbles = el('ul', { className: 'bubbles', ariaLabel: t('Assigned to') }, ...card.people.map(person => {
      const initials = person.split(/\s+/).slice(0, 2).map(word => [...word][0]).join('').toUpperCase()
      const bubble = el('li', {}, el('span', { role: 'img', ariaLabel: person, textContent: initials }))
      bubble.dataset.name = person
      bubble.style.background = colorOf(person)
      return bubble
    }))
    const item = el('li', { className: card.done ? 'card done' : 'card', draggable: true }, done, name, bubbles, more)
    item.dataset.key = card.key
    item.pos = pos
    if (card.body) item.append(el('p', { textContent: card.body }))
    if (card.tasks.length) {
      const count = `${card.tasks.filter(task => task.done).length}/${card.tasks.length}`
      item.append(el('div', { className: 'progress', textContent: t('Subtasks: {}', count) }), drawTasks(card.tasks))
    }
    // Checkboxes, menus and subtask names keep their own clicks.
    item.ondblclick = e => { if (!e.target.closest('button, input')) editCard(pos) }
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

  // On the whole board, so that a column can be dropped between or past the others.
  $('board').ondragover = e => {
    if (!draggedColumn) return
    e.preventDefault()
    clearDrop()
    const before = [...$('columns').children].find(c => {
      const box = c.getBoundingClientRect()
      return e.clientX < box.left + box.width / 2
    })
    drop = { before: before?.pos }
    if (before) before.classList.add('drop-before')
    else $('columns').lastElementChild.classList.add('drop-end')
  }
  $('board').ondragleave = e => { if (draggedColumn && !$('board').contains(e.relatedTarget)) clearDrop() }
  $('board').ondrop = e => {
    if (!draggedColumn || !drop) return
    e.preventDefault()
    placeColumn(draggedColumn, drop.before)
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
        ...(node.previousElementSibling ? [[t('Move left'), () => placeColumn(node, node.previousElementSibling?.pos)]] : []),
        ...(node.nextElementSibling
          ? [[t('Move right'), () => placeColumn(node, node.nextElementSibling?.nextElementSibling?.pos)]] : []),
        [t('Delete column and its cards'), () => {
          const now = current().column(node.pos)
          if (now) edit([{ at: now.start, remove: now.end - now.start, insert: '' }], t('Column deleted'))
        }],
      ])
      node = el('section', { className: 'column' },
        el('div', { className: 'head' }, heading, more), el('ul', { className: 'cards' }), form)
      heading.draggable = true
      heading.ondragstart = e => {
        draggedColumn = node
        const box = node.getBoundingClientRect()
        e.dataTransfer.effectAllowed = 'move'
        e.dataTransfer.setData('text/plain', name.textContent)
        e.dataTransfer.setDragImage(node, e.clientX - box.left, e.clientY - box.top)
        node.classList.add('dragged')
      }
      heading.ondragend = () => {
        draggedColumn = null
        node.classList.remove('dragged')
        clearDrop()
        draw()
      }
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
      const tasks = card.tasks.map(task => [key(task.pos), task.title, task.done, task.indent])
      if (card.key === editing?.key) {
        // The form is left alone; subtasks under it stay live.
        const look = JSON.stringify(tasks)
        if (editing.look !== look) editing.tasks.replaceChildren(...(tasks.length ? [drawTasks(card.tasks)] : []))
        editing.look = look
        return editing.node
      }
      const look = JSON.stringify([card.title, card.body, card.done, tasks, card.people.map(p => [p, colorOf(p)])])
      const kept = old.get(card.key)
      return kept?.look === look ? kept : Object.assign(drawCard(card), { look })
    })
    if (editing?.lost && key(editing.column) === column.key) cards.push(editing.node)
    sync(list, cards)
    return node
  }

  function draw() {
    // Redrawing would cancel a drag in progress; `ondragend` catches up.
    if (dragged || draggedColumn) return
    drawUsers()
    const { title, columns } = format === 'md' ? parse(text.toString()) : { columns: [] }
    $('title').firstChild.disabled = format !== 'md'
    $('title').firstChild.textContent = title || t('Untitled')
    document.title = `${title || t('Untitled')} · super-fast-kanban`
    $('add-column').hidden = format !== 'md'
    $('hint').textContent = format !== 'md'
      ? t('The kanban only reads markdown for now. Edit this org-mode file in the text.')
      : columns.length ? ''
        : provider.synced || text.length ? t('Add a column here, or write “## To do” in the text.')
          : t('Loading…')
    for (const item of columns.flatMap(c => [c, ...c.cards])) {
      item.pos = position(item.start)
      item.key = key(item.pos)
      for (const task of item.tasks ?? []) task.pos = position(task.start)
    }
    if (editing && !editing.lost && !columns.some(c => c.cards.some(k => k.key === editing.key))) {
      editing.lost = true
      if (!columns.some(c => c.key === key(editing.column))) editing.column = columns[0]?.pos
      flash(t('Someone moved or deleted this card. Saving will add it again.'))
    }

    const active = document.activeElement, taskRow = active.closest('.tasks li')
    const rank = taskRow && [...taskRow.parentNode.children].indexOf(taskRow)
    const focusKey = focusNext ?? active.closest('.card')?.dataset.key
    const selector = active.matches('.card input') ? 'input' : active.matches('.card .more') ? '.more' : '.name'
    const inBoard = focusNext || $('columns').contains(active)
    focusNext = null
    // By identity, never by rank: a draft must stay in its own column.
    const old = new Map([...$('columns').children].map(n => [n.dataset.key, n]))
    sync($('columns'), columns.map(column => drawColumn(old.get(column.key), column)))
    if (adding) {
      const home = [...document.querySelectorAll('.card')].find(c => c.dataset.key === adding.key)
      if (home && adding.node.parentNode !== home) home.append(adding.node)
      if (active === adding.node) return adding.node.focus()
    }
    if (!inBoard) return
    // Moving an element in the page takes the focus away from it.
    if (active !== document.body && active.isConnected) return active.focus()
    const target = [...document.querySelectorAll('.card')].find(c => c.dataset.key === focusKey)
    const row = target?.querySelectorAll('.tasks li')[rank ?? -1]
    ;((row ?? target)?.querySelector(row && selector === '.name' ? '.rename' : selector) ?? $('board')).focus()
  }

  $('title').firstChild.onclick = () => {
    const { board } = current()
    rename($('title'), t('Rename'), board.title, next => {
      const now = current().board
      edit([now.title ? patch(now.titleAt, now.title, next) : { at: 0, remove: 0, insert: `# ${next}\n\n` }],
        t('Title changed'))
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
  people.observe(schedule)
  provider.on('sync', synced => {
    if (synced) followName()
    schedule()
  })
  local.on('synced', schedule)
  draw()
}
