// The window in a real browser: scrolling while a reply streams, and what an idle window costs. The mounted tests
// have no layout, so they cannot see a view that jumps or a screen that never rests (23 December 2026).
//
//   node scripts/browser-check.mjs [--dist <built preview>]
//
// Needs Chrome, Chromium or its headless shell: CHROME_PATH, a Playwright download or one on the PATH. The page is
// the preview build with its made-up data, so nothing here touches a real daemon, account or conversation.
import { spawn, spawnSync } from 'node:child_process'
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs'
import http from 'node:http'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const flag = (name) => { const at = process.argv.indexOf(name); return at < 0 ? null : process.argv[at + 1] ?? '' }
const work = mkdtempSync(path.join(os.tmpdir(), 'retinue-browser-'))
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

function findBrowser() {
  if (process.env.CHROME_PATH) return process.env.CHROME_PATH
  const downloads = path.join(os.homedir(), process.platform === 'win32' ? 'AppData/Local/ms-playwright' : process.platform === 'darwin' ? 'Library/Caches/ms-playwright' : '.cache/ms-playwright')
  for (const folder of existsSync(downloads) ? readdirSync(downloads).filter((name) => name.startsWith('chromium_headless_shell')).sort().reverse() : []) {
    for (const inner of readdirSync(path.join(downloads, folder))) {
      const file = path.join(downloads, folder, inner, process.platform === 'win32' ? 'chrome-headless-shell.exe' : 'chrome-headless-shell')
      if (existsSync(file)) return file
    }
  }
  for (const name of ['google-chrome', 'chromium', 'chromium-browser', 'chrome']) {
    const found = spawnSync(process.platform === 'win32' ? 'where' : 'which', [name], { encoding: 'utf8' })
    if (found.status === 0) return found.stdout.split(/\r?\n/)[0].trim()
  }
  return ['C:/Program Files/Google/Chrome/Application/chrome.exe', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].find((file) => existsSync(file)) ?? null
}

const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png', '.webp': 'image/webp', '.woff2': 'font/woff2', '.json': 'application/json' }
function serve(dist) {
  const server = http.createServer((request, response) => {
    const name = decodeURIComponent(new URL(request.url, 'http://x').pathname)
    const file = path.join(dist, name === '/' ? 'index.html' : name)
    if (!file.startsWith(dist) || !existsSync(file) || !statSync(file).isFile()) { response.writeHead(404).end(); return }
    response.writeHead(200, { 'content-type': TYPES[path.extname(file)] ?? 'application/octet-stream' }).end(readFileSync(file))
  })
  return new Promise((resolve) => server.listen(0, '127.0.0.1', () => resolve(server)))
}

async function openBrowser(file) {
  const child = spawn(file, ['--headless', '--remote-debugging-port=0', `--user-data-dir=${path.join(work, 'profile')}`, '--no-first-run', '--no-default-browser-check', '--disable-gpu', ...(process.env.CI ? ['--no-sandbox'] : []), 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] })
  const address = await new Promise((resolve, reject) => {
    let said = ''
    const timer = setTimeout(() => reject(new Error(`The browser did not start: ${said.slice(-400)}`)), 60_000)
    child.stderr.on('data', (chunk) => { said += chunk; const found = /ws:\/\/\S+/.exec(said); if (found) { clearTimeout(timer); resolve(found[0]) } })
    child.on('exit', () => { clearTimeout(timer); reject(new Error(`The browser stopped: ${said.slice(-400)}`)) })
  })
  return { child, port: new URL(address).port }
}

async function openPage(port, url) {
  const target = await (await fetch(`http://127.0.0.1:${port}/json/new?${encodeURIComponent(url)}`, { method: 'PUT' })).json()
  const socket = new WebSocket(target.webSocketDebuggerUrl)
  await new Promise((resolve, reject) => { socket.onopen = resolve; socket.onerror = () => reject(new Error('The page could not be reached.')) })
  let next = 0
  const waiting = new Map(), problems = []
  socket.onmessage = (event) => {
    const message = JSON.parse(event.data)
    if (message.method === 'Runtime.exceptionThrown') problems.push(message.params.exceptionDetails.exception?.description ?? message.params.exceptionDetails.text)
    const entry = waiting.get(message.id)
    if (entry) { waiting.delete(message.id); message.error ? entry.reject(new Error(message.error.message)) : entry.resolve(message.result) }
  }
  const send = (method, params = {}) => new Promise((resolve, reject) => { waiting.set(++next, { resolve, reject }); socket.send(JSON.stringify({ id: next, method, params })) })
  const run = async (expression) => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true })
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text)
    return result.value
  }
  await send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 820, deviceScaleFactor: 1, mobile: false })
  await send('Runtime.enable')
  await send('Performance.enable')
  const until = async (expression, what, limit = 60_000) => {
    for (const end = Date.now() + limit; Date.now() < end; await sleep(100)) if (await run(expression).catch(() => false)) return
    throw new Error(`${what} did not happen in ${limit / 1000} s.`)
  }
  const metrics = async () => Object.fromEntries((await send('Performance.getMetrics')).metrics.map(({ name, value }) => [name, value]))
  return { send, run, until, metrics, problems, close: () => { socket.close(); return fetch(`http://127.0.0.1:${port}/json/close/${target.id}`).catch(() => undefined) } }
}

const CONVERSATION = '/index.html?no-intro&bench&clean&idle&session=session-codex&agent=agent-codex'

/** Puts a long conversation on screen and hands the page a few helpers. */
async function openConversation(port, base) {
  const page = await openPage(port, base + CONVERSATION)
  await page.until("!!document.querySelector('.message-list') && !!window.__benchEmit", 'The conversation', 20_000)
  await page.run(`(async () => {
    const sessionId = 'session-codex', list = () => document.querySelector('.message-list')
    const say = (id, role, content) => window.__benchEmit('message.completed', { sessionId, messageId: id, message: { id, role, content, createdAt: new Date().toISOString() } })
    for (let turn = 0; turn < 12; turn += 1) { say('q' + turn, 'user', 'Question ' + turn); say('a' + turn, 'assistant', Array(6).fill('Answer ' + turn + ' has a paragraph long enough to wrap over more than one line in the window.').join('\\n\\n')) }
    const frame = () => new Promise((resolve) => requestAnimationFrame(resolve))
    window.check = {
      list, frame, gap: () => { const node = list(); return node.scrollHeight - node.scrollTop - node.clientHeight },
      stream: async (id, words, each) => { const turnId = 't-' + id; for (let word = 0; word < words; word += 1) { window.__benchEmit('message.delta', { sessionId, turnId, messageId: id, role: 'assistant', message: { id, role: 'assistant', turnId, createdAt: new Date().toISOString() }, delta: 'word' + word + (word % 12 === 11 ? '\\n\\n' : ' ') }); await frame(); each?.() } },
    }
  })()`)
  await page.until("document.querySelectorAll('.message-row').length > 8 && check.list().scrollHeight > check.list().clientHeight * 2", 'The long conversation', 20_000)
  return page
}
const wheel = (page, by) => page.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 700, y: 400, deltaX: 0, deltaY: by })

const CHECKS = {
  async 'a streaming reply keeps its newest line in view'(port, base) {
    const page = await openConversation(port, base)
    // The questions above count as just sent, and the window scrolls smoothly to a sent message for 260 ms (SEND_SCROLL_MS)
    // before it follows the end again. Measured inside that time, the first word reads as 73 px behind on some runs.
    await sleep(600)
    await page.run('check.list().scrollTop = check.list().scrollHeight, check.frame().then(check.frame)')
    const worst = await page.run('(async () => { let worst = 0; await check.stream("follow", 120, () => { worst = Math.max(worst, check.gap()) }); await new Promise((done) => setTimeout(done, 800)); return { worst, end: check.gap() } })()')
    await page.close()
    // One line may arrive a frame before the view follows it; more than two would be a visible jump.
    return { ok: worst.end <= 1 && worst.worst <= 60, detail: `furthest from the end ${Math.round(worst.worst)} px, at the end ${Math.round(worst.end)} px` }
  },
  async 'reading further up is never pulled back down'(port, base) {
    const page = await openConversation(port, base)
    await page.run('check.list().scrollTop = check.list().scrollHeight, check.frame().then(check.frame)')
    const streaming = page.run('check.stream("away", 150)')
    await sleep(300)
    await wheel(page, -30)
    await sleep(400)
    const before = await page.run('check.list().scrollTop')
    await streaming
    await sleep(500)
    const after = await page.run('({ top: check.list().scrollTop, gap: check.gap() })')
    await page.close()
    return { ok: Math.abs(after.top - before) <= 1 && after.gap > 30, detail: `the view moved ${Math.round(after.top - before)} px while ${Math.round(after.gap)} px arrived below` }
  },
  async 'an idle window rests'(port, base) {
    const page = await openPage(port, base + CONVERSATION)
    await page.until("!!document.querySelector('.message-list') && !!window.__benchEmit", 'The window', 20_000)
    // Some of the made-up conversations are at work, and their marks rightly move.
    await page.run("(() => { for (const id of ['session-codex', 'session-invoice-b']) window.__benchEmit('session.changed', { session: { id, state: 'idle' } }) })()")
    await sleep(5_000)
    const before = await page.metrics()
    await sleep(8_000)
    const after = await page.metrics(), spent = (name) => after[name] - before[name]
    const moving = await page.run("[...new Set(document.getAnimations().filter((item) => item.playState === 'running').map((item) => item.animationName ?? 'transition'))].join(', ')")
    await page.close()
    const styles = spent('RecalcStyleCount') / 8, script = spent('ScriptDuration') / 8 * 100
    return { ok: styles <= 12 && script <= 2, detail: `${styles.toFixed(1)} style passes and ${spent('LayoutCount') / 8} layouts a second, scripts ${script.toFixed(2)}% and all work ${(spent('TaskDuration') / 8 * 100).toFixed(1)}% of the time; moving: ${moving || 'nothing'}` }
  },
}

let server, browser, failed = 0
try {
  const file = findBrowser()
  if (!file) throw new Error('No Chrome or Chromium was found. Set CHROME_PATH to one.')
  let dist = flag('--dist')
  if (!dist) {
    dist = path.join(work, 'dist')
    const built = spawnSync('npx', ['vite', 'build', '--config', 'vite.preview.config.ts', '--outDir', dist, '--minify', 'false', '--logLevel', 'error'], { cwd: path.join(root, 'apps/desktop'), stdio: 'inherit', shell: process.platform === 'win32' })
    if (built.status !== 0) throw new Error('The preview page did not build.')
  }
  dist = path.resolve(dist)
  if (!existsSync(path.join(dist, 'index.html'))) throw new Error(`There is no built page in ${dist}.`)
  server = await serve(dist)
  browser = await openBrowser(file)
  for (const [name, check] of Object.entries(CHECKS)) {
    const { ok, detail } = await check(browser.port, `http://127.0.0.1:${server.address().port}`).catch((reason) => ({ ok: false, detail: reason.message }))
    if (!ok) failed += 1
    console.log(`${ok ? 'pass' : 'FAIL'}  ${name}: ${detail}`)
  }
} catch (reason) { failed += 1; console.error(reason.message) } finally {
  browser?.child.kill()
  server?.close()
  await sleep(300)
  rmSync(work, { recursive: true, force: true, maxRetries: 5 })
}
process.exit(failed ? 1 : 0)
