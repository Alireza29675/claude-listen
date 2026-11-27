import type { CSSProperties, ReactNode } from 'react'
import { AbsoluteFill, Easing, interpolate, spring, useCurrentFrame, useVideoConfig } from 'remotion'
import { CLAUDE_PATH, color, mono, sans } from './theme'

// The timeline, in frames at 30 fps.
const T = {
  typeCommand: 16,
  enter: 52,
  claudeOpens: 70,
  listening: 84,
  typeCopy: 104,
  copied: 136,
  chip: 146,
  split: 196,
  typeCurl: 222,
  response: 300,
  packet: 308,
  arrive: 336,
  answer: 352,
  outro: 420,
  check: 436,
  title: 462,
}
export const DURATION = 540

const clamp = { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' } as const
const ease = Easing.bezier(0.22, 1, 0.36, 1)

const between = (frame: number, from: number, to: number, a = 0, b = 1) =>
  interpolate(frame, [from, to], [a, b], { ...clamp, easing: ease })

const typed = (text: string, frame: number, start: number, perFrame = 1.4) =>
  text.slice(0, Math.max(0, Math.floor((frame - start) * perFrame)))

const isTyping = (text: string, frame: number, start: number, perFrame = 1.4) =>
  frame >= start && typed(text, frame, start, perFrame).length < text.length

export const Demo = () => {
  const frame = useCurrentFrame()
  const { fps } = useVideoConfig()

  const split = spring({ frame: frame - T.split, fps, config: { damping: 200 }, durationInFrames: 26 })
  const outro = between(frame, T.outro, T.outro + 14)
  const appear = spring({ frame, fps, config: { damping: 200 }, durationInFrames: 18 })

  return (
    <AbsoluteFill style={{ background: color.bg, fontFamily: mono, color: color.text }}>
      <Backdrop />
      <div style={{ opacity: 1 - outro, transform: `scale(${1 - outro * 0.04})` }}>
        <Window
          title="~/dev/doppio"
          left={interpolate(split, [0, 1], [280, 40])}
          scale={interpolate(split, [0, 1], [1, 0.88]) * interpolate(appear, [0, 1], [0.96, 1])}
          opacity={appear}
          glow={between(frame, T.arrive, T.arrive + 8) - between(frame, T.arrive + 40, T.arrive + 70)}
        >
          {frame < T.claudeOpens ? <Shell frame={frame} /> : <ClaudeSession frame={frame} />}
        </Window>
        <Window
          title="External service · deploy.sh"
          left={interpolate(split, [0, 1], [1260, 660])}
          width={500}
          opacity={split}
        >
          <Service frame={frame} />
        </Window>
        <UrlChip frame={frame} split={split} />
        <Packet frame={frame} />
      </div>
      <Outro frame={frame} />
    </AbsoluteFill>
  )
}

const Backdrop = () => (
  <AbsoluteFill
    style={{
      backgroundImage: `radial-gradient(circle at 50% 45%, rgba(167,139,250,0.12), transparent 55%), radial-gradient(rgba(255,255,255,0.06) 1px, transparent 1px)`,
      backgroundSize: '100% 100%, 22px 22px',
    }}
  />
)

const Window = ({
  title,
  left,
  width = 640,
  scale = 1,
  opacity = 1,
  glow = 0,
  children,
}: {
  title: string
  left: number
  width?: number
  scale?: number
  opacity?: number
  glow?: number
  children: ReactNode
}) => (
  <div
    style={{
      position: 'absolute',
      top: 128,
      left,
      width,
      height: 430,
      opacity,
      transform: `scale(${scale})`,
      transformOrigin: 'left center',
      background: color.window,
      border: `1px solid ${glow > 0 ? `rgba(167,139,250,${0.4 + glow * 0.5})` : color.border}`,
      borderRadius: 14,
      boxShadow: `0 30px 80px -30px rgba(0,0,0,0.8), 0 0 ${60 * glow}px ${8 * glow}px rgba(167,139,250,${0.35 * glow})`,
      overflow: 'hidden',
    }}
  >
    <div style={{ height: 38, display: 'flex', alignItems: 'center', gap: 8, padding: '0 14px', borderBottom: `1px solid ${color.border}` }}>
      {['#ff5f57', '#febc2e', '#28c840'].map(c => (
        <div key={c} style={{ width: 12, height: 12, borderRadius: 6, background: c, opacity: 0.85 }} />
      ))}
      <div style={{ flex: 1, textAlign: 'center', fontSize: 13, color: color.dim, marginRight: 52 }}>{title}</div>
    </div>
    <div style={{ padding: '18px 20px', fontSize: 15, lineHeight: 1.65 }}>{children}</div>
  </div>
)

const Caret = ({ on }: { on: boolean }) => {
  const frame = useCurrentFrame()
  const visible = on || Math.floor(frame / 15) % 2 === 0
  return <span style={{ color: color.violet, opacity: visible ? 1 : 0 }}>▍</span>
}

const Line = ({ children, style }: { children: ReactNode; style?: CSSProperties }) => (
  <div style={{ whiteSpace: 'pre-wrap', ...style }}>{children}</div>
)

const Shell = ({ frame }: { frame: number }) => {
  const command = 'claude-listen --resume'
  return (
    <>
      <Line>
        <span style={{ color: color.dim }}>~/dev/doppio </span>
        <span style={{ color: color.violet }}>❯ </span>
        {typed(command, frame, T.typeCommand, 0.9)}
        {frame < T.enter && <Caret on={isTyping(command, frame, T.typeCommand, 0.9)} />}
      </Line>
      {frame >= T.enter + 4 && (
        <Line style={{ color: color.dim }}>claude-listen: starting. Run /claude-listen:copy-url in the session.</Line>
      )}
    </>
  )
}

const ClaudeMark = ({ size = 18 }: { size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" style={{ display: 'block' }}>
    <path d={CLAUDE_PATH} fill={color.claude} />
  </svg>
)

const ClaudeSession = ({ frame }: { frame: number }) => {
  const command = '/claude-listen:copy-url'
  const answer = 'On it. Looking at the failing build on main…'
  const shown = (at: number) => ({ opacity: between(frame, at, at + 8), transform: `translateY(${between(frame, at, at + 8, 6, 0)}px)` })
  return (
    <>
      <div style={{ display: 'flex', alignItems: 'center', gap: 12, marginBottom: 14, ...shown(T.claudeOpens) }}>
        <ClaudeMark size={26} />
        <div>
          <div style={{ fontFamily: sans, fontWeight: 600, fontSize: 16 }}>Claude Code</div>
          <div style={{ fontSize: 13, color: color.dim }}>~/dev/doppio</div>
        </div>
      </div>
      <Line style={{ color: color.dim, ...shown(T.listening) }}>
        <span style={{ color: color.violet }}>⏺ </span>claude-listen: listening on port 53412
      </Line>
      <Line style={{ marginTop: 10, ...shown(T.listening + 6) }}>
        <span style={{ color: color.violet }}>❯ </span>
        {typed(command, frame, T.typeCopy, 0.9)}
        {frame < T.copied && <Caret on={isTyping(command, frame, T.typeCopy, 0.9)} />}
      </Line>
      {frame >= T.copied && (
        <Line style={{ color: color.dim, paddingLeft: 18, ...shown(T.copied) }}>
          ⎿ claude-listen: Webhook URL copied. The key expires in 1h 59m.
        </Line>
      )}
      {frame >= T.arrive && (
        <div style={{ marginTop: 14, ...shown(T.arrive) }}>
          <Line>
            <span style={{ color: color.violet }}>← claude-listen: </span>build failed on main
          </Line>
          <div style={{ display: 'flex', gap: 8, marginTop: 6, paddingLeft: 18 }}>
            {['repo=doppio', 'priority=high'].map(label => (
              <span key={label} style={{ fontSize: 13, padding: '1px 8px', borderRadius: 6, color: color.violet, background: 'rgba(167,139,250,0.12)', border: '1px solid rgba(167,139,250,0.3)' }}>
                {label}
              </span>
            ))}
          </div>
        </div>
      )}
      {frame >= T.answer && (
        <Line style={{ marginTop: 10 }}>
          <span style={{ color: color.claude }}>⏺ </span>
          {typed(answer, frame, T.answer, 1.6)}
        </Line>
      )}
    </>
  )
}

const KEY_MASK = '••••••••••'

const Service = ({ frame }: { frame: number }) => {
  // Typed as one string, then coloured by part.
  const parts: { text: string; color?: string; highlight?: boolean }[] = [
    { text: 'curl -X POST "http://127.0.0.1:53412/\n  ?key=' },
    { text: KEY_MASK, color: color.amber },
    { text: '\n  ' },
    { text: '&repo=doppio&priority=high', color: color.violet, highlight: true },
    { text: '" \\\n  -d "build failed on main"' },
  ]
  const total = parts.reduce((n, p) => n + p.text.length, 0)
  let budget = typed('x'.repeat(total), frame, T.typeCurl, 1.6).length
  const done = budget >= total
  return (
    <>
      <Line>
        <span style={{ color: color.green }}>$ </span>
        {parts.map((part, i) => {
          const text = part.text.slice(0, Math.max(0, budget))
          budget -= part.text.length
          return (
            <span
              key={i}
              style={{
                color: part.color,
                background: part.highlight && text ? 'rgba(167,139,250,0.14)' : undefined,
                borderRadius: 4,
              }}
            >
              {text}
            </span>
          )
        })}
        {frame >= T.typeCurl && frame < T.response && <Caret on={!done} />}
      </Line>
      {frame >= T.typeCurl + 54 && (
        <Line style={{ fontSize: 13, color: color.violet, paddingLeft: 18, marginTop: 4, opacity: between(frame, T.typeCurl + 54, T.typeCurl + 64) }}>
          ↑ any params you like, passed straight through
        </Line>
      )}
      {frame >= T.response && (
        <Line style={{ marginTop: 14, opacity: between(frame, T.response, T.response + 6) }}>
          <span style={{ color: color.green }}>202 Accepted</span>
          <span style={{ color: color.dim }}> {'{"id":"m_8f2k1c0a"}'}</span>
        </Line>
      )}
    </>
  )
}

/** The copied URL, with its key, leaving the session and going to the service. */
const UrlChip = ({ frame, split }: { frame: number; split: number }) => {
  if (frame < T.chip || frame > T.typeCurl + 20) return null
  const { fps } = useVideoConfig()
  const pop = spring({ frame: frame - T.chip, fps, config: { damping: 14, stiffness: 160 } })
  const fade = 1 - between(frame, T.typeCurl + 4, T.typeCurl + 20)
  return (
    <div
      style={{
        position: 'absolute',
        top: interpolate(split, [0, 1], [500, 96]),
        left: interpolate(split, [0, 1], [420, 720]),
        opacity: fade,
        transform: `scale(${pop})`,
        display: 'flex',
        alignItems: 'center',
        gap: 10,
        padding: '8px 14px',
        borderRadius: 999,
        background: '#18181b',
        border: '1px solid rgba(167,139,250,0.45)',
        boxShadow: '0 0 30px rgba(167,139,250,0.25)',
        fontSize: 14,
      }}
    >
      <span style={{ color: color.dim }}>URL + key</span>
      <span>
        http://127.0.0.1:53412/?key=<span style={{ color: color.amber }}>{KEY_MASK}</span>
      </span>
    </div>
  )
}

/** The message travelling from the service into the session. */
const Packet = ({ frame }: { frame: number }) => {
  const t = between(frame, T.packet, T.arrive)
  if (frame < T.packet || frame > T.arrive + 4) return null
  const [x0, y0, cx, cy, x1, y1] = [690, 352, 640, 236, 585, 362]
  const at = (u: number) => [
    (1 - u) ** 2 * x0 + 2 * (1 - u) * u * cx + u ** 2 * x1,
    (1 - u) ** 2 * y0 + 2 * (1 - u) * u * cy + u ** 2 * y1,
  ]
  const trail = [0.18, 0.12, 0.06].map(d => at(Math.max(0, t - d)))
  const [x, y] = at(t)
  return (
    <svg width={1200} height={700} style={{ position: 'absolute', inset: 0, overflow: 'visible' }}>
      <path d={`M${x0},${y0} Q${cx},${cy} ${x1},${y1}`} fill="none" stroke="rgba(167,139,250,0.25)" strokeWidth={1.5} strokeDasharray="4 6" />
      {trail.map(([tx, ty], i) => (
        <circle key={i} cx={tx} cy={ty} r={3 + i} fill={color.violet} opacity={0.15 + i * 0.15} />
      ))}
      <circle cx={x} cy={y} r={7} fill={color.violet} style={{ filter: `drop-shadow(0 0 10px ${color.violet})` }} />
      <g opacity={between(frame, T.packet, T.packet + 8)}>
        <rect x={cx - 66} y={412} width={132} height={24} rx={12} fill="#18181b" stroke="rgba(167,139,250,0.45)" />
        <text x={cx} y={428.5} textAnchor="middle" fill={color.violet} fontSize={13} fontFamily={mono}>
          channel message
        </text>
      </g>
    </svg>
  )
}

const Outro = ({ frame }: { frame: number }) => {
  if (frame < T.outro + 6) return null
  const ring = between(frame, T.check, T.check + 16)
  const tick = between(frame, T.check + 10, T.check + 22)
  const words = 'Claude, listen.'
  return (
    <AbsoluteFill style={{ alignItems: 'center', justifyContent: 'center', flexDirection: 'column', gap: 28 }}>
      <svg width={96} height={96} viewBox="0 0 96 96" style={{ filter: `drop-shadow(0 0 ${24 * ring}px rgba(167,139,250,0.55))` }}>
        <circle cx={48} cy={48} r={42} fill="none" stroke={color.violet} strokeWidth={4} strokeLinecap="round" pathLength={1} strokeDasharray={1} strokeDashoffset={1 - ring} transform="rotate(-90 48 48)" />
        <path d="M30 49 L43 62 L67 36" fill="none" stroke={color.violet} strokeWidth={6} strokeLinecap="round" strokeLinejoin="round" pathLength={1} strokeDasharray={1} strokeDashoffset={1 - tick} />
      </svg>
      <div style={{ fontFamily: sans, fontWeight: 600, fontSize: 68, letterSpacing: -1.5, height: 84 }}>
        {typed(words, frame, T.title, 0.55)}
        <Caret on={isTyping(words, frame, T.title, 0.55)} />
      </div>
    </AbsoluteFill>
  )
}
