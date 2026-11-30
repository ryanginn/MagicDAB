import { useState } from 'react'
import { useStore, type GpsStatus } from '../store'
import { useT } from '../i18n'
import { Card, Row, Toggle, useField } from '../components/SettingsKit'
import { LocationMap, parseLocation, fmtLocation } from '../components/SetupWizard'
import { androidApp, toHost } from '../desktop'

interface Gps {
  source: 'off' | 'phone' | 'serial' | 'gpsd'
  device: string
  baud: number
  host: string
}

interface DeadZone {
  enabled: boolean
  lat: number
  lon: number
  radius: number
  mode: 'hide' | 'random'
}

const BAUDS = [4800, 9600, 19200, 38400, 57600, 115200]

/** Settings > Webserver: the receiver's position from a GPS, and the dead zone around a place (crates/server/src/gps.rs). */
export default function GpsSettings() {
  const t = useT()
  const s = useStore((st) => st.settings?.settings)
  const status = useStore((st) => st.gpsStatus ?? (st.settings?.gpsStatus as GpsStatus | undefined))
  const phone = useStore((st) => !!st.settings?.gpsPhone)
  const [gps, setGps] = useField<Gps>('gps', s?.gps ?? { source: 'off', device: '', baud: 9600, host: '127.0.0.1:2947' })
  const [zone, setZone] = useField<DeadZone>('deadZone', s?.deadZone ?? { enabled: false, lat: 0, lon: 0, radius: 2000, mode: 'hide' })
  const [centre, setCentre] = useState(zone.enabled || zone.lat || zone.lon ? fmtLocation(zone.lat, zone.lon) : '')
  const [map, setMap] = useState(false)
  if (!s) return null
  const sources: Gps['source'][] = phone ? ['off', 'phone'] : ['off', 'serial', 'gpsd']
  const pickCentre = (text: string) => {
    setCentre(text)
    const p = parseLocation(text)
    if (p) setZone({ ...zone, lat: p.lat, lon: p.lon })
  }
  const here = s.location ?? status?.fix
  const state = status?.state ?? 'off'
  return (
    <>
      <Card title={t('gps_card')} note={t('gps_note')}>
        <Row label={t('gps_source')}>
          <select
            value={gps.source}
            onChange={(e) => {
              const source = e.target.value as Gps['source']
              // (the app asks Android for the location permission)
              if (source === 'phone' && androidApp) toHost({ type: 'locationPermission' })
              setGps({ ...gps, source })
            }}
          >
            {sources.map((x) => (
              <option key={x} value={x}>
                {t(`gps_source_${x}`)}
              </option>
            ))}
          </select>
        </Row>
        {gps.source === 'serial' && (
          <Row label={t('gps_device')} hint={t('gps_device_hint')}>
            <div className="set-inline">
              <input type="text" value={gps.device} placeholder="/dev/ttyACM0, COM3" onChange={(e) => setGps({ ...gps, device: e.target.value.trim() })} />
              <select value={gps.baud} onChange={(e) => setGps({ ...gps, baud: parseInt(e.target.value) })}>
                {BAUDS.map((b) => (
                  <option key={b} value={b}>
                    {b}
                  </option>
                ))}
              </select>
            </div>
          </Row>
        )}
        {gps.source === 'gpsd' && (
          <Row label={t('gps_host')}>
            <input type="text" value={gps.host} placeholder="127.0.0.1:2947" onChange={(e) => setGps({ ...gps, host: e.target.value.trim() })} />
          </Row>
        )}
        {gps.source !== 'off' && (
          <Row label={t('gps_state')}>
            <span className={'set-value' + (state === 'error' ? ' bad' : '')}>
              {t(`gps_state_${state}`)}
              {/* (the app's problems have words of their own: PhoneLocation.kt) */}
              {status?.message ? `: ${status.message.startsWith('phone_') ? t(`gps_${status.message}`) : status.message}` : ''}
              {status?.fix &&
                ` ${fmtLocation(status.fix.lat, status.fix.lon)}${status.fix.accuracy != null ? ` ±${Math.round(status.fix.accuracy)} m` : ''}`}
            </span>
          </Row>
        )}
      </Card>
      <Card title={t('dz_card')} note={t('dz_note')}>
        <Row label={t('dz_enabled')}>
          <Toggle checked={zone.enabled} onChange={(v) => setZone({ ...zone, enabled: v })} />
        </Row>
        {zone.enabled && (
          <>
            <Row label={t('dz_centre')} hint={t('dz_centre_hint')}>
              <div className="set-inline">
                <input type="text" className={!centre || parseLocation(centre) ? '' : 'invalid'} value={centre} placeholder="52.2297, 21.0122" onChange={(e) => pickCentre(e.target.value)} />
                {here && (
                  <button className="btn" onClick={() => pickCentre(fmtLocation(here.lat, here.lon))}>
                    {t('dz_here')}
                  </button>
                )}
                <button className="btn" onClick={() => setMap(!map)}>
                  {t(map ? 'set_map_hide' : 'set_map_pick')}
                </button>
              </div>
            </Row>
            {map && (
              <div className="set-row wide">
                <LocationMap value={parseLocation(centre)} onPick={(lat, lon) => pickCentre(fmtLocation(lat, lon))} />
              </div>
            )}
            <Row label={t('dz_radius')}>
              <input
                type="number"
                className="num"
                min={100}
                max={100000}
                step={100}
                value={zone.radius}
                onChange={(e) => setZone({ ...zone, radius: Math.max(100, Math.min(100000, parseInt(e.target.value) || 100)) })}
              />
            </Row>
            <Row label={t('dz_mode')} hint={t(`dz_mode_${zone.mode}_hint`)}>
              <select value={zone.mode} onChange={(e) => setZone({ ...zone, mode: e.target.value as DeadZone['mode'] })}>
                <option value="hide">{t('dz_mode_hide')}</option>
                <option value="random">{t('dz_mode_random')}</option>
              </select>
            </Row>
          </>
        )}
      </Card>
    </>
  )
}
