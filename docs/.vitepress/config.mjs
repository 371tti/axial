import { readdirSync, readFileSync } from 'node:fs'
import { posix as path } from 'node:path'
import { defineConfig } from 'vitepress'
import { slug } from 'github-slugger'

const base = '/axial/'
const source = 'https://github.com/371tti/axial'
const chapters = [
  ['getting-started', 'はじめに', 'Getting started'],
  ['concepts', '基本概念', 'Concepts'],
  ['controls', '操作', 'Controls'],
  ['configuration', '設定', 'Configuration'],
  ['integrations', '連携', 'Integrations'],
  ['reference', '早見表', 'Reference'],
  ['api', '外部 API', 'API'],
  ['troubleshooting', '困ったとき', 'Troubleshooting'],
  ['development', '開発', 'Development'],
]

// Derive the sidebar from the same H1s readers see on GitHub.
function sidebar(lang) {
  const index = readFileSync(lang + '/index.md', 'utf8')
  return chapters.map(([section, jp, en]) => {
    const dir = lang + '/' + section
    const items = readdirSync(dir).filter(file => file.endsWith('.md')).map(file => {
      const title = readFileSync(dir + '/' + file, 'utf8').split('\n')[0].slice(2)
      return { text: title, link: '/' + dir + '/' + file.slice(0, -3) + '/' }
    })
    items.sort((a, b) => index.indexOf(a.link.slice(4, -1) + '.md') - index.indexOf(b.link.slice(4, -1) + '.md'))
    return { text: lang === 'jp' ? jp : en, collapsed: true, items }
  })
}

function route(file) {
  if (file === 'README.md') return 'index.md'
  return file.endsWith('/index.md') ? file : file.replace(/\.md$/, '/index.md')
}

// Keep column labels beside values when wide tables stack on narrow screens.
function tableLabels(md) {
  md.core.ruler.after('inline', 'axial-tables', ({ tokens }) => {
    let labels, column
    for (const [i, token] of tokens.entries()) {
      if (token.type === 'table_open') labels = []
      if (token.type === 'th_open') labels.push(tokens[i + 1].content)
      // Preserve interactive headers as visible links.
      if (token.type === 'thead_close' && labels.some(label => label.includes(']('))) labels = []
      if (token.type === 'tr_open') column = 0
      if (token.type === 'td_open' && labels.length > 2) token.attrSet('data-label', labels[column++])
    }
  })
}

// A paragraph of video links remains usable in GitHub's Markdown viewer.
function videoRows(md) {
  md.core.ruler.after('axial-paths', 'axial-videos', ({ tokens }) => {
    for (const [i, block] of tokens.entries()) {
      if (block.type !== 'inline' || tokens[i - 1]?.type !== 'paragraph_open') continue
      if (!block.children[0]?.attrGet('href')?.endsWith('.mp4')) continue

      const clips = []
      const parts = block.children.filter(t => t.type !== 'softbreak' && !(t.type === 'text' && !t.content.trim()))
      for (let j = 0; j < parts.length; j += 3) {
        const name = parts[j].attrGet('href')?.match(/^\/([\w-]+)\.mp4$/)?.[1]
        if (!name || parts[j + 1]?.type !== 'text' || parts[j + 2]?.type !== 'link_close')
          throw new Error('Expected only labeled video links in: ' + block.content)
        const label = md.utils.escapeHtml(parts[j + 1].content)
        clips.push(`<figure><figcaption>${label}</figcaption>` +
          `<video controls muted playsinline preload="none" aria-label="${label}" ` +
          `poster="/posters/${name}.webp" src="/${name}.mp4"></video></figure>`)
      }
      tokens[i - 1].hidden = tokens[i + 1].hidden = true
      block.type = 'html_block'
      block.content = `<div class="video-row">${clips.join('')}</div>`
    }
  })
}

// Resolve each source link before VitePress adds the extra directory for its clean URL.
function links(md) {
  tableLabels(md)
  md.core.ruler.after('inline', 'axial-paths', ({ tokens, env }) => {
    const file = env.relativePath || path.relative(process.cwd(), env.path)
    const from = file.replace(/^(\w+\/[^/]+\/[^/]+)\/index\.md$/, '$1.md')
    for (const block of tokens) {
      for (const token of block.children ?? []) {
        const key = token.type === 'image' ? 'src' : 'href'
        const href = token.attrGet(key)
        if (!href || /^(?:#|\/|\w+:)/.test(href)) continue
        const [file, hash] = href.split('#')
        const dest = path.join(path.dirname(from), file)
        const suffix = hash ? '#' + hash : ''
        if (dest.startsWith('../')) {
          token.attrSet(key, source + (dest.endsWith('/') ? '/tree/master/' : '/blob/master/') + dest.slice(3) + suffix)
        } else if (dest.startsWith('assets/')) {
          token.attrSet(key, '/' + dest.slice(7))
        } else {
          token.attrSet(key, '/' + route(dest).replace(/index\.md$/, '') + suffix)
        }
      }
    }
  })
  videoRows(md)
}

export default defineConfig({
  title: 'Axial',
  lang: 'ja',
  head: [['link', { rel: 'icon', type: 'image/svg+xml', href: 'data:image/svg+xml,' + encodeURIComponent(readFileSync('../images/axial.svg', 'utf8')) }]],
  base,
  cleanUrls: true,
  rewrites: route,
  vite: { publicDir: 'assets' },
  markdown: { config: links, languageAlias: { slang: 'hlsl' }, anchor: { slugify: slug } },
  locales: {
    jp: { label: '日本語', lang: 'ja', link: '/jp/', themeConfig: {
      docFooter: { prev: '前へ', next: '次へ' }, returnToTopLabel: '先頭へ',
      sidebar: sidebar('jp'), outlineTitle: 'このページ', sidebarMenuLabel: '目次',
      nav: [{ text: '目次', link: '/jp/' }, { text: 'キー早見表', link: '/jp/reference/keys/' }, { text: '不具合報告', link: '/jp/troubleshooting/report/' }]
    } },
    en: { label: 'English', lang: 'en', link: '/en/', themeConfig: {
      sidebar: sidebar('en'), nav: [{ text: 'Contents', link: '/en/' }, { text: 'Keys', link: '/en/reference/keys/' }, { text: 'Report a bug', link: '/en/troubleshooting/report/' }]
    } }
  },
  themeConfig: {
    i18nRouting: true,
    socialLinks: [{ icon: 'github', link: source }],
    search: { provider: 'local', options: {
      locales: { jp: { translations: {
        button: { buttonText: '検索', buttonAriaLabel: '文書を検索' },
        modal: { noResultsText: '該当するページはありません', resetButtonTitle: 'クリア',
          footer: { selectText: '選択', navigateText: '移動', closeText: '閉じる' } }
      } } },
      _render: (src, env, md) => env.relativePath.endsWith('/guide/settings.md') ? '' : md.render(src, env),
      miniSearch: {
        options: {
          tokenize: (text) => (text.match(/[ぁ-ヿ一-龯々]+|[a-zA-Z0-9_]+/gu) ?? []).flatMap(word =>
            /[ぁ-ヿ一-龯]/u.test(word) && word.length > 1
              ? Array.from({length: word.length - 1}, (_, i) => word.slice(i, i + 2))
              : [word])
        },
        searchOptions: { combineWith: 'AND', prefix: true, fuzzy: false }
      }
    } }
  }
})
