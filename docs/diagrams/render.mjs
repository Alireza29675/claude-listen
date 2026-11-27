// Builds the README diagrams as dark PNGs.
//
// diagram-kit (https://github.com/Alireza29675/diagram-kit) lays each spec out.
// This script then makes the claude-listen box glow and swaps the terminal icon
// on Claude Code for the Claude mark, which diagram-kit's Lucide icons don't have.
//
//   node docs/diagrams/render.mjs
//
// Set DIAGRAM_KIT to the create-diagram skill folder if it isn't found on its own.

import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const kit = process.env.DIAGRAM_KIT ?? findKit()
const { staticSvg, svgToPng } = await import(pathToFileURL(join(kit, 'scripts/lib/png.mjs')).href)

const VIOLET = '#a78bfa'
// The Claude mark, from Simple Icons (simpleicons.org), in Claude's orange.
const CLAUDE_COLOR = '#D97757'
const CLAUDE_PATH = 'm4.7144 15.9555 4.7174-2.6471.079-.2307-.079-.1275h-.2307l-.7893-.0486-2.6956-.0729-2.3375-.0971-2.2646-.1214-.5707-.1215-.5343-.7042.0546-.3522.4797-.3218.686.0608 1.5179.1032 2.2767.1578 1.6514.0972 2.4468.255h.3886l.0546-.1579-.1336-.0971-.1032-.0972L6.973 9.8356l-2.55-1.6879-1.3356-.9714-.7225-.4918-.3643-.4614-.1578-1.0078.6557-.7225.8803.0607.2246.0607.8925.686 1.9064 1.4754 2.4893 1.8336.3643.3035.1457-.1032.0182-.0728-.164-.2733-1.3539-2.4467-1.445-2.4893-.6435-1.032-.17-.6194c-.0607-.255-.1032-.4674-.1032-.7285L6.287.1335 6.6997 0l.9957.1336.419.3642.6192 1.4147 1.0018 2.2282 1.5543 3.0296.4553.8985.2429.8318.091.255h.1579v-.1457l.1275-1.706.2368-2.0947.2307-2.6957.0789-.7589.3764-.9107.7468-.4918.5828.2793.4797.686-.0668.4433-.2853 1.8517-.5586 2.9021-.3643 1.9429h.2125l.2429-.2429.9835-1.3053 1.6514-2.0643.7286-.8196.85-.9046.5464-.4311h1.0321l.759 1.1293-.34 1.1657-1.0625 1.3478-.8804 1.1414-1.2628 1.7-.7893 1.36.0729.1093.1882-.0183 2.8535-.607 1.5421-.2794 1.8396-.3157.8318.3886.091.3946-.3278.8075-1.967.4857-2.3072.4614-3.4364.8136-.0425.0304.0486.0607 1.5482.1457.6618.0364h1.621l3.0175.2247.7892.522.4736.6376-.079.4857-1.2142.6193-1.6393-.3886-3.825-.9107-1.3113-.3279h-.1822v.1093l1.0929 1.0686 2.0035 1.8092 2.5075 2.3314.1275.5768-.3218.4554-.34-.0486-2.2039-1.6575-.85-.7468-1.9246-1.621h-.1275v.17l.4432.6496 2.3436 3.5214.1214 1.0807-.17.3521-.6071.2125-.6679-.1214-1.3721-1.9246L14.38 17.959l-1.1414-1.9428-.1397.079-.674 7.2552-.3156.3703-.7286.2793-.6071-.4614-.3218-.7468.3218-1.4753.3886-1.9246.3157-1.53.2853-1.9004.17-.6314-.0121-.0425-.1397.0182-1.4328 1.9672-2.1796 2.9446-1.7243 1.8456-.4128.164-.7164-.3704.0667-.6618.4008-.5889 2.386-3.0357 1.4389-1.882.929-1.0868-.0062-.1579h-.0546l-6.3385 4.1164-1.1293.1457-.4857-.4554.0608-.7467.2307-.2429 1.9064-1.3114Z'

for (const name of ['overview', 'security']) {
  const out = mkdtempSync(join(tmpdir(), 'claude-listen-diagram-'))
  const spec = join(here, name, `${name}.yaml`)
  execFileSync('node', [join(kit, 'scripts/diagram.mjs'), 'build', spec, '--out', out, '--no-png', '--no-html'], { stdio: 'inherit' })
  const model = JSON.parse(readFileSync(join(out, `${name}.layout.json`), 'utf8'))
  rmSync(out, { recursive: true, force: true })

  const svg = withClaudeMark(withGlow(staticSvg(model, { theme: 'dark' }), 'listen'), 'claude')
  writeFileSync(join(here, name, `${name}.dark.png`), svgToPng(svg))
  console.log(`wrote docs/diagrams/${name}/${name}.dark.png`)
}

/** Tints a group violet and gives it a soft glow, so the product stands out. */
function withGlow(svg, groupId) {
  const group = new RegExp(`(<g class="dk-group" data-id="${groupId}">)<rect ([^>]*)/>`)
  const match = svg.match(group)
  if (!match) return svg
  const box = ['x', 'y', 'width', 'height', 'rx'].map(a => `${a}="${match[2].match(new RegExp(`\\b${a}="([^"]*)"`))[1]}"`).join(' ')
  const glow = `<rect ${box} fill="none" stroke="${VIOLET}" stroke-opacity="0.45" stroke-width="6" filter="url(#cl-glow)"/>`
  const fill = `<rect ${box} fill="${VIOLET}" fill-opacity="0.07" stroke="${VIOLET}" stroke-opacity="0.75" stroke-width="1.5"/>`
  const filter = '<filter id="cl-glow" x="-20%" y="-40%" width="140%" height="180%"><feGaussianBlur stdDeviation="12"/></filter>'
  const label = new RegExp(`(<g class="dk-group-label" data-id="${groupId}">[\\s\\S]*?<text [^>]*?)fill="[^"]*"`)
  return svg
    .replace('<defs>', `<defs>${filter}`)
    .replace(group, `$1${glow}${fill}`)
    .replace(label, `$1fill="${VIOLET}"`)
}

/** Replaces a part's Lucide icon with the Claude mark, in the same spot. */
function withClaudeMark(svg, nodeId) {
  const icon = new RegExp(`(<g class="dk-node" data-id="${nodeId}"[^>]*>[\\s\\S]*?)<g class="dk-icon" transform="([^"]*)"[^>]*>[\\s\\S]*?</g>`)
  return svg.replace(icon, `$1<g class="dk-icon" transform="$2"><path d="${CLAUDE_PATH}" fill="${CLAUDE_COLOR}"/></g>`)
}

function findKit() {
  const root = join(homedir(), '.claude/plugins/cache/diagram-kit/diagram-kit')
  const versions = existsSync(root) ? readdirSync(root).sort((a, b) => a.localeCompare(b, undefined, { numeric: true })) : []
  const found = versions.map(v => join(root, v, 'skills/create-diagram')).filter(existsSync).pop()
  if (!found) throw new Error('diagram-kit not found: set DIAGRAM_KIT to its create-diagram skill folder')
  return found
}
