// usage: node smoke.mjs PORT TOKEN TOKEN FILE [again] : two people at the running server. The second time
// everything of the first has to be there, and the same keys must make nothing new.
import { check, Client } from "./client.mjs"

const [port, till, rafi, file, again] = process.argv.slice(2)
setTimeout(() => check("within ten seconds", false), 10000).unref()

const a = await Client.open(port, till), b = await Client.open(port, rafi)
const server = (await a.ask({ Server: { 0: { Create: { key: "s", name: "Home", language: "English" } } } })).Server.Created
if (!again) {
    const joined = await a.heard(e => e.Server?.Joined)
    check("a server with a text and a voice room", joined.rooms.map(r => r.kind).join() === "Category,Text,Category,Voice")
    const made = await a.ask({ Invite: { 0: { Make: { key: "i", server, terms: { hours: 24, uses: null, roles: [] }, another: false } } } })
    await b.ask({ Invite: { 0: { Take: { code: made.Invite.Made.invite.code } } } })
    check("the owner sees the second person arrive", (await a.heard(e => e.Server?.Arrived)).user.name === "rafi")
    const room = joined.rooms.find(r => r.kind === "Text").id
    for (let n = 0; n < 60; n++) await b.ask({ Message: { 0: { Send: { key: `k${n}`, room, text: `nr ${n}` } } } })
    const sent = (await a.ask({ Message: { 0: { Send: { key: "p", room, text: "Look", files: [Number(file)] } } } })).Message.Sent.message
    check("the other one hears a message with a picture", (await b.heard(e => e.Message?.New?.message.files?.length && e.Message.New)).message.id === sent.id)
    await a.ask({ Message: { 0: { Edit: { id: sent.id, text: "Look here" } } } })
    check("and its change", (await b.heard(e => e.Message?.Edited)).text === "Look here")
    const first = (await b.heard(e => e.Message?.New?.message.text === "nr 0" && e.Message.New)).message
    await a.ask({ Message: { 0: { Delete: { id: first.id } } } })
    check("and that one is gone", (await b.heard(e => e.Message?.Deleted)).id === first.id)
}
const home = again ? a.start.servers : (await Client.open(port, till)).start.servers
check("the first picture shows the server once", home.servers.length === 1 && home.servers[0].id === server && home.rooms.length === 4)
const room = home.rooms.find(r => r.kind === "Text").id
const twice = await b.ask({ Message: { 0: { Send: { key: "k5", room, text: "nr 5" } } } })
const newest = (await b.ask({ Message: { 0: { Read: { room, part: "Newest" } } } })).Message.Page
const older = (await b.ask({ Message: { 0: { Read: { room, part: { Before: { 0: newest.messages[0].id } } } } } })).Message.Page
const all = [...older.messages, ...newest.messages].filter(m => !m.line)
check("60 messages in two pages, each once", all.length === 60 && newest.messages.length === 50 && !older.older && all.at(-1).text === "Look here")
check("the same key makes nothing new", all.find(m => m.text === "nr 5").id === twice.Message.Sent.message.id)
process.exit(0)
