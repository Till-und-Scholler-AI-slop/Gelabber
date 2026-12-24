// usage: node tools/smoke-mail.mjs PROGRAM : starts the real server beside a stand-in for a mail server and goes
// every way that needs mail: registering, a new password, and the visitors' form with its link and its answer.
// Ends within a minute, leaves nothing behind. `tools/build.sh gelabber.main` makes the program.
import { spawn } from "node:child_process"
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs"
import { createServer } from "node:net"
import { once } from "node:events"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { check, Client } from "./client.mjs"

const dir = mkdtempSync(join(tmpdir(), "gelabber-mail-"))
let server, log = ""
process.on("exit", () => { server?.kill("SIGKILL"); rmSync(dir, { recursive: true, force: true }) })
setTimeout(() => check("within fifty seconds", false), 50000).unref()

/// Mails as {from, to, subject, text}, and everything a client said that is no mail.
const mails = [], said = [], ears = []
const word = t => t.replace(/=\?utf-8\?B\?([^?]*)\?=\s*/gi, (_, b) => Buffer.from(b, "base64").toString())
const read = (raw, from, to) => {
    const [head, ...rest] = raw.split("\r\n\r\n"), body = rest.join("\r\n\r\n"), field = n => new RegExp(`^${n}: (.*(?:\r\n .*)*)`, "mi").exec(head)?.[1] ?? ""
    const how = field("Content-Transfer-Encoding").toLowerCase()
    const text = how === "base64" ? Buffer.from(body, "base64").toString()
        : how === "quoted-printable" ? Buffer.from(body.replace(/=\r\n/g, "").replace(/=([0-9A-F]{2})/g, (_, h) => String.fromCharCode(parseInt(h, 16))), "latin1").toString() : body
    return { from, to, subject: word(field("Subject")), kind: field("Content-Type"), text }
}
const post = createServer(s => {
    let left = "", from = "", to = "", raw = null
    s.write("220 stand-in\r\n")
    s.on("error", () => {})
    s.on("data", d => {
        left += d
        for (let at; (at = left.indexOf("\r\n")) >= 0;) {
            const line = left.slice(0, at); left = left.slice(at + 2)
            if (raw !== null) {
                if (line === ".") { mails.push(read(raw, from, to)); raw = null; s.write("250 taken\r\n"); ears.splice(0).forEach(e => e()) }
                else raw += line.replace(/^\.\./, ".") + "\r\n"
                continue
            }
            said.push(line)
            if (/^EHLO/i.test(line)) s.write("250-stand-in\r\n250 8BITMIME\r\n")
            else if (/^MAIL FROM/i.test(line)) { from = line; s.write("250 ok\r\n") }
            else if (/^RCPT TO/i.test(line)) { to = /<(.*)>/.exec(line)[1]; s.write("250 ok\r\n") }
            else if (/^DATA/i.test(line)) { raw = ""; s.write("354 go on\r\n") }
            else if (/^QUIT/i.test(line)) s.end("221 bye\r\n")
            else s.write("500 what?\r\n")
        }
    })
})
const mail = async (to, subject) => {
    for (;;) {
        const i = mails.findIndex(m => m.to === to && m.subject.includes(subject))
        if (i >= 0) return mails.splice(i, 1)[0]
        await new Promise(ok => ears.push(ok))
    }
}
const link = (m, path) => new RegExp(`https?://[^\\s]*${path}[^\\s]*`).exec(m.text)[0]

const free = async () => { const s = createServer().listen(0, "127.0.0.1"); await once(s, "listening"); const { port } = s.address(); s.close(); return port }
await once(post.listen(0, "127.0.0.1"), "listening")
const port = await free(), url = `http://localhost:${port}`
mkdirSync(join(dir, "web")); writeFileSync(join(dir, "web/index.html"), "<!doctype html><title>Gelabber</title>")
const start = async (name, address) => {
    log = ""
    server = spawn(process.argv[2], { env: { GELABBER_ADDRESS: `127.0.0.1:${port}`, GELABBER_DATA: join(dir, name), GELABBER_WEB: join(dir, "web"), GELABBER_OPERATORS: "till@example.org", GELABBER_MAIL: address, GELABBER_MAIL_FROM: "Gelabber <chat@example.org>" } })
    server.stdout.on("data", d => { log += d }); server.stderr.on("data", d => { log += d })
    for (let n = 0; ; n++) {
        if (await fetch(`${url}/health`).then(r => r.ok, () => false)) return
        if (n > 100) { console.error(log); check("the server starts", false) }
        await new Promise(ok => setTimeout(ok, 50))
    }
}
const stop = async () => { server.kill("SIGTERM"); await once(server, "exit"); server = undefined }
const door = (path, body) => fetch(url + path, { method: "POST", body: JSON.stringify(body) })
const cookie = r => /sid=([^;]*)/.exec(r.headers.get("set-cookie") ?? "")?.[1]
const till = { email: "till@example.org", password: "right horse", name: "Till", username: "till", language: "German" }

await start("data", `smtp+plain://127.0.0.1:${post.address().port}`)
check("registering waits for the mail", (await door("/api/register", till)).status === 202)
const first = await mail(till.email, "Bestätige")
check("a mail in German, as plain text, from the address that was set", first.kind.startsWith("text/plain") && /chat@example\.org/.test(first.from))
const token = l => new URL(l).hash.slice(1) || new URL(l).searchParams.get("token") || new URL(l).pathname.split("/").pop()
const sid = cookie(await door("/api/door", { Confirm: { link: token(link(first, "")), password: till.password, username: null } }))
check("its link and the password sign in", !!sid)

await door("/api/door", { Forgot: { email: till.email } })
const again = await mail(till.email, "Neues Passwort")
const reset = await door("/api/door", { Reset: { link: token(link(again, "")), password: "another horse" } })
check("a mail sets a new password", reset.status === 200 && (await door("/api/sign-in", till)).status === 401)
const back = await door("/api/sign-in", { email: till.email, password: "another horse" }), me = cookie(back)
if (!me) console.error(back.status, await back.text())

check("no form for visitors before the operator wants it", (await fetch(`${url}/de/feedback`, { redirect: "manual" })).status !== 200)
const operator = await Client.open(port, me)
const works = x => operator.ask({ Operator: { 0: x } })
const set = await works({ Set: { values: [{ of: "PublicPages", value: "yes" }] } })
check("the operator publishes the pages", !!set.Operator)
const page = await fetch(`${url}/de/feedback`).then(r => r.text())
const names = [...page.matchAll(/name="([a-z]+)"/g)].map(m => m[1])
check("the form is there", ["lang", "kind", "text", "email", "website"].every(n => names.includes(n)))
const send = fields => fetch(url + /action="([^"]*)"/.exec(page)[1], { method: "POST", redirect: "manual", body: new URLSearchParams({ lang: "de", kind: "praise", website: "", ...fields }) })
const sent = await send({ text: "Schöne Seite, läuft gut", email: "gast@example.org" })
check("it answers with a page", sent.status === 303 && (await fetch(url + sent.headers.get("location"))).status === 200)
const list = async () => (await works({ Feedback: { 0: { List: {} } } })).Operator.Feedback.entries
check("nothing reaches the operator before the address is confirmed", (await list()).length === 0)
const ask = await mail("gast@example.org", "")
const opened = await fetch(link(ask, "/confirm"))
check("the link thanks", opened.ok && (await opened.text()).includes("<h1>"))
const entry = (await list())[0]
check("then the operator reads it", entry?.text === "Schöne Seite, läuft gut" && entry.kind === "Praise")
check("and hears of it by mail", (await mail(till.email, "")).text.includes("Schöne Seite"))
await works({ Feedback: { 0: { Answer: { id: entry.id, text: "Danke für die Worte!" } } } })
check("the answer reaches the visitor by mail", (await mail("gast@example.org", "")).text.includes("Danke für die Worte!"))
await send({ text: "Kauf das", email: "bot@example.org", website: "x" })
check("a program that fills in every field gets the same page and no mail", !mails.some(m => m.to === "bot@example.org"))
check("nobody tried to sign in at the mail server", !said.some(l => /^AUTH/i.test(l)))
check("no address and no token in the log", !/example\.org|token=[^…]/.test(log))
operator.ws.onclose = null
await stop()

said.length = 0
await start("data2", `smtp://name:secret@127.0.0.1:${post.address().port}`)
await door("/api/register", till)
for (let n = 0; n < 200 && !/no encryption/.test(log); n++) await new Promise(ok => setTimeout(ok, 50))
check("a password never goes to a mail server without encryption", /no encryption/.test(log) && !said.some(l => /^AUTH|secret/i.test(l)))
await stop()
process.exit(0)
