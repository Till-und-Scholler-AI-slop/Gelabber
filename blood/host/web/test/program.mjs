// The real server program on a free port with an empty folder. Leaves nothing behind.
import { spawn } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'

const free = () => new Promise(ok => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => ok(port)) }) })

/** Answers with its address, its folder, and how to stop it and start it again. `vars` gets the port. */
export async function serve(program, vars = () => ({})) {
  const folder = mkdtempSync(`${tmpdir()}/gelabber-live-`), port = await free(), url = `http://localhost:${port}`
  const env = { ...process.env, GELABBER_ADDRESS: `127.0.0.1:${port}`, GELABBER_DATA: `${folder}/data`, GELABBER_WEB: new URL('../../../.out/web', import.meta.url).pathname, ...vars(port) }
  let server
  process.on('exit', () => { server?.kill('SIGKILL'); rmSync(folder, { recursive: true, force: true }) })
  const start = async () => {
    server = spawn(program, { env, stdio: ['ignore', 'ignore', 'inherit'] })
    let ended
    server.once('exit', (code, signal) => { ended = `it ended with ${code ?? signal}` })
    // On a busy computer a program takes seconds to start.
    for (let i = 0; i < 600 && !ended; i++) try { await fetch(url); return } catch { await new Promise(ok => setTimeout(ok, 50)) }
    throw Error(`the server does not start: ${ended ?? 'no answer for 30 s'}`)
  }
  const stop = () => new Promise(ok => { server.once('exit', ok); server.kill('SIGKILL') })
  await start()
  return { url, folder, start, stop }
}
