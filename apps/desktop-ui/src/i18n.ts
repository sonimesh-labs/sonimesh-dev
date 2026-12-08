import { computed, ref } from 'vue'
import zhHans from './locales/zh-Hans.json'
import zhHant from './locales/zh-Hant.json'
import ja from './locales/ja.json'
import ko from './locales/ko.json'
import es from './locales/es.json'
import ptBR from './locales/pt-BR.json'

export const languages = {
  en: 'English', 'zh-Hans': '简体中文', 'zh-Hant': '繁體中文',
  ja: '日本語', ko: '한국어', es: 'Español', 'pt-BR': 'Português (Brasil)',
} as const
export type Locale = keyof typeof languages
export type LanguagePreference = Locale | 'system'
type MessageValues = Record<string, Message | number | null | undefined>
export type Message = string | { key: string, values: MessageValues }
export function message(key: string, values: MessageValues = {}): Message {
  return { key, values }
}
const catalogs: Record<Exclude<Locale, 'en'>, Record<string, string>> = { 'zh-Hans': zhHans, 'zh-Hant': zhHant, ja, ko, es, 'pt-BR': ptBR }
const storageKey = 'sonimesh.language'
function validPreference(value: unknown): value is LanguagePreference {
  return value === 'system' || typeof value === 'string' && Object.hasOwn(languages, value)
}
function savedPreference(): LanguagePreference {
  try { const value = localStorage.getItem(storageKey); return validPreference(value) ? value : 'system' } catch { return 'system' }
}
export function resolveLocale(tags: readonly string[]): Locale {
  for (const tag of tags) {
    try {
      const parsed = new Intl.Locale(tag)
      if (parsed.language === 'zh') return parsed.maximize().script === 'Hant' ? 'zh-Hant' : 'zh-Hans'
      if (parsed.language === 'pt') return 'pt-BR'
      if (Object.hasOwn(languages, parsed.language)) return parsed.language as Locale
    } catch { /* Ignore malformed system preferences and try the next language. */ }
  }
  return 'en'
}
export const languagePreference = ref<LanguagePreference>(savedPreference())
const systemLanguages = ref<readonly string[]>(navigator.languages ?? [navigator.language])
export const locale = computed<Locale>(() => languagePreference.value === 'system' ? resolveLocale(systemLanguages.value) : languagePreference.value)
export function setLanguage(value: string) {
  if (!validPreference(value)) return
  languagePreference.value = value
  try { localStorage.setItem(storageKey, value) } catch { /* Selection still works without storage. */ }
  document.documentElement.lang = locale.value
}
export function initializeLanguage() {
  document.documentElement.lang = locale.value
  const changed = () => { systemLanguages.value = navigator.languages; document.documentElement.lang = locale.value }
  window.addEventListener('languagechange', changed)
  return () => window.removeEventListener('languagechange', changed)
}

/** English source messages are keys; protocol values and device names are never rewritten. */
export function t(message: Message | number | null | undefined, values: MessageValues = {}): string {
  if (message == null) return ''
  if (typeof message === 'number') return number(message)
  if (typeof message === 'object') return t(message.key, message.values)
  const catalog = locale.value === 'en' ? null : catalogs[locale.value]
  const translated = catalog && Object.hasOwn(catalog, message) ? catalog[message]! : message
  return translated.replace(/\{(\w+)\}/g, (token, key: string) => {
    if (!Object.hasOwn(values, key)) return token
    const value = values[key]
    if (typeof value === 'object' && value !== null) return t(value)
    return typeof value === 'number' ? number(value) : String(value ?? '')
  })
}
export function number(value: number | bigint, options?: Intl.NumberFormatOptions) {
  return new Intl.NumberFormat(locale.value, options).format(value)
}
export function percent(value: number) { return number(value / 100, { style: 'percent', maximumFractionDigits: 0 }) }

/** The everyday UI gives translated recovery guidance for unknown native failures. */
export function userError(message: string | null | undefined) {
  if (!message) return ''
  if (Object.hasOwn(zhHans, message)) return t(message)
  return t('The action could not be completed. Check the connection and audio output, then try again.')
}
