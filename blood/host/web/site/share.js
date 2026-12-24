// What another app shared, as it waits in this browser for a conversation: one share at a time. The service
// worker puts it here, with the same names (sw.js); it leaves once a message field has it, or with its person.
const request = r => new Promise((ok, no) => { r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error) })
async function store(mode, body) {
  const open = indexedDB.open('gelabber-share', 1)
  open.onupgradeneeded = () => open.result.createObjectStore('shares')
  const db = await request(open)
  try {
    const all = db.transaction('shares', mode)
    const done = new Promise((ok, no) => { all.oncomplete = ok; all.onabort = () => no(all.error) })
    const got = await body(all.objectStore('shares'))
    await done
    return got
  } finally { db.close() }
}

/** The text with the address below it, unless it names the address already, as Android does. */
export function told({ text, url }) {
  const body = text.replace(/\r\n?/g, '\n').trim(), link = url.trim()
  const named = body.split(/\s+/).some(word => word === link || word.replace(/^[("'<]+|[)"'>.,;:!?]+$/g, '') === link)
  return [body, named ? '' : link].filter(Boolean).join('\n')
}

const KEPT_MS = 600_000

/** The share that waits for this person, or for whoever signs in next. One of somebody else, or an old one, goes. */
export const takeShare = owner => store('readwrite', async all => {
  const had = await request(all.get('waiting'))
  if (!had) return null
  if (Date.now() - had.at >= KEPT_MS || (had.owner && had.owner !== owner)) { all.delete('waiting'); return null }
  if (!had.owner) all.put({ ...had, owner }, 'waiting')
  return { ...had, files: had.files.map(f => new File([f.bytes], f.name, { type: f.type })) }
})

/** Deletes this one, or with 0 whichever is there. A newer one in its place stays. */
export const dropShare = at => store('readwrite', async all => {
  const had = await request(all.get('waiting'))
  if (had && (!at || had.at === at)) all.delete('waiting')
})
