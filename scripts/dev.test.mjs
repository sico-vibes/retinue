import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join, resolve } from 'node:path'
import test from 'node:test'
import { devConfig, devEnvironment } from './dev.mjs'

const base = JSON.parse(readFileSync(new URL('../apps/desktop/src-tauri/tauri.conf.json', import.meta.url), 'utf8'))

test('the development app keeps its data inside the build folder, never beside the installed app', () => {
  const env = devEnvironment({ HOME: homedir(), XDG_DATA_HOME: join(homedir(), '.local', 'share') }, '/repo')
  assert.equal(env.CARGO_TARGET_DIR, resolve('/repo', 'target', 'desktop-dev'))
  assert.equal(env.RETINUE_DB_PATH, resolve('/repo', 'target', 'desktop-dev', 'dev-data', 'retinue.db'))
  assert.equal(devEnvironment({ RETINUE_DB_PATH: '/tmp/a/retinue.db' }, '/repo').RETINUE_DB_PATH, resolve('/tmp/a/retinue.db'))
})

test('the development app has its own identifier and may reach only its own local server', () => {
  const config = devConfig(base, 1427)
  assert.equal(config.identifier, `${base.identifier}.dev`)
  assert.equal(config.build.devUrl, 'http://127.0.0.1:1427')
  assert.match(config.app.security.devCsp, /connect-src [^;]*http:\/\/127\.0\.0\.1:1427 ws:\/\/127\.0\.0\.1:1427;/)
  assert.equal(config.app.security.csp, base.app.security.csp)
  assert.equal(config.app.windows.find((window) => window.label === 'main').title, 'Retinue Development')
  assert.notEqual(base.identifier, config.identifier, 'the shared configuration is not changed')
})
