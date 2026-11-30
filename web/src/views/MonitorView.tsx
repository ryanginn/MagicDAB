import { useEffect, useRef, useState } from 'react'
import { useStore } from '../store'
import { useT } from '../i18n'
import { ViewHeader } from '../components/common'
import type { MonitorMux, MonitorService } from '../types'

/** The loudness range of the chart (LUFS): quieter is drawn at the bottom. */
const TOP = 0
const BOTTOM = -40
/** The chart shows up to the last 10 minutes. */
const SPAN = 600

const color = (i: number, n: number) => `hsl(${Math.round((i * 360) / Math.max(n, 1) + 200) % 360} 70% 58%)`
const fmt = (v: number | null | undefined) => (v == null ? '' : v.toFixed(1))

/** Short-term loudness of the stations of one multiplex over the last minutes, one line each. */
function LoudnessChart({ mux, services, highlight }: { mux: MonitorMux; services: MonitorService[]; highlight: string | null }) {
  const t = useT()
  const hist = useStore((s) => s.monitorHistory)
  const box = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(600)
  useEffect(() => {
    const el = box.current
    if (!el) return
    const ro = new ResizeObserver(() => setWidth(el.clientWidth))
    ro.observe(el)
    setWidth(el.clientWidth)
    return () => ro.disconnect()
  }, [])
  const H = 190
  const [left, right, top, bottom] = [44, 10, 8, 22]
  const now = Date.now() / 1000
  const series = services.map((s) => hist[`${mux.channel}/${s.sid}`] ?? [])
  const first = Math.min(...series.map((p) => (p.length ? p[0][0] : now)), now)
  // (from the first value, at least a minute, at most SPAN)
  const t0 = Math.max(now - SPAN, Math.min(first, now - 60))
  const x = (s: number) => left + ((s - t0) / (now - t0)) * (width - left - right)
  const y = (v: number) => top + ((TOP - Math.max(BOTTOM, Math.min(TOP, v))) / (TOP - BOTTOM)) * (H - top - bottom)
  const path = (pts: [number, number | null][]) => {
    let d = ''
    let gap = true
    for (let i = 0; i < pts.length; i++) {
      const [ts, v] = pts[i]
      if (v == null || ts < t0 || (i > 0 && ts - pts[i - 1][0] > 10)) {
        gap = true
        if (v == null || ts < t0) continue
      }
      d += `${gap ? 'M' : 'L'}${x(ts).toFixed(1)},${y(v).toFixed(1)}`
      gap = false
    }
    return d
  }
  const minutes = Math.round((now - t0) / 60)
  return (
    <figure className="mon-chart">
      <figcaption>{t('mon_chart')}</figcaption>
      <div className="stats-plot" ref={box}>
        <svg width={width} height={H} role="img" aria-label={t('mon_chart')}>
          {[0, -10, -20, -30, -40].map((v) => (
            <g key={v}>
              <line className="grid" x1={left} x2={width - right} y1={y(v)} y2={y(v)} />
              <text className="axis" x={left - 6} y={y(v) + 4} textAnchor="end">
                {v}
              </text>
            </g>
          ))}
          <text className="axis" x={left} y={H - 6}>
            {`-${minutes} min`}
          </text>
          <text className="axis" x={width - right} y={H - 6} textAnchor="end">
            0
          </text>
          {services.map((s, i) => {
            const d = path(series[i])
            if (!d) return null
            const dim = highlight != null && highlight !== s.sid
            return <path key={s.sid} d={d} fill="none" stroke={color(i, services.length)} strokeWidth={highlight === s.sid ? 2.6 : 1.4} opacity={dim ? 0.18 : 0.95} />
          })}
        </svg>
      </div>
    </figure>
  )
}

/** Round tops for an axis: 1, 2, 5, 10, 20, 50... */
const nice = (v: number) => {
  const e = Math.pow(10, Math.floor(Math.log10(Math.max(v, 1e-9))))
  const f = v / e
  return (f <= 1 ? 1 : f <= 2 ? 2 : f <= 5 ? 5 : 10) * e
}

/** A small chart of a few measures over the last minutes (the reception of a multiplex). */
function SeriesChart({
  title,
  series,
  floor,
  unit,
  step,
}: {
  title: string
  series: { label: string; color: string; points: [number, number | null][] }[]
  floor: number
  unit: string
  /** the top of the axis a multiple of this (SNR: 10 dB) instead of 1, 2, 5, 10... */
  step?: number
}) {
  const box = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(400)
  useEffect(() => {
    const el = box.current
    if (!el) return
    const ro = new ResizeObserver(() => setWidth(el.clientWidth))
    ro.observe(el)
    setWidth(el.clientWidth)
    return () => ro.disconnect()
  }, [])
  const H = 130
  const [left, right, top, bottom] = [40, 8, 8, 20]
  const now = Date.now() / 1000
  const first = Math.min(...series.map((s) => (s.points.length ? s.points[0][0] : now)), now)
  const t0 = Math.max(now - SPAN, Math.min(first, now - 60))
  const peak = Math.max(floor, ...series.flatMap((s) => s.points.map((p) => p[1] ?? 0)))
  const ymax = step ? Math.ceil((peak * 1.05) / step) * step : nice(peak * 1.05)
  const x = (s: number) => left + ((s - t0) / (now - t0)) * (width - left - right)
  const y = (v: number) => top + (1 - Math.max(0, Math.min(v, ymax)) / ymax) * (H - top - bottom)
  const path = (pts: [number, number | null][]) => {
    let d = ''
    let gap = true
    for (let i = 0; i < pts.length; i++) {
      const [ts, v] = pts[i]
      if (v == null || ts < t0 || (i > 0 && ts - pts[i - 1][0] > 10)) {
        gap = true
        if (v == null || ts < t0) continue
      }
      d += `${gap ? 'M' : 'L'}${x(ts).toFixed(1)},${y(v).toFixed(1)}`
      gap = false
    }
    return d
  }
  return (
    <figure className="mon-chart">
      <figcaption>
        {title}
        {series.map((s) => (
          <span key={s.label} className="mon-key">
            <i style={{ background: s.color }} />
            {s.label}
          </span>
        ))}
      </figcaption>
      <div className="stats-plot" ref={box}>
        <svg width={width} height={H} role="img" aria-label={title}>
          {[0, 0.5, 1].map((f) => (
            <g key={f}>
              <line className="grid" x1={left} x2={width - right} y1={y(ymax * f)} y2={y(ymax * f)} />
              <text className="axis" x={left - 6} y={y(ymax * f) + 4} textAnchor="end">
                {`${+(ymax * f).toFixed(1)}${unit}`}
              </text>
            </g>
          ))}
          <text className="axis" x={left} y={H - 4}>
            {`-${Math.round((now - t0) / 60)} min`}
          </text>
          {series.map((s) => {
            const d = path(s.points)
            return d ? <path key={s.label} d={d} fill="none" stroke={s.color} strokeWidth={1.8} /> : null
          })}
        </svg>
      </div>
    </figure>
  )
}

/** SNR, FIC and audio errors of a multiplex over the last minutes. */
function Reception({ mux }: { mux: MonitorMux }) {
  const t = useT()
  const hist = useStore((s) => s.monitorSignal[mux.channel]) ?? []
  const rf = mux.source === 'tuner' || mux.source === 'file'
  const pick = (i: 1 | 2 | 3) => hist.map((p) => [p[0], p[i]] as [number, number | null])
  return (
    <div className="mon-reception">
      {rf && <SeriesChart title={t('mon_snr_chart')} unit="" floor={20} step={10} series={[{ label: 'SNR', color: 'var(--accent)', points: pick(1) }]} />}
      <SeriesChart
        title={t('mon_err_chart')}
        unit="%"
        floor={1}
        series={[
          { label: 'FIC', color: 'var(--sig-low)', points: pick(2) },
          { label: t('mon_audio'), color: 'var(--sig-mid)', points: pick(3) },
        ]}
      />
    </div>
  )
}

function Mux({ mux }: { mux: MonitorMux }) {
  const t = useT()
  const [highlight, setHighlight] = useState<string | null>(null)
  const audio = mux.services.filter((s) => s.isAudio).sort((a, b) => (a.label ?? '').localeCompare(b.label ?? ''))
  const sig = mux.signal ?? {}
  const q = mux.quality
  const fic = sig.fibErrorRate
  const rf = mux.source === 'tuner' || mux.source === 'file'
  return (
    <section className="mon-mux">
      <header className="mon-head">
        <h3>
          <span className="mon-ch">{mux.channel}</span>
          {mux.ensemble?.label?.trim() ?? ''}
        </h3>
        <span className="mon-tag">{mux.receiver === 'main' ? t('mon_main') : t('mon_side')}</span>
        <span className="mon-tag">{mux.source === 'tuner' ? t('mon_tuner') : mux.source.toUpperCase()}</span>
      </header>
      <div className="mon-signal">
        {!mux.connected && <span className="mon-bad">{t('mon_no_input')}</span>}
        {mux.connected && (
          <span className={sig.synced ? 'mon-ok' : 'mon-bad'}>
            <i className="mon-dot" />
            {sig.synced ? t('mon_synced') : t('mon_no_sync')}
          </span>
        )}
        {rf && sig.snr != null && (
          <span>
            SNR {sig.snr.toFixed(1)} dB
            {q?.snrMin60 != null && <small>{`(${t('mon_min_mean').replace('{min}', q.snrMin60.toFixed(1)).replace('{mean}', (q.snrMean60 ?? 0).toFixed(1))})`}</small>}
          </span>
        )}
        {fic != null && q?.ficErrorPercent60 == null && <span className={fic > 0.05 ? 'mon-bad' : ''}>{`${t('mon_fic')} ${(fic * 100).toFixed(1)}%`}</span>}
        {q?.ficErrorPercent60 != null && <span className={q.ficErrorPercent60 > 1 ? 'mon-bad' : ''}>{`${t('mon_fic_minute')} ${q.ficErrorPercent60.toFixed(1)}%`}</span>}
        {q?.auErrorPercent60 != null && <span className={q.auErrorPercent60 > 0 ? 'mon-bad' : ''}>{`${t('mon_au_minute')} ${q.auErrorPercent60.toFixed(1)}%`}</span>}
        {!!q?.unsyncedSeconds60 && <span className="mon-bad">{t('mon_unsynced').replace('{n}', String(q.unsyncedSeconds60))}</span>}
      </div>
      <Reception mux={mux} />
      <LoudnessChart mux={mux} services={audio} highlight={highlight} />
      <div className="table-wrap">
        <table className="table mon-table">
          <thead>
            <tr>
              <th />
              <th>{t('mon_station')}</th>
              <th className="num">kbit/s</th>
              <th>{t('mon_short')}</th>
              <th className="num">{t('mon_mean')}</th>
              <th className="num">{t('mon_max')}</th>
              <th className="num">{t('mon_peak')}</th>
              <th className="num">{t('mon_silence')}</th>
              <th className="num">{t('mon_errors')}</th>
            </tr>
          </thead>
          <tbody>
            {audio.map((s, i) => {
              const a = s.audio
              const silent = (a?.silentSeconds ?? 0) >= 10
              const err = s.errors?.auErrorPercent
              const fill = a?.shortTerm == null ? 0 : Math.max(0, Math.min(1, (a.shortTerm - BOTTOM) / (TOP - BOTTOM)))
              return (
                <tr
                  key={s.sid}
                  className={silent ? 'mon-silent' : ''}
                  onPointerEnter={() => setHighlight(s.sid)}
                  onPointerLeave={() => setHighlight(null)}
                >
                  <td>
                    <span className="mon-swatch" style={{ background: color(i, audio.length) }} />
                  </td>
                  <td title={s.dls ?? ''}>
                    {s.label?.trim() || s.sid}
                    <span className="mon-sid">{s.sid}</span>
                  </td>
                  <td className="num">{s.bitrate ?? ''}</td>
                  {a ? (
                    <>
                      <td>
                        <div className="mon-meter">
                          <span style={{ width: `${(fill * 100).toFixed(0)}%` }} />
                          <b>{fmt(a.shortTerm)}</b>
                        </div>
                      </td>
                      <td className="num">{fmt(a.mean60)}</td>
                      <td className="num">{fmt(a.max60)}</td>
                      <td className={'num' + ((a.peak60 ?? -99) > -0.1 ? ' mon-bad' : '')}>{fmt(a.peak60)}</td>
                      <td className={'num' + (silent ? ' mon-bad' : '')}>{a.silentSeconds > 0 ? `${a.silentSeconds} s` : ''}</td>
                    </>
                  ) : (
                    <td colSpan={5} className="hint">
                      {t('mon_not_measured')}
                    </td>
                  )}
                  <td className={'num' + (err ? ' mon-bad' : '')}>{err == null ? '' : `${err.toFixed(1)}%`}</td>
                </tr>
              )
            })}
          </tbody>
        </table>
      </div>
    </section>
  )
}

/** Monitoring: the loudness, silence and errors of every station decoded, per multiplex (crates/server/src/monitor.rs). */
export default function MonitorView() {
  const t = useT()
  const data = useStore((s) => s.monitor)
  // (the chart moves on between the messages)
  const [, tick] = useState(0)
  useEffect(() => {
    const id = setInterval(() => tick((n) => n + 1), 2000)
    return () => clearInterval(id)
  }, [])
  return (
    <>
      <ViewHeader />
      <div className="view-body mon-view">
        <h2>{t('nav_monitor')}</h2>
        {!data && <div className="hint">{t('mon_waiting')}</div>}
        {data && !data.monitorAll && <div className="hint">{t('mon_only_listened')}</div>}
        {data?.scanning && <div className="hint">{t('mon_scanning')}</div>}
        {data && !data.multiplexes.length && <div className="hint">{t('mon_none')}</div>}
        {data?.multiplexes.map((m) => <Mux key={`${m.receiver}/${m.channel}`} mux={m} />)}
        <div className="hint">{t('mon_api_hint')}</div>
      </div>
    </>
  )
}
