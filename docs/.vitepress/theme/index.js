import DefaultTheme from 'vitepress/theme'
import { onContentUpdated, useData } from 'vitepress'
import './style.css'

export default {
  extends: DefaultTheme,
  setup() {
    const { lang } = useData()
    onContentUpdated(() => {
      const videos = document.querySelectorAll('.video-row video')
      for (const video of videos) {
        if (video.onplay) continue
        // Native controls work without JS, but tapping a preload="none" poster may do nothing.
        const play = document.createElement('button')
        const action = lang.value === 'ja' ? '再生' : 'Play'
        play.type = 'button'
        play.setAttribute('aria-label', action + ' ' + video.getAttribute('aria-label'))
        play.onclick = () => {
          video.focus({ preventScroll: true })
          video.play().catch(error => {
            if (error.name !== 'AbortError') console.error(error)
          })
        }
        video.after(play)
        video.onplay = () => {
          play.hidden = true
          for (const other of videos) if (other !== video && !other.paused) other.pause()
        }
        video.onended = () => { play.hidden = false }
      }
    })
  }
}
