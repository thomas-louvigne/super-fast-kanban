import de from './lang/de.js'
import es from './lang/es.js'
import fr from './lang/fr.js'
import pt from './lang/pt.js'
import zh from './lang/zh.js'

// English is the source language; its text is the key of each translation.
export const LANGUAGES = { de, es, fr, pt, zh }

/** The first language of the browser that the interface speaks, or English. */
export const pickLanguage = wanted =>
  wanted.map(tag => tag.split('-')[0].toLowerCase()).find(code => code === 'en' || code in LANGUAGES) ?? 'en'

const language = pickLanguage(globalThis.navigator?.languages ?? [])

export const t = (text, value) => {
  const found = LANGUAGES[language]?.[text] ?? text
  // A function, because `$` is special in a replacement string.
  return value === undefined ? found : found.replace('{}', () => value)
}

/** Translates the static page, before anything is drawn in it. */
export function translatePage() {
  if (language === 'en') return
  document.documentElement.lang = { pt: 'pt-BR', zh: 'zh-CN' }[language] ?? language
  for (const node of document.querySelectorAll('body *')) {
    for (const name of ['aria-label', 'placeholder']) {
      if (node.hasAttribute(name)) node.setAttribute(name, t(node.getAttribute(name)))
    }
    if (!node.children.length && node.textContent) node.textContent = t(node.textContent)
  }
}
