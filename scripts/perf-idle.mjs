// Idle CPU measurement that `perf-gate.mjs` does not cover: CPU time the daemon
// uses over a quiet window with nothing running. Uses the same seeded database
// and the same ready line as `perf-gate.mjs`.
//
// Usage:
//   node scripts/perf-idle.mjs [--daemon <retinued>] [--seed <perf-seed>]
//                                [--idle-seconds 60] [--settle-seconds 2] [--json]
import { spawn, spawnSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const exe = process.platform === 'win32' ? '.exe' : ''
const options = parseArgs(process.argv.slice(2))

function parseArgs(argv) {
  const found = { daemon: null, seed: null, idleSeconds: 60, settleSeconds: 2, json: false }
  for (let at = 0; at < argv.length; at += 1) {
    const value = argv[at]
    if (value === '--daemon') found.daemon = argv[++at] ?? null
    else if (value === '--seed') found.seed = argv[++at] ?? null
    else if (value === '--idle-seconds') found.idleSeconds = Number(argv[++at])
    else if (value === '--settle-seconds') found.settleSeconds = Number(argv[++at])
    else if (value === '--json') found.json = true
    else if (value === '--help' || value === '-h') { console.log('node scripts/perf-idle.mjs [--daemon <path>] [--seed <path>] [--idle-seconds 60] [--settle-seconds 2] [--json]'); process.exit(0) }
    else { console.error(`perf-idle: unknown argument ${value}`); process.exit(2) }
  }
  return found
}

function findBinary(explicit, envNames, name) {
  const attempts = []
  if (explicit) attempts.push(explicit)
  for (const key of envNames) if (process.env[key]) attempts.push(process.env[key])
  const targets = [process.env.CARGO_TARGET_DIR, path.join(root, 'target')].filter(Boolean)
  for (const target of targets) {
    attempts.push(path.join(target, 'release', name + exe), path.join(target, 'debug', name + exe))
  }
  const found = attempts.find((candidate) => candidate && existsSync(candidate))
  if (!found) { console.error(`perf-idle: could not find ${name}${exe}`); process.exit(2) }
  return found
}

const daemonPath = findBinary(options.daemon, ['RETINUED', 'RETINUE_DAEMON_BIN'], 'retinued')
const seedPath = findBinary(options.seed, ['PERF_SEED_BIN'], 'perf-seed')

/** Processor seconds used by one pid, or null when the platform cannot say. */
function cpuSeconds(pid) {
  if (process.platform === 'win32') {
    const result = spawnSync('powershell', ['-NoProfile', '-NonInteractive', '-Command', `(Get-Process -Id ${Number(pid)}).CPU`], { encoding: 'utf8' })
    const value = Number(String(result.stdout).trim())
    return Number.isFinite(value) ? value : null
  }
  try {
    const stat = readFileSync(`/proc/${pid}/stat`, 'utf8').split(' ')
    const ticks = Number(stat[13]) + Number(stat[14])
    return ticks / 100
  } catch { return null }
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

async function main() {
  const work = mkdtempSync(path.join(os.tmpdir(), 'retinue-perf-idle-'))
  const database = path.join(work, 'seed.db')
  try {
    const seeded = spawnSync(seedPath, ['--db', database, '--conversations', '200', '--messages', '2000', '--long-messages', '1000'], { encoding: 'utf8' })
    if (seeded.status !== 0) { console.error(`perf-idle: seeding failed\n${seeded.stdout ?? ''}${seeded.stderr ?? ''}`); process.exit(2) }
    const child = spawn(daemonPath, [], {
      env: { ...process.env, RETINUE_DB_PATH: database, RETINUE_PARENT_PID: String(process.pid) },
      stdio: ['ignore', 'pipe', 'pipe'],
      windowsHide: true,
    })
    let buffered = ''
    let ready = false
    let stderr = ''
    child.stderr.on('data', (chunk) => { stderr = (stderr + String(chunk)).split(/\r?\n/).slice(-4).join('\n') })
    child.stdout.on('data', (chunk) => {
      if (ready) return
      buffered += String(chunk)
      for (const line of buffered.split(/\r?\n/)) {
        if (!line.trim().startsWith('{')) continue
        try { if (JSON.parse(line).type === 'retinued.ready') ready = true } catch { /* partial */ }
      }
    })
    const deadline = Date.now() + 60_000
    while (!ready) {
      if (child.exitCode !== null) throw new Error(`daemon exited before ready: ${stderr.trim()}`)
      if (Date.now() > deadline) throw new Error(`daemon not ready in 60 s: ${stderr.trim()}`)
      await sleep(50)
    }
    await sleep(options.settleSeconds * 1000)
    const before = cpuSeconds(child.pid)
    const wallStart = process.hrtime.bigint()
    await sleep(options.idleSeconds * 1000)
    const wall = Number(process.hrtime.bigint() - wallStart) / 1e9
    const after = cpuSeconds(child.pid)
    const cpu = before !== null && after !== null ? after - before : null
    const measured = {
      idleSeconds: Number(wall.toFixed(2)),
      scaleSeconds: options.idleSeconds,
      idleCpuSeconds: cpu === null ? null : Number(cpu.toFixed(3)),
      idleCpuPercentOfOneCore: cpu === null || wall <= 0 ? null : Number(((cpu / wall) * 100).toFixed(2)),
      seeded: JSON.parse(String(seeded.stdout).trim().split(/\r?\n/).at(-1)),
    }
    if (options.json) console.log(JSON.stringify(measured, null, 2))
    else {
      console.log(`idle window: ${measured.idleSeconds} s`)
      console.log(`idle CPU: ${measured.idleCpuSeconds ?? 'unknown'} s (${measured.idleCpuPercentOfOneCore ?? 'unknown'}% of one core)`)
    }
    child.kill()
    await Promise.race([new Promise((done) => child.once('exit', done)), sleep(5000)])
    if (child.exitCode === null) child.kill('SIGKILL')
  } finally {
    await sleep(300)
    rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
  }
  process.exit(0)
}

main().catch((error) => { console.error(`perf-idle: ${error?.message ?? error}`); process.exit(2) })
