// The stylesheet of the page by hand dresses looks by their names, and a look that gets another name loses that silently.
import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { test } from 'node:test'

const root = new URL('../../../', import.meta.url).pathname
const read = (dir, kind) => readdirSync(root + dir, { recursive: true }).filter(f => kind.test(f) && !f.includes('node_modules') && !/test/.test(f)).map(f => readFileSync(`${root}${dir}/${f}`, 'utf8')).join('\n')

test('every name in the stylesheet is one that the client or the page gives', () => {
  const css = readFileSync(root + 'host/web/site/base.css', 'utf8').replace(/\/\*.*?\*\//gs, '')
  const asked = new Set([...css.matchAll(/([^{}]+)\{/g)].flatMap(m => [...m[1].matchAll(/\.([a-z][a-z0-9-]+)/g)].map(n => n[1])))
  const words = ['app', 'kit', 'view', 'host/web'].map(d => read(d, /\.(blood|js|html)$/)).join('\n')
  const given = new Set(words.match(/[a-z][a-z0-9-]*/g))
  // Some are put together: "cut-grip-$name".
  const begun = [...words.matchAll(/["'`]([a-z][a-z0-9-]*-)\$/g)].map(m => m[1])
  assert.ok(asked.size > 50)
  assert.deepEqual([...asked].filter(n => !given.has(n) && !begun.some(b => n.startsWith(b))), [])
})
