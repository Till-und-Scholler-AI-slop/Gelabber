// usage: node shot.mjs OUT SCENE... : pictures of scenes as the browser draws them, light and dark, wide and phone. SHOT_HEIGHT=2400 shows a long page whole.
import { mkdir } from 'node:fs/promises'
import { launch, open, scene } from './site.mjs'

const [out, ...scenes] = process.argv.slice(2)
await mkdir(out, { recursive: true })
const browser = await launch('chromium')
let bad = 0
const one = async ([name, phone, dark]) => {
  const page = await open(browser, { width: phone ? 390 : 1280, height: Number(process.env.SHOT_HEIGHT ?? 800), dark, touch: phone })
  try {
    await scene(page, name, phone)
    await page.waitForFunction(() => [...document.images].every(i => i.complete))
    await page.mouse.move(phone ? 1 : 700, 2)
    await page.evaluate(() => Promise.all(document.getAnimations().filter(a => a.effect.getComputedTiming().endTime !== Infinity).map(a => a.finished.catch(() => {}))))
  } catch (e) { page.problems.push(String(e).split('\n')[0]) }
  const file = `${out}/${name}-web-${phone ? 'phone' : 'wide'}-${dark ? 'dark' : 'light'}.png`
  await page.screenshot({ path: file })
  if (page.problems.length) { bad++; console.error(file, page.problems) }
  await page.context().close()
}
const jobs = scenes.flatMap(name => [[name, false, true], [name, false, false], [name, true, true], [name, true, false]])
await Promise.all([1, 2, 3, 4].map(async () => { while (jobs.length) await one(jobs.shift()) }))
await browser.close()
process.exit(bad ? 1 : 0)
