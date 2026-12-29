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
internal class RemoteInput(val send: (Int, Double, Double) -> Unit) {
    private val physical = mutableSetOf<Int>()
    private val buttons = mutableSetOf<Int>()
    var latched by mutableStateOf(emptySet<Int>())
        private set

    private fun key(code: Int, down: Boolean) = send(2, code.toDouble(), if (down) 1.0 else 0.0)

    fun pan(columns: Int, rows: Int) = send(9, columns.toDouble(), rows.toDouble())
    fun zoom(factor: Double) = send(10, factor, 0.0)
    fun home() = send(11, 0.0, 0.0)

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

    fun release() {
        for (code in buttons) send(1, code.toDouble(), 0.0)
        buttons.clear()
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

    var cameraMode = false
        set(value) {
            if (field == value) return
            releaseInput()
            field = value
            if (value) fit()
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
        fit()
    }

    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) = Unit

    override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
        onSurface(null)
        output?.release()
        output = null
        return true
    }

    fun fit() {
        zoom = 1f
        offsetX = 0f
        offsetY = 0f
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
        offsetX = offsetX.coerceIn(-limitX, limitX)
        offsetY = offsetY.coerceIn(-limitY, limitY)
        setTransform(Matrix().apply {
            setScale(w / width, h / height)
            postTranslate((width - w) / 2 + offsetX, (height - h) / 2 + offsetY)
        })
        onZoom(zoom > 1f)
    }

    private enum class Gesture { TAP, MOVE, DRAG, TWO, SCROLL, ZOOM, DONE }
    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private val step = 24 * resources.displayMetrics.density
    private var gesture = Gesture.DONE
    private var x = 0f
    private var y = 0f
    private var span = 0f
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
        if (gesture == Gesture.DRAG) remote?.button(LEFT, false)
        gesture = Gesture.DONE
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
        remote?.send?.invoke(0, (dx / scale).toDouble(), (dy / scale).toDouble())
    }

    private fun scroll(dx: Float, dy: Float) {
        wheelX += dx
        wheelY += dy
        val sx = wheelX.toInt().coerceIn(-1000, 1000)
        val sy = wheelY.toInt().coerceIn(-1000, 1000)
        if (sx != 0 || sy != 0) remote?.send?.invoke(3, sx.toDouble(), sy.toDouble())
        wheelX -= sx
        wheelY -= sy
    }

    override fun onGenericMotionEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_SCROLL && remote != null) {
            val vertical = event.getAxisValue(MotionEvent.AXIS_VSCROLL)
            if (cameraMode) remote.zoom(Math.pow(1.2, vertical.toDouble()))
            else scroll(event.getAxisValue(MotionEvent.AXIS_HSCROLL), -vertical)
            return true
        }
        return super.onGenericMotionEvent(event)
    }

    override fun onHoverEvent(event: MotionEvent): Boolean {
        if (!event.isFromSource(InputDevice.SOURCE_MOUSE) || remote == null) return super.onHoverEvent(event)
        if (cameraMode) return true
        if (event.actionMasked == MotionEvent.ACTION_HOVER_MOVE) move(event.x - x, event.y - y)
        x = event.x
        y = event.y
        return true
    }

    override fun performClick(): Boolean {
        if (remote == null || cameraMode) return false
        super.performClick()
        remote.button(LEFT, true)
        remote.button(LEFT, false)
        return true
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (cameraMode && remote != null) {
            cameraTouch(event, remote)
            return true
        }
        if (event.isFromSource(InputDevice.SOURCE_MOUSE)) {
            if (remote == null) return false
            if (event.actionMasked == MotionEvent.ACTION_MOVE) move(event.x - x, event.y - y)
            x = event.x
            y = event.y
            val state = if (event.actionMasked == MotionEvent.ACTION_CANCEL) 0 else event.buttonState
            for (bit in 0..4) remote.button(LEFT + bit, state and (1 shl bit) != 0)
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
                endGesture()
                if (event.pointerCount == 2) {
                    gesture = Gesture.TWO
                    x = (event.x + event.getX(1)) / 2
                    y = (event.y + event.getY(1)) / 2
                    span = hypot(event.x - event.getX(1), event.y - event.getY(1))
                    wheelX = 0f
                    wheelY = 0f
                }
            }
            MotionEvent.ACTION_MOVE -> {
                if (gesture == Gesture.DONE) return true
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
                if (gesture == Gesture.TAP) performClick()
                if (gesture == Gesture.TWO) {
                    remote?.button(RIGHT, true)
                    remote?.button(RIGHT, false)
                }
                endGesture()
            }
            MotionEvent.ACTION_CANCEL -> endGesture()
        }
        return true
    }

    // One finger drags the scene. World Y increases up while display Y increases down.
    // Retain sub-cell travel so slow drags work across multiple move events.
    private fun cameraTouch(event: MotionEvent, remote: RemoteInput) {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                gesture = Gesture.MOVE
                x = event.x
                y = event.y
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                gesture = if (event.pointerCount == 2) Gesture.ZOOM else Gesture.DONE
                span = hypot(event.x - event.getX(1), event.y - event.getY(1))
            }
            MotionEvent.ACTION_MOVE -> when (gesture) {
                Gesture.MOVE -> {
                    val columns = ((x - event.x) / step).toInt()
                    val rows = ((event.y - y) / step).toInt()
                    if (columns != 0 || rows != 0) {
                        remote.pan(columns, rows)
                        x -= columns * step
                        y += rows * step
                    }
                }
                Gesture.ZOOM -> {
                    val next = hypot(event.x - event.getX(1), event.y - event.getY(1))
                    if (span < slop) span = next
                    else if (next >= slop && abs(next - span) >= span * .04f) {
                        remote.zoom((next / span).toDouble())
                        span = next
                    }
                }
                else -> Unit
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_CANCEL -> endGesture()
        }
    }

    private fun twoFingers(event: MotionEvent) {
        val nextX = (event.x + event.getX(1)) / 2
        val nextY = (event.y + event.getY(1)) / 2
        val nextSpan = hypot(event.x - event.getX(1), event.y - event.getY(1))
        if (gesture == Gesture.TWO) {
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
            offsetX = nextX - width / 2f - (x - width / 2f - offsetX) * ratio
            offsetY = nextY - height / 2f - (y - height / 2f - offsetY) * ratio
            transform()
        }
        span = nextSpan
        x = nextX
        y = nextY
    }
}
