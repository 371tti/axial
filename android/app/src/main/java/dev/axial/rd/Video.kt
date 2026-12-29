package dev.axial.rd

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.view.Surface
import java.util.concurrent.atomic.AtomicReference

private val codecs by lazy { MediaCodecList(MediaCodecList.REGULAR_CODECS) }

internal fun av1Decoder(width: Int, height: Int): String? =
    codecs.findDecoderForFormat(MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AV1, width, height))

// Only the codec thread owns MediaCodec and its buffer indices. A slow decoder
// can skip predictions since the server holds each key until our acknowledgment.
internal class Video(
    private val width: Int,
    private val height: Int,
    private val ready: (Long) -> Unit,
    private val failed: (String) -> Unit,
) : MediaCodec.Callback() {
    private data class Frame(val id: Long, val key: Boolean, val bytes: ByteArray)

    private val thread = HandlerThread("AV1").apply { start() }
    private val handler = Handler(thread.looper)
    private val pending = AtomicReference<Frame>()
    private val inputs = ArrayDeque<Int>()
    private var codec: MediaCodec? = null
    private var keyId: Long? = null
    private val timeout = Runnable { failed("AV1 decoder timed out") }

    fun attach(surface: Surface) = handler.post {
        try {
            val name = av1Decoder(width, height) ?: error("No AV1 decoder for $width × $height")
            val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AV1, width, height)
            val decoder = MediaCodec.createByCodecName(name)
            codec = decoder
            val caps = decoder.codecInfo.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AV1)
            if (Build.VERSION.SDK_INT >= 30 &&
                caps.isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency)) {
                format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            }
            format.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, minOf(width * height * 2, 15 shl 20) + 32)
            decoder.setCallback(this, handler)
            decoder.configure(format, surface, null, 0)
            decoder.start()
            handler.postDelayed(timeout, 15_000)
        } catch (e: Exception) {
            failed(e.toString())
        }
    }

    fun submit(id: Long, key: Boolean, bytes: ByteArray) {
        if (pending.getAndSet(Frame(id, key, bytes)) == null) handler.post { pump() }
    }

    private fun pump() {
        val decoder = codec ?: return
        if (inputs.isEmpty()) return
        val frame = pending.getAndSet(null) ?: return
        try {
            val index = inputs.removeFirst()
            val buffer = checkNotNull(decoder.getInputBuffer(index))
            check(buffer.remaining() >= frame.bytes.size) { "AV1 frame exceeds decoder input capacity" }
            buffer.put(frame.bytes)
            if (frame.key) {
                keyId = frame.id
                handler.removeCallbacks(timeout)
                handler.postDelayed(timeout, 10_000)
            }
            // Unique timestamps identify decoded keys even with predictions in flight.
            decoder.queueInputBuffer(index, 0, frame.bytes.size, frame.id, 0)
        } catch (e: Exception) {
            failed(e.toString())
        }
    }

    override fun onInputBufferAvailable(codec: MediaCodec, index: Int) {
        inputs.addLast(index)
        pump()
    }

    override fun onOutputBufferAvailable(codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
        try {
            codec.releaseOutputBuffer(index, true)
            if (info.presentationTimeUs == keyId) {
                handler.removeCallbacks(timeout)
                keyId = null
                ready(info.presentationTimeUs)
            }
        } catch (e: Exception) {
            failed(e.toString())
        }
    }

    override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) = Unit
    override fun onError(codec: MediaCodec, error: MediaCodec.CodecException) = failed(error.diagnosticInfo)

    fun close() {
        handler.post {
            handler.removeCallbacksAndMessages(null)
            codec?.release()
            thread.quit()
        }
    }
}
