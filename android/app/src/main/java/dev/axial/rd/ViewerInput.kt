package dev.axial.rd

import android.content.Context
import android.graphics.Matrix
import android.graphics.SurfaceTexture
import android.view.HapticFeedbackConstants
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.Surface
import android.view.TextureView
import android.view.ViewConfiguration
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.min

private const val LEFT = 0x110
private const val RIGHT = 0x111

// A modifier shared by the shortcut row and a hardware keyboard stays
// pressed until both have released it.
internal class RemoteInput(private val input: (Int, Double, Double, Double) -> Unit) {
    private val physical = mutableSetOf<Int>()
    private val buttons = mutableSetOf<Int>()
    var latched by mutableStateOf(emptySet<Int>())
        private set

    private fun key(code: Int, down: Boolean) = send(2, code.toDouble(), if (down) 1.0 else 0.0)

    fun send(type: Int, x: Double, y: Double, factor: Double = 1.0) = input(type, x, y, factor)

    fun hardware(event: KeyEvent): Boolean {
        val code = event.scanCode
        if (code !in 1..767 || event.keyCode in localKeys) return false
        val down = when (event.action) {
            KeyEvent.ACTION_DOWN -> true
            KeyEvent.ACTION_UP -> false
            else -> return false
        }
        val changed = if (down) physical.add(code) else physical.remove(code)
        if (changed && code !in latched) key(code, down)
        if (!down && code !in modifiers) clearModifiers()
        return true
    }

    fun toggle(code: Int) {
        val down = code !in latched
        latched = if (down) latched + code else latched - code
        if (code !in physical) key(code, down)
    }

    fun clearModifiers() {
        for (code in latched) if (code !in physical) key(code, false)
        latched = emptySet()
    }

    fun tap(code: Int) {
        if (code !in physical) {
            key(code, true)
            key(code, false)
        }
        clearModifiers()
    }

    fun button(code: Int, down: Boolean) {
        val changed = if (down) buttons.add(code) else buttons.remove(code)
        if (changed) send(1, code.toDouble(), if (down) 1.0 else 0.0)
        if (!down && changed) clearModifiers()
    }

    fun releaseButtons() {
        if (buttons.isEmpty()) return
        for (code in buttons) send(1, code.toDouble(), 0.0)
        buttons.clear()
        clearModifiers()
    }

    fun release() {
        releaseButtons()
        for (code in physical + latched) key(code, false)
        physical.clear()
        latched = emptySet()
    }

    companion object {
        private val modifiers = setOf(29, 42, 54, 56, 97, 100, 125, 126)
        private val localKeys = setOf(
            KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_HOME, KeyEvent.KEYCODE_APP_SWITCH,
            KeyEvent.KEYCODE_POWER, KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN,
            KeyEvent.KEYCODE_VOLUME_MUTE,
        )
    }
}

internal class DesktopView(
    context: Context,
    private val videoWidth: Int,
    private val videoHeight: Int,
    private val remote: RemoteInput?,
    private val onSurface: (Surface?) -> Unit,
    private val onZoom: (Boolean) -> Unit,
) : TextureView(context), TextureView.SurfaceTextureListener {
    private var output: Surface? = null
    private var zoom = 1f
    private var offsetX = 0f
    private var offsetY = 0f
    private var scale = 1f
    // Remember the desired centre in video pixels, even when rotation or
    // an IME animation temporarily makes the whole frame fit on one axis.
    private var panX = 0f
    private var panY = 0f

    var mode = InputMode.TOUCHPAD
        set(value) {
            if (field == value) return
            releaseInput()
            field = value
            if (value != InputMode.TOUCHPAD) fit()
        }

    init {
        isOpaque = false
        surfaceTextureListener = this
    }

    override fun onSurfaceTextureAvailable(texture: SurfaceTexture, w: Int, h: Int) {
        texture.setDefaultBufferSize(videoWidth, videoHeight)
        fit()
        output = Surface(texture)
        onSurface(output)
    }

    override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, w: Int, h: Int) {
        texture.setDefaultBufferSize(videoWidth, videoHeight)
        endGesture()
        transform()
    }

    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) = Unit

    override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
        releaseInput()
        onSurface(null)
        output?.release()
        output = null
        return true
    }

    fun home() {
        endGesture()
        remote?.send(11, 0.0, 0.0)
    }

    fun fit() {
        endGesture()
        zoom = 1f
        panX = 0f
        panY = 0f
        transform()
    }

    // Keep the full view available as a trackpad, including the letterbox.
    private fun transform() {
        if (width == 0 || height == 0) return
        scale = zoom * min(width.toFloat() / videoWidth, height.toFloat() / videoHeight)
        val w = scale * videoWidth
        val h = scale * videoHeight
        val limitX = ((w - width) / 2).coerceAtLeast(0f)
        val limitY = ((h - height) / 2).coerceAtLeast(0f)
        offsetX = (panX * scale).coerceIn(-limitX, limitX)
        offsetY = (panY * scale).coerceIn(-limitY, limitY)
        setTransform(Matrix().apply {
            setScale(w / width, h / height)
            postTranslate((width - w) / 2 + offsetX, (height - h) / 2 + offsetY)
        })
        onZoom(zoom > 1f)
    }

    private enum class Gesture {
        TAP, MOVE, DRAG, TWO_TAP, TWO, SCROLL, ZOOM, MOUSE,
        VIEWPORT, PAUSED, WINDOW, RESIZE, DONE,
    }
    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private val step = 24 * resources.displayMetrics.density
    private var gesture = Gesture.DONE
    private var x = 0f
    private var y = 0f
    private var span = 0f
    private var adjusting = false
    private var lastMotion = 0L
    private var wheelX = 0f
    private var wheelY = 0f
    private val hold = Runnable {
        gesture = Gesture.DRAG
        remote?.button(LEFT, true)
        performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
    }

    private fun endGesture() {
        removeCallbacks(hold)
        when (gesture) {
            Gesture.DRAG -> remote?.button(LEFT, false)
            Gesture.MOUSE -> remote?.releaseButtons()
            Gesture.VIEWPORT, Gesture.WINDOW, Gesture.RESIZE -> remote?.send(14, 0.0, 0.0)
            else -> Unit
        }
        gesture = Gesture.DONE
        adjusting = false
    }

    private fun releaseInput() {
        endGesture()
        remote?.release()
    }

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        super.onWindowFocusChanged(hasWindowFocus)
        if (!hasWindowFocus) releaseInput()
    }

    override fun onDetachedFromWindow() {
        releaseInput()
        super.onDetachedFromWindow()
    }

    private fun move(dx: Float, dy: Float) {
        remote?.send(0, (dx / scale).toDouble(), (dy / scale).toDouble())
    }

    private fun scroll(dx: Float, dy: Float) {
        wheelX += dx
        wheelY += dy
        val sx = wheelX.toInt().coerceIn(-1000, 1000)
        val sy = wheelY.toInt().coerceIn(-1000, 1000)
        if (sx != 0 || sy != 0) remote?.send(3, sx.toDouble(), sy.toDouble())
        wheelX -= sx
        wheelY -= sy
    }

    override fun onGenericMotionEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_SCROLL && remote != null) {
            val vertical = event.getAxisValue(MotionEvent.AXIS_VSCROLL)
            when (mode) {
                InputMode.TOUCHPAD -> scroll(event.getAxisValue(MotionEvent.AXIS_HSCROLL), -vertical)
                InputMode.VIEWPORT -> if (vertical != 0f && gesture == Gesture.DONE) {
                    beginViewport(remote, event.x, event.y)
                    remote.send(12, 0.0, 0.0, Math.pow(1.2, vertical.toDouble()))
                    endGesture()
                }
                InputMode.WINDOW -> Unit
            }
            return true
        }
        return super.onGenericMotionEvent(event)
    }

    override fun onHoverEvent(event: MotionEvent): Boolean {
        if (!event.isFromSource(InputDevice.SOURCE_MOUSE) || remote == null) return super.onHoverEvent(event)
        if (mode != InputMode.TOUCHPAD || gesture != Gesture.DONE) return true
        if (event.actionMasked == MotionEvent.ACTION_HOVER_MOVE) move(event.x - x, event.y - y)
        x = event.x
        y = event.y
        return true
    }

    override fun performClick(): Boolean {
        if (remote == null || mode != InputMode.TOUCHPAD) return false
        super.performClick()
        remote.button(LEFT, true)
        remote.button(LEFT, false)
        return true
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        // After cancellation (including a mode or size change) only a new
        // down may start another gesture. A remaining finger is not a click.
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> endGesture()
            MotionEvent.ACTION_CANCEL -> {
                endGesture()
                return true
            }
            else -> if (gesture == Gesture.DONE) return true
        }
        if (mode != InputMode.TOUCHPAD && remote != null) {
            directTouch(event, remote)
            return true
        }
        if (event.isFromSource(InputDevice.SOURCE_MOUSE)) {
            if (remote == null) return false
            if (event.actionMasked == MotionEvent.ACTION_UP) {
                endGesture()
                return true
            }
            gesture = Gesture.MOUSE
            if (event.actionMasked == MotionEvent.ACTION_MOVE) move(event.x - x, event.y - y)
            x = event.x
            y = event.y
            for (bit in 0..4) remote.button(LEFT + bit, event.buttonState and (1 shl bit) != 0)
            return true
        }
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                x = event.x
                y = event.y
                gesture = Gesture.TAP
                lastMotion = event.eventTime
                if (remote != null) postDelayed(hold, ViewConfiguration.getLongPressTimeout().toLong())
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                val tap = gesture == Gesture.TAP
                endGesture()
                if (event.pointerCount == 2) {
                    gesture = if (tap) Gesture.TWO_TAP else Gesture.TWO
                    x = (event.x + event.getX(1)) / 2
                    y = (event.y + event.getY(1)) / 2
                    span = hypot(event.x - event.getX(1), event.y - event.getY(1))
                    wheelX = 0f
                    wheelY = 0f
                }
            }
            MotionEvent.ACTION_MOVE -> {
                if (event.pointerCount == 2) {
                    twoFingers(event)
                } else {
                    val dx = event.x - x
                    val dy = event.y - y
                    val distance = hypot(dx, dy)
                    val elapsed = (event.eventTime - lastMotion).coerceAtLeast(1)
                    lastMotion = event.eventTime
                    // Discard the tap tolerance itself. At 4K a jump by that
                    // distance can skip an entire target on a phone.
                    val travel = if (gesture == Gesture.TAP) {
                        if (distance <= slop) return true
                        removeCallbacks(hold)
                        gesture = Gesture.MOVE
                        distance - slop
                    } else distance
                    if (travel > 0) {
                        val speed = travel / resources.displayMetrics.density / elapsed
                        val gain = (.22f + speed * 2).coerceAtMost(1.6f) * travel / distance
                        move(dx * gain, dy * gain)
                    }
                    x = event.x
                    y = event.y
                }
            }
            MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_UP -> {
                if (gesture == Gesture.TAP && hypot(event.x - x, event.y - y) <= slop) performClick()
                if (gesture == Gesture.TWO_TAP) twoFingers(event)
                if (gesture == Gesture.TWO_TAP) {
                    remote?.button(RIGHT, true)
                    remote?.button(RIGHT, false)
                }
                endGesture()
            }
        }
        return true
    }

    // Invert exactly the same letterbox and scale used by the video matrix.
    // Clamp only the anchor, never the drag distance through a margin.
    private fun videoX(px: Float) = ((px - (width - videoWidth * scale) / 2 - offsetX) / scale).toDouble()
    private fun videoY(py: Float) = ((py - (height - videoHeight * scale) / 2 - offsetY) / scale).toDouble()

    private fun beginViewport(remote: RemoteInput, cx: Float, cy: Float, distance: Float = 0f) {
        gesture = Gesture.VIEWPORT
        x = cx
        y = cy
        span = distance
        remote.send(9, videoX(cx).coerceIn(0.0, videoWidth - 1.0), videoY(cy).coerceIn(0.0, videoHeight - 1.0))
    }

    // POINTER_UP still includes the lifted finger. Rebase on the remaining
    // contacts so changing between pan and pinch never moves the scene.
    private fun rebaseViewport(event: MotionEvent, remote: RemoteInput) {
        endGesture()
        val lifted = if (event.actionMasked == MotionEvent.ACTION_POINTER_UP) event.actionIndex else -1
        val count = if (lifted < 0) event.pointerCount else event.pointerCount - 1
        val a = if (lifted == 0) 1 else 0
        when (count) {
            1 -> beginViewport(remote, event.getX(a), event.getY(a))
            2 -> {
                val b = if (lifted == 0 || lifted == 1) 2 else 1
                val ax = event.getX(a)
                val ay = event.getY(a)
                val bx = event.getX(b)
                val by = event.getY(b)
                beginViewport(remote, (ax + bx) / 2, (ay + by) / 2, hypot(ax - bx, ay - by))
            }
            else -> gesture = Gesture.PAUSED
        }
    }

    private fun directTouch(event: MotionEvent, remote: RemoteInput) {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (mode == InputMode.VIEWPORT) {
                    beginViewport(remote, event.x, event.y)
                } else {
                    val atX = videoX(event.x)
                    val atY = videoY(event.y)
                    if (atX < 0 || atY < 0 || atX >= videoWidth || atY >= videoHeight) return
                    gesture = Gesture.WINDOW
                    x = event.x
                    y = event.y
                    remote.send(10, atX, atY)
                }
            }
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_POINTER_UP -> {
                if (mode == InputMode.VIEWPORT) {
                    rebaseViewport(event, remote)
                } else if (event.actionMasked == MotionEvent.ACTION_POINTER_DOWN && event.pointerCount == 2) {
                    // Preserve the window picked by the first finger. Only
                    // the two independent size baselines change here.
                    gesture = Gesture.RESIZE
                    adjusting = false
                    x = abs(event.x - event.getX(1))
                    y = abs(event.y - event.getY(1))
                } else endGesture()
            }
            MotionEvent.ACTION_MOVE -> {
                if (gesture == Gesture.PAUSED) return
                var dx = event.x
                var dy = event.y
                var factor = 1.0
                if (gesture == Gesture.RESIZE) {
                    dx = abs(dx - event.getX(1))
                    dy = abs(dy - event.getY(1))
                } else if (event.pointerCount == 2) {
                    val bx = event.getX(1)
                    val by = event.getY(1)
                    val next = hypot(dx - bx, dy - by)
                    if (abs(next - span) >= slop) adjusting = true
                    factor = (next.coerceAtLeast(1f) / span.coerceAtLeast(1f)).toDouble()
                    dx = (dx + bx) / 2
                    dy = (dy + by) / 2
                }
                // At a distant camera zoom, even a tiny wobble can cross a grid cell.
                if (!adjusting && hypot(dx - x, dy - y) < slop) return
                adjusting = true
                val kind = if (gesture == Gesture.RESIZE) 13 else 12
                remote.send(kind, ((dx - x) / scale).toDouble(), ((dy - y) / scale).toDouble(), factor)
            }
            MotionEvent.ACTION_UP -> endGesture()
        }
    }

    private fun twoFingers(event: MotionEvent) {
        val nextX = (event.x + event.getX(1)) / 2
        val nextY = (event.y + event.getY(1)) / 2
        val nextSpan = hypot(event.x - event.getX(1), event.y - event.getY(1))
        if (gesture == Gesture.TWO || gesture == Gesture.TWO_TAP) {
            val pinch = abs(nextSpan - span) >= slop
            if (!pinch && hypot(nextX - x, nextY - y) < slop) return
            gesture = if (pinch || zoom > 1f || remote == null) Gesture.ZOOM else Gesture.SCROLL
        }
        if (gesture == Gesture.SCROLL) {
            scroll((x - nextX) / step, (y - nextY) / step)
        } else {
            val oldZoom = zoom
            zoom = (zoom * nextSpan / span.coerceAtLeast(1f)).coerceIn(1f, 5f)
            val ratio = zoom / oldZoom
            panX = (nextX - width / 2f - (x - width / 2f - offsetX) * ratio) / (scale * ratio)
            panY = (nextY - height / 2f - (y - height / 2f - offsetY) * ratio) / (scale * ratio)
            transform()
            panX = offsetX / scale
            panY = offsetY / scale
        }
        span = nextSpan
        x = nextX
        y = nextY
    }
}
