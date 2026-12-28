import { java, javaLanguage } from '@codemirror/lang-java'
import { json, jsonLanguage } from '@codemirror/lang-json'
import { markdown } from '@codemirror/lang-markdown'
import { HighlightStyle, StreamLanguage, syntaxHighlighting } from '@codemirror/language'
import { tags } from '@lezer/highlight'

/** Org-mode, one line at a time: `state` only remembers an open block and the current heading. */
export const orgLanguage = StreamLanguage.define({
  name: 'org',
  startState: () => ({ block: false, heading: '' }),
  token(stream, state) {
    if (stream.sol()) {
      state.heading = ''
      if (stream.match(/^\s*#\+end_.*/i)) { state.block = false; return 'meta' }
      if (state.block) { stream.skipToEnd(); return 'monospace' }
      if (stream.match(/^\s*#\+begin_.*/i)) { state.block = true; return 'meta' }
      if (stream.match(/^\s*(#\+\w+:|:[\w-]+:(\s|$)).*/)) return 'meta'
      if (stream.match(/^\s*#(\s.*|$)/)) return 'comment'
      if (stream.match(/^\*+\s+/)) { state.heading = 'start'; return 'heading' }
      if (stream.match(/^\s*([-+]|\d+[.)])\s+(\[[ xX-]\](?=\s|$))?/)) return 'atom'
    }
    const start = state.heading === 'start'
    if (start) state.heading = 'rest'
    if (start && stream.match(/^(TODO|DOING|NEXT|WAITING|DONE|CANCELED|CANCELLED)(?=\s|$)/)) return 'keyword'
    if (stream.eatSpace()) return null
    if (stream.match(/^\[\[[^\]]+\](\[[^\]]+\])?\]/)) return 'link'
    if (stream.match(/^[<[]\d{4}-\d\d-\d\d[^>\]]*[>\]]/)) return 'number'
    if (stream.pos === 0 || /[\s(]/.test(stream.string[stream.pos - 1])) {
      if (stream.match(/^\*[^\s*]([^*]*[^\s*])?\*(?!\w)/)) return 'strong'
      if (stream.match(/^\/[^\s/]([^/]*[^\s/])?\/(?!\w)/)) return 'emphasis'
      if (stream.match(/^([=~])\S(.*?\S)?\1(?!\w)/)) return 'monospace'
    }
    stream.match(/^([^\s([<]+|.)/)
    return state.heading ? 'heading' : null
  },
})

const inCodeBlocks = { json: jsonLanguage, java: javaLanguage, org: orgLanguage }

export const SYNTAXES = {
  markdown: { label: 'Markdown', load: () => markdown({ codeLanguages: name => inCodeBlocks[name.toLowerCase()] ?? null }) },
  json: { label: 'JSON', load: json },
  org: { label: 'Org-mode', load: () => orgLanguage },
  java: { label: 'Java', load: java },
}

const [accent, muted, warn] = ['accent', 'muted', 'warn'].map(name => `var(--${name})`)
export const coloring = syntaxHighlighting(HighlightStyle.define([
  { tag: tags.heading, fontWeight: '700', color: accent },
  { tag: tags.strong, fontWeight: '700' },
  { tag: tags.emphasis, fontStyle: 'italic' },
  { tag: [tags.link, tags.url, tags.monospace, tags.typeName, tags.propertyName, tags.annotation], color: accent },
  { tag: [tags.keyword, tags.modifier], color: accent, fontWeight: '700' },
  { tag: [tags.string, tags.character, tags.number, tags.bool, tags.null], color: warn },
  { tag: [tags.comment, tags.meta, tags.processingInstruction, tags.atom], color: muted },
]))
