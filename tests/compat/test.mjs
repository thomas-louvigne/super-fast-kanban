// Checks the server against the real y-websocket client.
// Usage: FK_URL=http://127.0.0.1:3000 npm test
import assert from 'node:assert/strict'
import * as Y from 'yjs'
import { WebsocketProvider } from 'y-websocket'

const base = process.env.FK_URL ?? 'http://127.0.0.1:3000'
const until = async (what, ok, ms = 5000) => {
  for (const end = Date.now() + ms; !ok(); await new Promise(r => setTimeout(r, 20)))
    assert(Date.now() < end, `timed out: ${what}`)
}

const res = await fetch(`${base}/api/docs`, {
  method: 'POST',
  headers: { 'content-type': 'application/json' },
  body: JSON.stringify({ content: '- [ ] été 🎉\n' }),
})
assert.equal(res.status, 201)
const { slug } = await res.json()

const open = () => {
  const doc = new Y.Doc()
  // disableBc: tabs of one browser sync directly, which would bypass the server.
  const ws = new WebsocketProvider(base.replace('http', 'ws'), slug, doc, { disableBc: true })
  return { ws, text: doc.getText('content') }
}
const a = open(), b = open()
await until('initial sync', () => a.ws.synced && b.ws.synced)
assert.equal(a.text.toString(), '- [ ] été 🎉\n')

a.text.insert(a.text.length, '- [ ] live\n')
await until('live edit', () => b.text.toString() === a.text.toString())

// Yjs ignores a pristine state; editors publish a cursor as soon as they open.
a.ws.awareness.setLocalStateField('cursor', null)
const peer = () => b.ws.awareness.getStates().get(a.ws.awareness.clientID)
await until('presence with a server-side name', () => peer()?.user?.name)

a.ws.disconnect()
b.ws.disconnect()
await until('disconnection', () => !a.ws.wsconnected && !b.ws.wsconnected)
a.text.insert(0, '# A\n')
b.text.insert(b.text.length, '- [ ] B\n')
a.ws.connect()
b.ws.connect()
const merged = '# A\n- [ ] été 🎉\n- [ ] live\n- [ ] B\n'
await until('offline merge', () => [a, b].every(p => p.text.toString() === merged))
assert.equal(await (await fetch(`${base}/${slug}`)).text(), merged)

// The client drops connections that stay silent for 30 s.
let drops = 0
a.ws.on('connection-close', () => drops++)
a.ws.awareness.setLocalState(null)
await new Promise(r => setTimeout(r, 40_000))
assert.equal(drops, 0, 'idle connection was dropped')

a.ws.destroy()
b.ws.destroy()
console.log('y-websocket compatibility: OK')
process.exit(0)
