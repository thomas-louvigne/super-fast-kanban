import assert from 'node:assert/strict'
import test from 'node:test'
import { EditorState } from '@codemirror/state'
import { ensureSyntaxTree } from '@codemirror/language'
import { SYNTAXES } from './syntax.js'

/** The pieces of `doc` with the name of their syntax node. */
function pieces(syntax, doc) {
  const state = EditorState.create({ doc, extensions: SYNTAXES[syntax].load() })
  const found = []
  ensureSyntaxTree(state, doc.length, 5000).iterate({
    enter: node => { if (!node.node.firstChild) found.push([doc.slice(node.from, node.to), node.name]) },
  })
  return found
}

test('org-mode', () => {
  const found = new Map(pieces('org', `#+TITLE: Essai
# remarque
* TODO Un titre
:PROPERTIES:
- [x] fait le <2026-12-28 lun.>, voir [[https://a.b][ici]]
un *mot* et /un autre/ ou =du code=, mais pas a*b*c ni TODO
#+begin_src java
* pas un titre
#+end_src
** Fin`))
  for (const [text, name] of [
    ['#+TITLE: Essai', 'meta'], ['# remarque', 'comment'], ['TODO', 'keyword'], ['titre', 'heading'],
    [':PROPERTIES:', 'meta'], ['- [x]', 'atom'], ['<2026-12-28 lun.>', 'number'], ['[[https://a.b][ici]]', 'link'],
    ['*mot*', 'strong'], ['/un autre/', 'emphasis'], ['=du code=', 'monospace'],
    ['* pas un titre', 'monospace'], ['** Fin', 'heading'],
  ]) assert.equal(found.get(text), name, text)
  assert.equal(found.has('*b*'), false)
})

test('json, java, and both in a markdown code block', () => {
  assert.ok(pieces('json', '{"a": 1}').some(([text, name]) => text === '1' && name === 'Number'))
  assert.ok(pieces('java', 'class A {}').some(([text, name]) => text === 'class' && name === 'class'))
  const doc = '```json\n{"a": 1}\n```\n\n```java\nclass A {}\n```\n'
  const state = EditorState.create({ doc, extensions: SYNTAXES.markdown.load() })
  const at = text => ensureSyntaxTree(state, doc.length, 5000).resolveInner(doc.indexOf(text), 1).name
  assert.equal(at('1}'), 'Number')
  assert.equal(at('class'), 'class')
})
