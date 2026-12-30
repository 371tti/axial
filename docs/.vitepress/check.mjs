import { globSync, readFileSync, statSync } from 'node:fs'
import { posix as path } from 'node:path'
import GithubSlugger from 'github-slugger'
import { createMarkdownRenderer } from 'vitepress'
import config from './config.mjs'

const read = file => readFileSync(file, 'utf8')
const { base } = config
const dist = '.vitepress/dist/'
const errors = new Set()
const anchors = new Map()
const links = []

function check(from, file, hash, kind) {
  const info = statSync(file, { throwIfNoEntry: false })
  if (!info) errors.add(`${from}: missing target ${file}`)
  else if (kind && info.isDirectory() !== (kind === 'tree'))
    errors.add(`${from}: wrong GitHub link type (${kind}) for ${file}`)
  else if (hash && !anchors.get(file)?.has(hash))
    errors.add(`${from}: missing anchor ${file}#${hash}`)
}

// Parse before publication rewrites so source paths and GitHub IDs are checked independently.
const md = await createMarkdownRenderer('.', { highlight: code => code, anchor: { permalink: false } })
const pages = ['README.md', ...globSync('{jp,en}/**/*.md')]
for (const file of pages) {
  const slugger = new GithubSlugger()
  const ids = new Set()
  anchors.set(file, ids)
  const tokens = md.parse(read(file), { path: file, relativePath: file })
  for (const [i, block] of tokens.entries()) {
    if (block.type === 'heading_open') {
      const text = tokens[i + 1].children.map(t => t.content).join('')
      ids.add(slugger.slug(text))
    }
    for (const token of block.children ?? []) {
      if (token.type === 'html_inline') {
        for (const [, id] of token.content.matchAll(/\sid="([^"]+)"/g)) ids.add(id)
      }
      const href = token.attrGet(token.type === 'image' ? 'src' : 'href')
      if (!href || /^(?:\w+:|\/\/)/.test(href)) continue
      const [dest, hash] = href.split('#').map(decodeURIComponent)
      const target = dest ? path.join(path.dirname(file), dest) : file
      links.push([file, target, hash])
    }
  }
  if (file !== 'README.md') {
    const other = (file.startsWith('jp/') ? 'en' : 'jp') + file.slice(2)
    if (!pages.includes(other)) errors.add(`${file}: missing translation ${other}`)
  }
}
for (const link of links) check(...link)

const ui = '../crates/axial-ui/src/pages.rs'
const guide = read(ui).match(/fn guide\(.*?\n}/s)[0]
const pairs = [...guide.matchAll(/\("([^"]+)",\s*"([^"]+)"\)/g)]
if (!pairs.length || pairs.length !== guide.match(/=>(?!\s*unreachable!)/g).length)
  errors.add(`${ui}: cannot identify all guide anchors`)
for (const [, jp, en] of pairs) {
  check(ui, 'jp/guide/settings.md', jp)
  check(ui, 'en/guide/settings.md', en)
}

const html = new Map()
for (const file of globSync(dist + '**/*.html')) {
  const text = read(file)
  html.set(file, text)
  anchors.set(file, new Set([...text.matchAll(/\sid="([^"]+)"/g)].map(m => m[1])))
}
for (const page of pages) check(page, dist + config.rewrites(page).replace(/\.md$/, '.html'))

const site = new URL('https://371tti.github.io' + base)
for (const [file, text] of html) {
  const current = new URL(file.slice(dist.length).replace(/index\.html$/, ''), site)
  const route = current.pathname.slice(base.length)
  if (route.startsWith('jp/') || route.startsWith('en/')) {
    const other = base + (route.startsWith('jp/') ? 'en' : 'jp') + route.slice(2)
    if (!text.split('<main', 1)[0].includes(`href="${other}"`))
      errors.add(`${file}: missing language menu link to ${other}`)
  }
  if (/\shref="[^"]+\.mp4"/.test(text)) errors.add(`${file}: video link must be in its own paragraph`)
  for (const [, href] of text.matchAll(/\s(?:href|src|poster)="([^"]+)"/g)) {
    const url = new URL(href, current)
    const hash = decodeURIComponent(url.hash.slice(1))
    const repo = url.href.match(/^https:\/\/github\.com\/371tti\/axial\/(blob|tree)\/master\/([^?#]+)/)
    if (repo) check(file, '../' + decodeURIComponent(repo[2]), hash, repo[1])
    if (url.origin !== site.origin) continue
    if (!url.pathname.startsWith(base)) errors.add(`${file}: outside ${base}: ${href}`)
    else {
      const target = decodeURIComponent(url.pathname.slice(base.length))
      check(file, dist + target + (url.pathname.endsWith('/') ? 'index.html' : ''), hash)
    }
  }
}
for (const error of errors) console.error(error)
if (errors.size) process.exitCode = 1
else console.log(`Checked ${pages.length} Markdown pages, ${pairs.length} guide pairs and ${html.size} HTML pages.`)
