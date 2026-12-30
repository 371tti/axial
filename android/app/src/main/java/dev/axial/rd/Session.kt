package dev.axial.rd

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.view.Surface
import android.widget.Toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlin.concurrent.thread

internal val Pc.endpoint get() = if (':' in host) "[$host]:$port" else "$host:$port"

internal sealed interface Stage {
    data object Connecting : Stage
    data class Trust(val key: String) : Stage
    data object Password : Stage
    data class Choose(val names: List<String>) : Stage
    data class Desktop(val name: String, val width: Int, val height: Int) : Stage
    data class Failure(val reason: String) : Stage
}

internal class Session(private val context: Context, val pc: Pc) {
    companion object {
        init { System.loadLibrary("axial_rd_android") }
        fun keys(context: Context) = context.getSharedPreferences("server_keys", Context.MODE_PRIVATE)
    }

    var stage by mutableStateOf<Stage>(Stage.Connecting)
        private set
    private val main = Handler(Looper.getMainLooper())
    @Volatile private var closed = false
    @Volatile private var video: Video? = null
    private var sender: Long = 0 // JNI owns this field while runNative is active.
    private external fun runNative(
        host: String, port: Int, user: String, viewport: String?, width: Int, height: Int,
        viewOnly: Boolean, bitrate: Int, fps: Int,
    ): String?
    private external fun post(kind: Int, x: Double, y: Double, factor: Double, text: String?): Boolean

    fun start() {
        thread(name = "Axial RD") {
            try {
                val error = with(pc) { runNative(host, port, user, viewport, width, height, viewOnly, bitrate, fps) }
                if (error != null) fail(error)
            } catch (e: Exception) {
                fail(e.toString())
            }
        }
    }

    // JNI callbacks run on the transport thread. Never block it on a UI decision.
    private fun cancelled() = closed
    private fun verify(key: String) {
        main.post {
            if (closed) return@post
            stage = when (keys(context).getString(pc.endpoint, null)) {
                null -> Stage.Trust(key)
                key -> Stage.Password
                else -> {
                    close()
                    Stage.Failure(context.getString(R.string.key_changed, pc.endpoint, key))
                }
            }
        }
    }

    fun approve(key: String) {
        keys(context).edit().putString(pc.endpoint, key).apply()
        stage = Stage.Password
    }

    fun login(password: String) {
        stage = Stage.Connecting
        send(5, text = password)
    }

    private fun views(names: Array<String>) {
        main.post {
            if (!closed) stage = Stage.Choose(names.toList())
        }
    }

    fun choose(index: Int) {
        stage = Stage.Connecting
        send(7, index.toDouble())
    }

    @Synchronized private fun opened(name: String, width: Int, height: Int) {
        if (closed) return
        video = Video(width, height, { send(4, it.toDouble()) }, ::fail)
        main.post { if (!closed) stage = Stage.Desktop(name, width, height) }
    }

    private fun frame(id: Long, key: Boolean, bytes: ByteArray) {
        video?.submit(id, key, bytes)
    }

    fun surface(surface: Surface?) {
        if (surface != null) video?.attach(surface)
        else if (!closed) fail(context.getString(R.string.surface_lost))
    }

    fun input(kind: Int, x: Double, y: Double, factor: Double) = send(kind, x, y, factor)

    fun commit(text: String) {
        if ('\u0000' in text || text.toByteArray().size !in 1..4000) {
            notice(context.getString(R.string.viewer_invalid_text))
            return
        }
        send(8, text = text)
    }

    private fun textRejected(reason: String) {
        notice(context.getString(R.string.viewer_text_rejected, reason))
    }

    private fun gestureRejected(reason: String) {
        notice(context.getString(R.string.viewer_gesture_rejected, reason))
    }

    private fun notice(message: String) {
        main.post { if (!closed) Toast.makeText(context, message, Toast.LENGTH_LONG).show() }
    }

    @Synchronized private fun send(
        kind: Int, x: Double = 0.0, y: Double = 0.0, factor: Double = 1.0, text: String? = null,
    ) {
        if (!closed && sender != 0L && !post(kind, x, y, factor, text)) {
            fail(context.getString(R.string.queue_full))
        }
    }

    private fun fail(reason: String) {
        main.post {
            if (!closed) {
                close()
                stage = Stage.Failure(reason)
            }
        }
    }

    @Synchronized fun close() {
        if (closed) return
        closed = true
        if (sender != 0L) post(6, 0.0, 0.0, 1.0, null)
        video?.close()
        video = null
    }
}
