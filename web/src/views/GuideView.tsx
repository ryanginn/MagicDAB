import { useEffect, useMemo, useState } from 'react'
import { useStore, type Programme } from '../store'
import { useT } from '../i18n'
import { ViewHeader, Logo } from '../components/common'
import { send } from '../ws'
import { selectService } from '../actions'

export default function GuideView() {
  const t = useT()
  const index = useStore((s) => s.epgIndex)
  const indexNet = useStore((s) => s.epgIndexNet)
  const epg = useStore((s) => s.epg)
  const epgNet = useStore((s) => s.epgNet)
  const useRadioDns = useStore((s) => s.useRadioDns)
  const ens = useStore((s) => s.ensemble)
  const list = useStore((s) => s.serviceList)
  const selected = useStore((s) => s.selected)
  // over the air first, then the stations with a guide from RadioDNS only; of the
  // multiplex listened to (the guide of a station no longer in it, or of another
  // multiplex, stays stored and comes back with it)
  const here = useMemo(() => new Set((ens.services ?? []).map((x) => x.sid)), [ens.services])
  const sids = useMemo(
    () =>
      [...new Set([...Object.keys(index), ...(useRadioDns ? Object.keys(indexNet) : [])])]
        .map((h) => parseInt(h, 16))
        .filter((s) => here.size === 0 || here.has(s)),
    [index, indexNet, useRadioDns, here],
  )
  const [sid, setSid] = useState<number | null>(null)
  const cur = sid ?? (selected && sids.includes(selected.sid) ? selected.sid : sids[0] ?? null)
  useEffect(() => {
    if (cur !== null) send({ type: 'getEpg', sid: cur })
  }, [cur])
  const label = (s: number) =>
    ens.services?.find((x) => x.sid === s)?.label ?? list.flatMap((e) => e.services).find((x) => x.sid === s)?.label ?? s.toString(16).toUpperCase()
  // RadioDNS fills the times the guide received over the air leaves empty
  const progs = useMemo(() => {
    if (cur === null) return []
    const air = epg[cur] ?? []
    const end = (p: Programme) => p.start + Math.max(p.duration, 1)
    const net = (useRadioDns ? epgNet[cur] ?? [] : [])
      .filter((p) => !air.some((a) => p.start < end(a) && a.start < end(p)))
      .map((p) => ({ ...p, net: true }))
    return [...air, ...net].sort((a, b) => a.start - b.start)
  }, [cur, epg, epgNet, useRadioDns])
  const now = Date.now() / 1000
  // a schedule whose programmes all ended long ago (sent by the broadcaster as such)
  const outdated = progs.length > 0 && progs.every((p) => p.start + p.duration < now - 86400)
  const thisYear = new Date().getFullYear()
  const byDay = useMemo(() => {
    const m = new Map<string, typeof progs>()
    for (const p of progs) {
      const date = new Date(p.start * 1000)
      const d = date.toLocaleDateString(undefined, {
        weekday: 'long',
        day: '2-digit',
        month: '2-digit',
        ...(date.getFullYear() !== thisYear ? { year: 'numeric' } : {}),
      })
      if (!m.has(d)) m.set(d, [])
      m.get(d)!.push(p)
    }
    return [...m.entries()]
  }, [progs])
  return (
    <>
      <ViewHeader />
      {sids.length === 0 ? (
        <div className="empty">{t('epg_empty')}</div>
      ) : (
        <div className="guide">
          <div className="guide-services">
            {sids.map((s) => (
              <div key={s} className={'svc-item' + (s === cur ? ' selected' : '')} onClick={() => setSid(s)} onDoubleClick={() => selectService(s, 0)}>
                <Logo label={label(s)} sid={s} small />
                <div className="txt">
                  <div className="lbl">{label(s)}</div>
                  <div className="sid">
                    {(() => {
                      // the number received over the air; RadioDNS adds to it ("+") or is all there is
                      const h = s.toString(16).toUpperCase()
                      const net = useRadioDns ? indexNet[h] : undefined
                      return (
                        <>
                          {index[h] ?? net} {t('programmes')}
                          {net ? (
                            <span className="src-tag net guide-src" title={t('epg_radiodns')}>
                              {index[h] ? '+ RadioDNS' : 'RadioDNS'}
                            </span>
                          ) : null}
                        </>
                      )
                    })()}
                  </div>
                </div>
              </div>
            ))}
          </div>
          <div className="guide-list">
            {outdated && (
              <div className="banner update" style={{ textAlign: 'left' }}>
                {t('epg_outdated').replace('{d}', new Date(progs[progs.length - 1].start * 1000).toLocaleDateString())}
              </div>
            )}
            {byDay.map(([day, items]) => (
              <div key={day}>
                <div className="guide-day">{day}</div>
                {items.map((p, i) => {
                  const live = now >= p.start && now < p.start + p.duration
                  return (
                    <div key={i} className={'guide-item' + (live ? ' live' : '') + (p.start + p.duration < now ? ' past' : '')}>
                      <div className="guide-time">
                        {new Date(p.start * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}
                        <span className="hint"> {Math.round(p.duration / 60)} min</span>
                      </div>
                      <div>
                        <div className="guide-title">
                          {live && <span className="live-dot">●</span>} {p.name}
                          {p.net && (
                            <span className="src-tag net guide-src" title={t('epg_radiodns')}>
                              RadioDNS
                            </span>
                          )}
                        </div>
                        {p.description && <div className="hint">{p.description}</div>}
                      </div>
                    </div>
                  )
                })}
              </div>
            ))}
          </div>
        </div>
      )}
    </>
  )
}
