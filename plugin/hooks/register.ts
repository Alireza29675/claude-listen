// The claude-listen plugin: the /claude-listen:copy-url command and the chat
// notices. It reaches the listener only through the claude-listen binary and
// never sees the key: the listener writes the clipboard itself.
import type { Hook, Register } from 'claude-code'

type Engine = Parameters<Hook<'session.start'>>[0]

const POLL_MS = 2000

type State = { port: number; generation: number; expires_at: number | null }

const listener = {
  // Proves to the listener that a copy request comes from this plugin and not
  // from a command Claude runs. It lives only in this module's memory and
  // reaches the helper on stdin.
  proof: randomHex(32),
  dir: undefined as string | undefined,
  bin: undefined as string | undefined,
  registration: 'pending' as 'pending' | 'done' | 'refused',
  generation: 0,
  isPolling: false,
}

export const register: Register = on => {
  on('session.start', async ($, e, next) => {
    listener.dir = await $.env.get('CLAUDE_LISTEN_DIR')
    listener.bin = await $.env.get('CLAUDE_LISTEN_BIN')
    if (listener.dir && listener.bin) {
      $.clock.every(POLL_MS, () => void poll($))
      void poll($)
    }
    return next(e)
  })

  on('command.run', { command: 'claude-listen:copy-url' }, async ($, e) => {
    if (e.origin.kind !== 'composer') {
      return { text: 'Only you can copy the URL, by typing /claude-listen:copy-url yourself.' }
    }
    if (!listener.dir || !listener.bin) {
      return { text: "This session isn't listening. Start Claude with claude-listen to get a webhook URL." }
    }
    await ensureRegistered($)
    if (listener.registration === 'refused') {
      return { text: 'Copying is off for this session. Restart claude-listen.' }
    }
    const answer = await helper($, '--listen-internal-copy')
    if (answer.startsWith('ok ')) {
      return { text: `Webhook URL copied. ${expiry(answer.slice(3))} It clears from the clipboard in 3 minutes.` }
    }
    return { text: `Couldn't copy the URL: ${reason(answer)}.` }
  }).catch(() => ({ text: "Couldn't copy the URL." }))
}

async function poll($: Engine) {
  if (listener.isPolling) return
  listener.isPolling = true
  try {
    await ensureRegistered($)
    const state = await readState($)
    if (!state) return
    if (listener.generation === 0) {
      $.ui.log(`listening on port ${state.port}. Run /claude-listen:copy-url to copy the webhook URL.`)
    } else if (state.generation !== listener.generation) {
      $.ui.log('key rotated. Run /claude-listen:copy-url to copy the new URL.')
      $.ui.toast('key rotated', { timeoutMs: 10_000 })
    }
    listener.generation = state.generation
  } finally {
    listener.isPolling = false
  }
}

async function ensureRegistered($: Engine) {
  if (listener.registration !== 'pending') return
  const answer = await helper($, '--listen-internal-register')
  if (answer === 'ok') {
    listener.registration = 'done'
  } else if (answer === 'err already-registered') {
    listener.registration = 'refused'
    $.ui.log('copying is off for this session: something else registered with the listener first. Restart claude-listen.')
  }
}

async function helper($: Engine, role: string): Promise<string> {
  if (!listener.bin) return 'err not-listening'
  const { stdout } = await $.process.run([listener.bin, role], { stdin: listener.proof, timeoutMs: 5000 })
  return stdout.trim()
}

async function readState($: Engine): Promise<State | undefined> {
  try {
    return JSON.parse(await $.fs.read(`${listener.dir}/state.json`)) as State
  } catch {
    return undefined
  }
}

function expiry(left: string): string {
  if (left === 'never') return "The key doesn't expire."
  const seconds = Number(left)
  if (seconds < 60) return 'The key expires in under a minute.'
  const hours = Math.floor(seconds / 3600)
  const minutes = Math.floor((seconds % 3600) / 60)
  return `The key expires in ${hours ? `${hours}h ` : ''}${minutes}m.`
}

function reason(answer: string): string {
  switch (answer) {
    case 'err not-ready':
    case 'err not-registered':
      return 'the listener is still starting, try again in a moment'
    case 'err clipboard':
      return 'the clipboard refused it'
    case 'err denied':
      return "the listener didn't accept this session's plugin. Restart claude-listen"
    default:
      return answer.replace(/^err /, '') || 'no answer from the listener'
  }
}

function randomHex(bytes: number): string {
  const buffer = new Uint8Array(bytes)
  crypto.getRandomValues(buffer)
  return Array.from(buffer, byte => byte.toString(16).padStart(2, '0')).join('')
}
