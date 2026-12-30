import DefaultTheme from 'vitepress/theme'
import { onContentUpdated, useData } from 'vitepress'
import './style.css'

export default {
  extends: DefaultTheme,
  setup() {
    const { page, lang } = useData()
    let active

    function toggle(event) {
      if (event.button || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return
      event.preventDefault()
      const link = event.currentTarget
      const same = active?.link === link
      active?.close()
      if (same) return

      const player = document.createElement('span')
      const row = link.closest('tr')
      const container = row ? document.createElement('tr') : player
      const video = document.createElement('video')
      const button = document.createElement('button')
      function close() {
        video.pause()
        container.remove()
        link.setAttribute('aria-expanded', 'false')
        active = null
      }

      player.className = 'operation-player'
      video.controls = video.muted = video.playsInline = true
      video.tabIndex = 0
      video.src = link.href
      video.setAttribute('aria-label', link.textContent)
      button.type = 'button'
      button.textContent = lang.value === 'ja' ? '閉じる' : 'Close'
      button.onclick = () => {
        close()
        link.focus()
      }
      player.onkeydown = e => {
        if (e.key === 'Escape' && !document.fullscreenElement) button.click()
      }

      active = { link, close }
      link.setAttribute('aria-expanded', 'true')
      player.append(video, button)
      if (row) {
        const cell = container.insertCell()
        cell.colSpan = row.cells.length
        cell.append(player)
        row.after(container)
      } else {
        link.parentElement.append(player)
      }
      video.focus({ preventScroll: true })
      player.scrollIntoView({ block: 'nearest', behavior: 'instant' })
      if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
        video.play().catch(error => {
          if (error.name !== 'AbortError' && error.name !== 'NotAllowedError') console.error(error)
        })
      }
    }

    onContentUpdated(() => {
      if (active && !active.link.isConnected) active.close()
      if (!page.value.relativePath.includes('/controls/')) return
      for (const link of document.querySelectorAll('main .vp-doc a[href$=".mp4"]')) {
        link.setAttribute('aria-expanded', String(active?.link === link))
        link.onclick = toggle
      }
    })
  }
}
