// A person at a running server, for the smoke tests: the live connection, commands and what is heard.
export const check = (what, ok) => { if (!ok) { console.error("FAILED:", what); process.exit(1) } console.log("ok:", what) }

// Blood writes the variant `Server(x)` of an enum as {"Server": {"0": x}}.
const plain = (_, v) => v && typeof v === "object" && !Array.isArray(v) && Object.keys(v).join() === "0" ? v[0] : v

export class Client {
    waiting = new Map(); events = []; ears = []; ids = 0
    static async open(port, token) {
        const c = new Client()
        c.ws = new WebSocket(`ws://127.0.0.1:${port}/api/socket`, { headers: { Cookie: `sid=${token}`, Origin: `http://localhost:${port}` } })
        c.ws.onmessage = m => c.hear(JSON.parse(m.data, plain))
        c.ws.onclose = e => check(`the connection stays, but it closed with ${e.code}`, false)
        await new Promise((ok, no) => { c.ws.onopen = ok; c.ws.onerror = no })
        c.ws.send(JSON.stringify({ Hello: { version: 1, after: null } }))
        c.start = (await new Promise(ok => { c.welcome = ok })).start
        return c
    }
    hear(m) {
        if (m.Welcome) this.welcome(m.Welcome)
        if (m.Yes) this.waiting.get(m.Yes.id)(m.Yes.reply)
        if (m.No) this.waiting.get(m.No.id)(m.No)
        if (m.Event) { this.events.push(m.Event.event); this.ears.forEach(e => e()) }
    }
    ask(command) {
        const id = ++this.ids
        this.ws.send(JSON.stringify({ Ask: { id, command } }))
        return new Promise(ok => this.waiting.set(id, ok))
    }
    async heard(find) {
        for (;;) {
            const got = this.events.map(find).find(x => x)
            if (got) return got
            await new Promise(ok => this.ears.push(ok))
        }
    }
}
