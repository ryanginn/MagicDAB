import { useState } from 'react'
import { useStore } from '../store'
import { useT } from '../i18n'
import SpiView from './SpiView'
import TrafficView from './TrafficView'
import AnnLogView from './AnnLogView'

type Tab = 'spi' | 'traffic' | 'ann'

/** The data services of the multiplex in one view: SPI (logos, programme
 *  information), where the multiplex has TPEG the traffic messages, and the
 *  log of announcements the receiver saw. */
export default function DataView() {
  const t = useT()
  // (a TPEG service on the multiplex: UA 0x004)
  const hasTraffic = useStore((s) => !!s.ensemble.services?.some((x) => x.components.some((c) => c.userApps.some((u) => u.type === 0x004))))
  const count = useStore((s) => Object.keys(s.tpeg).length)
  const annOn = useStore((s) => s.annLog.some((e) => e.end == null))
  const annCount = useStore((s) => s.annLog.length)
  const [tab, setTabState] = useState<Tab>(() => {
    try {
      const v = localStorage.getItem('magicdab.dataTab')
      return v === 'traffic' || v === 'ann' ? v : 'spi'
    } catch {
      return 'spi'
    }
  })
  const setTab = (v: Tab) => {
    setTabState(v)
    try {
      localStorage.setItem('magicdab.dataTab', v)
    } catch {
      // (not kept)
    }
  }
  // (the traffic tab is always there: greyed out where the multiplex has no TPEG)
  const shown: Tab = tab
  return (
    <div className="data-view">
      <div className="tabs data-tabs">
        <button className={'tab' + (shown === 'spi' ? ' active' : '')} onClick={() => setTab('spi')}>
          SPI
        </button>
        <button
          className={'tab' + (shown === 'traffic' ? ' active' : '') + (hasTraffic ? '' : ' off')}
          onClick={() => setTab('traffic')}
          title={hasTraffic ? undefined : t('traffic_no_tpeg')}
        >
          {t('nav_traffic')}
          {hasTraffic && count > 0 ? ` (${count})` : ''}
        </button>
        <button
          className={'tab' + (shown === 'ann' ? ' active' : '') + (annCount ? '' : ' off')}
          onClick={() => setTab('ann')}
          title={annCount ? undefined : t('ann_log_empty')}
        >
          {t('announcements')}
          {annCount > 0 ? ` (${annCount})` : ''}
          {annOn && <span className="tab-live" title={t('ann_log_on_air')} />}
        </button>
      </div>
      <div className="data-body">
        {shown === 'spi' ? (
          <SpiView />
        ) : shown === 'ann' ? (
          <AnnLogView />
        ) : hasTraffic ? (
          <TrafficView />
        ) : (
          <div className="data-empty hint">{t('traffic_no_tpeg')}</div>
        )}
      </div>
    </div>
  )
}
