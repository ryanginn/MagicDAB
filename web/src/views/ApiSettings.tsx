import { useEffect, useState } from 'react'
import { useStore } from '../store'
import { useT } from '../i18n'
import { send } from '../ws'
import { Card, Row, Toggle, useField } from '../components/SettingsKit'
import type { ApiToken } from '../types'

const when = (unix: number) => new Date(unix * 1000).toLocaleString([], { dateStyle: 'short', timeStyle: 'short' })

const SCOPES: ApiToken['scope'][] = ['read', 'tune', 'admin']

/** Settings > API: the tokens of the REST API (crates/server/src/api.rs) and its description in Swagger UI. */
export default function ApiSettings() {
  const t = useT()
  const s = useStore((st) => st.settings?.settings)
  const [publicRead, setPublicRead] = useField('apiPublicRead', s?.apiPublicRead ?? false)
  const tokens = useStore((st) => st.apiTokens)
  const created = useStore((st) => st.apiCreated)
  const [name, setName] = useState('')
  const [scope, setScope] = useState<ApiToken['scope']>('read')
  const [copied, setCopied] = useState(false)
  // (the list comes from the server when the tab opens; the secret of a new
  // token only once, it is gone when the tab is left)
  useEffect(() => {
    send({ type: 'apiTokens' })
    return () => useStore.getState().set({ apiCreated: null })
  }, [])
  const base = location.pathname.replace(/[^/]*$/, '')
  const make = () => {
    if (!name.trim()) return
    setCopied(false)
    send({ type: 'apiTokenCreate', name: name.trim(), scope })
    setName('')
  }
  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text)
      setCopied(true)
    } catch {
      /* not over http: the text is selectable */
    }
  }
  const scopeLabel = (s: ApiToken['scope']) => t(`api_scope_${s}`)
  return (
    <>
      <Card title={t('api_card')} note={t('api_note')}>
        <Row label={t('api_docs')} hint={t('api_docs_hint')}>
          <a className="btn" href={`${base}api-docs.html`} target="_blank" rel="noreferrer">
            Swagger UI
          </a>
        </Row>
        <Row label={t('api_address')}>
          <span className="mono">{`${location.origin}${base}api/v1/`}</span>
        </Row>
        <Row label={t('api_public_read')} hint={t('api_public_read_hint')}>
          <Toggle checked={publicRead} onChange={setPublicRead} />
        </Row>
      </Card>
      <Card title={t('api_tokens')}>
        {created && (
          <div className="api-secret">
            <div>{t('api_secret_once')}</div>
            <div className="set-inline">
              <input type="text" className="mono" readOnly value={created.secret} onFocus={(e) => e.target.select()} />
              <button className="btn primary" onClick={() => copy(created.secret)}>
                {copied ? t('api_copied') : t('api_copy')}
              </button>
            </div>
          </div>
        )}
        <Row label={t('api_new')} hint={t('api_scope_hint')}>
          <div className="set-inline">
            <input type="text" placeholder={t('api_name_placeholder')} maxLength={60} value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && make()} />
            <select value={scope} onChange={(e) => setScope(e.target.value as ApiToken['scope'])}>
              {SCOPES.map((s) => (
                <option key={s} value={s}>
                  {scopeLabel(s)}
                </option>
              ))}
            </select>
            <button className="btn primary" disabled={!name.trim()} onClick={make}>
              {t('api_create')}
            </button>
          </div>
        </Row>
        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>{t('api_name')}</th>
                <th>{t('api_scope')}</th>
                <th>{t('api_created')}</th>
                <th>{t('api_last_used')}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {(tokens ?? []).map((k) => (
                <tr key={k.id} className={created?.id === k.id ? 'selected' : ''}>
                  <td>{k.name}</td>
                  <td className="nowrap">{scopeLabel(k.scope)}</td>
                  <td className="nowrap">{when(k.created)}</td>
                  <td className="nowrap" title={k.lastAddress ?? ''}>
                    {k.lastUsed ? `${when(k.lastUsed)}${k.lastAddress ? `, ${k.lastAddress}` : ''}` : t('api_never')}
                  </td>
                  <td>
                    <button className="btn" onClick={() => confirm(t('api_delete_ask').replace('{name}', k.name)) && send({ type: 'apiTokenDelete', id: k.id })}>
                      {t('api_delete')}
                    </button>
                  </td>
                </tr>
              ))}
              {tokens && !tokens.length && (
                <tr>
                  <td colSpan={5} className="hint">
                    {t('api_none')}
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </Card>
    </>
  )
}
