// The real server program on a free port with an empty folder, or one that runs in a container. Leaves nothing behind.
import { spawn } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { request } from 'node:http'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'

const free = () => new Promise(ok => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => ok(port)) }) })

/** The server of tools/image-live.sh, whose proxy and ports somebody else has opened. Docker itself stops and starts it. */
async function boxed(url, box) {
  const order = what => new Promise((ok, no) => request({ socketPath: '/var/run/docker.sock', method: 'POST', path: `/containers/${box}/${what}` }, r => { r.resume(); r.on('end', () => r.statusCode < 400 ? ok() : no(Error(`docker ${what}: ${r.statusCode}`))) }).on('error', no).end())
  const start = async () => {
    await order('start')
    // The proxy in front answers for a server that is not there yet, with 502.
    for (const until = Date.now() + 60_000; Date.now() < until;) { if ((await fetch(url).catch(() => null))?.ok) return; await new Promise(ok => setTimeout(ok, 50)) }
    throw Error('the server does not start within a minute')
  }
  return { url, numbers: 'http://server:8080/metrics', start, stop: () => order('stop?t=15') }
}

/** Answers with its address, its folder, and how to stop it and start it again. `vars` gets the port. */
export async function serve(program, vars = () => ({})) {
  if (process.env.GELABBER_AT) return boxed(process.env.GELABBER_AT, process.env.GELABBER_BOX)
  const folder = mkdtempSync(`${tmpdir()}/gelabber-live-`), port = await free(), url = `http://localhost:${port}`
  const env = { ...process.env, GELABBER_ADDRESS: `127.0.0.1:${port}`, GELABBER_DATA: `${folder}/data`, GELABBER_WEB: new URL('../../../.out/web', import.meta.url).pathname, ...vars(port) }
  let server
  process.on('exit', () => { server?.kill('SIGKILL'); rmSync(folder, { recursive: true, force: true }) })
  const start = async () => {
    server = spawn(program, { env, stdio: ['ignore', 'ignore', 'inherit'] })
    // It needs two seconds of a processor to start, and on a busy computer many times that.
    for (const until = Date.now() + 60_000; Date.now() < until && server.exitCode === null;) try { await fetch(url); return } catch { await new Promise(ok => setTimeout(ok, 50)) }
    throw Error(server.exitCode === null ? 'the server does not start within a minute' : 'the server ended at its start')
  }
  const stop = () => new Promise(ok => { server.once('exit', ok); server.kill('SIGKILL') })
  await start()
  return { url, numbers: `${url}/metrics`, folder, start, stop }
}
