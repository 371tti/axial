import DefaultTheme from 'vitepress/theme'
import { onContentUpdated } from 'vitepress'
import './style.css'

export default {
  extends: DefaultTheme,
  setup() {
    onContentUpdated(() => {
      const link = document.querySelector('main a[href$=".mp4"]:has(img)')
      if (!link || link.nextElementSibling?.tagName === 'VIDEO') return
      const clip = document.createElement('video')
      clip.src = link.href
      clip.controls = clip.loop = clip.muted = clip.playsInline = true
      clip.autoplay = !matchMedia('(prefers-reduced-motion: reduce)').matches
      clip.setAttribute('aria-label', document.querySelector('main h1').textContent)
      link.after(clip)
    })
  }
}
