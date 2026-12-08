import { afterEach, describe, expect, it, vi } from 'vitest'
import { initializeLanguage, languagePreference, locale, message, number, percent, resolveLocale, setLanguage, t, userError } from './i18n'

afterEach(() => { setLanguage('system'); localStorage.clear(); vi.restoreAllMocks() })

describe('language selection', () => {
  it.each([
    [['zh-TW'], 'zh-Hant'], [['zh-HK'], 'zh-Hant'], [['zh-CN'], 'zh-Hans'],
    [['zh-Hant-CN'], 'zh-Hant'], [['ja-JP'], 'ja'], [['ko-KR'], 'ko'],
    [['es-MX'], 'es'], [['pt-PT'], 'pt-BR'], [['bad_tag', 'fr', 'ja'], 'ja'], [['fr'], 'en'],
  ])('resolves %j to %s', (tags, expected) => { expect(resolveLocale(tags)).toBe(expected) })

  it('persists explicit selection and ignores unknown preferences', () => {
    setLanguage('es')
    expect(localStorage.getItem('sonimesh.language')).toBe('es')
    expect(document.documentElement.lang).toBe('es')
    setLanguage('constructor')
    expect(locale.value).toBe('es')
  })

  it('follows languagechange only in system mode', () => {
    const stop = initializeLanguage()
    vi.spyOn(navigator, 'languages', 'get').mockReturnValue(['zh-TW'])
    window.dispatchEvent(new Event('languagechange'))
    expect(locale.value).toBe('zh-Hant')
    expect(document.documentElement.lang).toBe('zh-Hant')
    setLanguage('ja')
    vi.spyOn(navigator, 'languages', 'get').mockReturnValue(['ko'])
    window.dispatchEvent(new Event('languagechange'))
    expect(locale.value).toBe('ja')
    expect(languagePreference.value).toBe('ja')
    stop()
  })

  it('remains usable when preference storage is blocked', () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('blocked') })
    expect(() => setLanguage('pt-BR')).not.toThrow()
    expect(locale.value).toBe('pt-BR')
  })
})

describe('localized presentation', () => {
  it.each(['zh-Hans', 'zh-Hant', 'ja', 'ko', 'es', 'pt-BR'])('renders %s and preserves external data', tag => {
    setLanguage(tag)
    expect(t('Language')).not.toBe('Language')
    for (const name of ['constructor', 'toString', '__proto__', 'USB <audio> {device}']) {
      expect(t(name)).toBe(name)
      expect(t('{device} (default)', { device: name })).toContain(name)
    }
    expect(t('Running listener UDP port: {p0}', { p0: '39094' })).toContain('39094')
  })

  it('formats numbers and percentages with the selected language', () => {
    setLanguage('pt-BR')
    expect(number(1234.5)).toBe('1.234,5')
    expect(percent(60)).toBe(new Intl.NumberFormat('pt-BR', { style: 'percent' }).format(0.6))
  })

  it('translates stored feedback again after a language switch', () => {
    const feedback = message('System playback connection opened for {device}.', { device: 'My Phone' })
    setLanguage('ja')
    const japanese = t(feedback)
    setLanguage('es')
    expect(t(feedback)).not.toBe(japanese)
    expect(t(feedback)).toContain('My Phone')
    expect(feedback).toEqual({ key: 'System playback connection opened for {device}.', values: { device: 'My Phone' } })
  })

  it('shows translated recovery guidance for unknown native failures', () => {
    setLanguage('zh-Hans')
    expect(userError('Error: native output unavailable')).not.toContain('Error:')
    expect(userError('Error: native output unavailable')).toBe(t('The action could not be completed. Check the connection and audio output, then try again.'))
  })

  it('retranslates a missing device label without translating real device names', () => {
    const fallback = message('System playback connection opened for {device}.', { device: message('selected source') })
    const namedDevice = message('System playback connection opened for {device}.', { device: 'selected source' })
    for (const tag of ['ja', 'es']) {
      setLanguage(tag)
      expect(t(fallback)).toContain(t('selected source'))
      expect(t(fallback)).not.toContain('selected source')
      expect(t(namedDevice)).toContain('selected source')
    }
  })
})
