// usage: node tools/image-use.mjs [MEMORY] [CPUS] : the image `gelabber:latest` (IMAGE=…) alone, with little memory and processor, as
// deploy/compose.yaml locks it in. Six people write while it is stopped, killed and started again: what the server said yes to has to be
// there once. Then pictures of the largest size at the same time. MINUTES=60 in the place of all that measures the memory while the six
// use it: a message every five seconds each, a picture of a camera's size and a new connection every minute, and reading back.
// Needs Docker and Node; leaves nothing behind.
import { execFileSync } from "node:child_process"
import { deflateSync, crc32 } from "node:zlib"
import { check } from "./client.mjs"

const [memory = "512m", cpus = "1"] = process.argv.slice(2), image = process.env.IMAGE ?? "gelabber:latest"
const box = `blood-use-${process.pid}`, port = 21000 + process.pid % 9000, url = `http://localhost:${port}`
const docker = (...a) => execFileSync("docker", a, { stdio: ["ignore", "pipe", "pipe"] }).toString().trim()
process.on("exit", () => { try { docker("rm", "-f", "-v", box) } catch {} })
const after = ms => new Promise(ok => setTimeout(ok, ms))
const held = () => { const s = docker("exec", box, "sh", "-c", "cat /sys/fs/cgroup/memory.current /sys/fs/cgroup/memory.peak; sed -n 's/^anon //p' /sys/fs/cgroup/memory.stat").split("\n").map(n => Math.round(n / 1048576)); return `${s[2]} MB of its own, ${s[0]} MB with files, at most ${s[1]} MB` }
/** Until the server answers after `begin`, in milliseconds. */
async function up(begin) {
    const t = performance.now()
    begin()
    for (let i = 0; i < 3000; i++) { try { if ((await fetch(`${url}/ready`)).ok) return Math.round(performance.now() - t) } catch {} await after(20) }
    console.error(docker("logs", "--tail", "20", box)); check("the server starts within a minute", false)
}

console.log(`${image} with ${memory} and ${cpus} processor`)
console.log("first start:", await up(() => docker("run", "-d", "--name", box, "--memory", memory, "--memory-swap", memory, "--cpus", cpus, "--read-only", "--cap-drop", "ALL", "--security-opt", "no-new-privileges:true",
    "-p", `127.0.0.1:${port}:8080`, "-e", `GELABBER_PUBLIC=${url}`, "-v", "/data", "-v", "/backups", image)), "ms, then", held())
check("an ordinary user", docker("exec", box, "id", "-u") === "1000")

const tokens = []
for (let i = 0; i < 6; i++) {
    const r = await fetch(`${url}/api/register`, { method: "POST", body: JSON.stringify({ email: `p${i}@example.org`, password: "right horse", name: `P${i}`, username: `person${i}` }) })
    check(`register person ${i}`, r.status === 201)
    tokens.push(/sid=([^;]+)/.exec(r.headers.get("set-cookie"))[1])
}
const plain = (_, v) => v && typeof v === "object" && !Array.isArray(v) && Object.keys(v).join() === "0" ? v[0] : v
/** A connection that may break; `ask` then answers null. */
async function open(token) {
    const ws = new WebSocket(`${url.replace("http", "ws")}/api/socket`, { headers: { Cookie: `sid=${token}`, Origin: url } }), waiting = new Map()
    let ids = 0, welcome
    ws.onmessage = m => { const d = JSON.parse(m.data, plain); if (d.Welcome) welcome(d.Welcome); const of = d.Yes ?? d.No; if (of) { waiting.get(of.id)(d.Yes ? d.Yes.reply : d.No); waiting.delete(of.id) } }
    await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no })
    const gone = new Promise(ok => { ws.onerror = () => {}; ws.onclose = () => { for (const w of waiting.values()) w(null); ok() } })
    const start = await new Promise(ok => { welcome = ok; ws.send(JSON.stringify({ Hello: { version: 1, after: null } })) })
    return { start: start.start, gone, close: () => ws.close(), ask: command => { if (ws.readyState !== 1) return null; const id = ++ids; ws.send(JSON.stringify({ Ask: { id, command } })); return new Promise(ok => waiting.set(id, ok)) } }
}
let people = await Promise.all(tokens.map(open))
const server = (await people[0].ask({ Server: { 0: { Create: { key: "s", name: "Home", language: "English" } } } })).Server.Created
const { code } = (await people[0].ask({ Invite: { 0: { Make: { key: "i", server, terms: { hours: 24, uses: null, roles: [] }, another: false } } } })).Invite.Made.invite
for (const p of people.slice(1)) await p.ask({ Invite: { 0: { Take: { code } } } })
const room = (await open(tokens[0])).start.servers.rooms.find(r => r.kind === "Text").id

if (process.env.MINUTES) {
    const face = picture(4000, 3000), until = Date.now() + process.env.MINUTES * 60_000
    let sent = 0, taken = 0, minute = 0
    console.log(`minute 0: ${held()}`)
    const talk = async i => {
        for (let k = 0; Date.now() < until; k++) {
            const p = people[i]
            if ((await p.ask({ Message: { 0: { Send: { key: `h${k}`, room, text: `Message ${k} of person ${i}, as long as people write them. ${"word ".repeat(k % 40)}` } } } }))?.Message?.Sent) sent++
            await p.ask({ Message: { 0: { Read: { room, part: "Newest" } } } })
            if (k % 12 === i * 2) {
                const r = await fetch(`${url}/api/files?name=photo.png`, { method: "POST", headers: { Cookie: `sid=${tokens[i]}`, Origin: url, "Content-Type": "image/png" }, body: face })
                if (r.ok) taken++
                p.close(); await p.gone; people[i] = await open(tokens[i])
            }
            await after(4900)
        }
    }
    const all = Promise.all(people.map((_, i) => talk(i)))
    while (Date.now() < until) { await after(60_000); if (++minute % 5 === 0 || minute < 5) console.log(`minute ${minute}: ${held()}, ${sent} messages, ${taken} pictures`) }
    await all
    await after(10_000)
    console.log(`ten seconds after the last one: ${held()}`)
    console.log(docker("exec", box, "sh", "-c", "du -sh /data; grep -E 'VmRSS|RssAnon|Threads' /proc/1/status"))
    process.exit(0)
}

const yes = new Map(), open_ones = new Set()
let n = 0
/** Everybody writes, one message after the other, until the connection breaks. */
const write = (p, who) => (async () => {
    for (;;) {
        const key = `k${n++}`
        open_ones.add(`${who} ${key}`)
        const said = await p.ask({ Message: { 0: { Send: { key, room, text: `text ${key}` } } } })
        if (!said) return
        if (said.Message?.Sent) { yes.set(`text ${key}`, said.Message.Sent.message.id); open_ones.delete(`${who} ${key}`) }
        else { open_ones.delete(`${who} ${key}`); await after(20) }
    }
})()
async function all_texts() {
    const texts = [], p = people[1]
    for (let part = "Newest"; ;) {
        const page = (await p.ask({ Message: { 0: { Read: { room, part } } } })).Message.Page
        texts.push(...page.messages.filter(m => !m.line).map(m => m.text))
        if (!page.older) return texts
        part = { Before: { 0: page.messages[0].id } }
    }
}
for (const [what, end] of [["docker stop", () => docker("stop", "-t", "15", box)], ["docker kill", () => docker("kill", box)]]) {
    const writers = people.map(write), before = yes.size
    await after(4000)
    const t = performance.now()
    end()
    console.log(`${what} took ${Math.round(performance.now() - t)} ms, exit code ${docker("inspect", "--format", "{{.State.ExitCode}}", box)}, after ${yes.size - before} messages in 4 s`)
    if (what === "docker stop") { check("it ends with 0", docker("inspect", "--format", "{{.State.ExitCode}}", box) === "0"); check("and says so", docker("logs", "--tail", "1", box).includes("stopped") || execFileSync("sh", ["-c", `docker logs --tail 1 ${box} 2>&1`]).toString().includes("stopped")) }
    await Promise.all(writers)
    console.log("start after it:", await up(() => docker("start", box)), "ms")
    people = await Promise.all(tokens.map(open))
    // As the client does: what has no answer goes out again under its key.
    const again = open_ones.size
    for (const one of [...open_ones]) { const [who, key] = one.split(" "); const s = await people[who].ask({ Message: { 0: { Send: { key, room, text: `text ${key}` } } } }); check(`${key} goes out again`, s?.Message?.Sent); yes.set(`text ${key}`, s.Message.Sent.message.id); open_ones.delete(one) }
    const there = await all_texts()
    check(`after ${what} all ${yes.size} messages are there, each once, ${again} of them sent again`, there.length === new Set(there).size && there.length === yes.size && there.every(t => yes.has(t)))
}

/** A picture as large as the server takes, in one colour: small on the way, 268 MB when it is open. */
function picture(w, h) {
    const part = (t, d) => { const b = Buffer.concat([Buffer.from(t), d]), out = Buffer.alloc(d.length + 12); out.writeUInt32BE(d.length); b.copy(out, 4); out.writeUInt32BE(crc32(b), d.length + 8); return out }
    const head = Buffer.alloc(13); head.writeUInt32BE(w); head.writeUInt32BE(h, 4); head.set([8, 6, 0, 0, 0], 8)
    return Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), part("IHDR", head), part("IDAT", deflateSync(Buffer.alloc((w * 4 + 1) * h), { level: 1 })), part("IEND", Buffer.alloc(0))])
}
const large = picture(8192, 8100), count = +(process.env.PICTURES ?? 4)
const t = performance.now()
const got = await Promise.all(tokens.slice(0, count).map(k => fetch(`${url}/api/files?name=large.png`, { method: "POST", headers: { Cookie: `sid=${k}`, Origin: url, "Content-Type": "image/png" }, body: large }).then(async r => `${r.status}${r.ok ? "" : ` ${await r.text()}`}`, e => String(e.cause ?? e))))
check(`they did not end the server (${docker("inspect", "--format", "{{.State.Status}}, out of memory: {{.State.OOMKilled}}", box)})`, docker("inspect", "--format", "{{.State.Running}} {{.State.OOMKilled}}", box) === "true false")
console.log(`${count} pictures of 66 million points: ${got.join(", ")} after ${Math.round(performance.now() - t)} ms, ${held()}`)
check("everybody still writes", (await people[2].ask({ Message: { 0: { Send: { key: "last", room, text: "last" } } } }))?.Message?.Sent)
process.exit(0)
