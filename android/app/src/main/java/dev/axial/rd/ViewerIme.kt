package dev.axial.rd

import android.content.Context
import android.text.Editable
import android.text.InputType
import android.text.Selection
import android.text.SpannableStringBuilder
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager

// Keep only the unfinished conversion locally. The IME never sees the
// contents of the remote field or a history of previously committed text.
internal class ViewerIme(
    context: Context,
    private val remote: RemoteInput,
    private val commit: (String) -> Unit,
    private val preview: (String) -> Unit,
) : View(context) {
    private val ime = checkNotNull(context.getSystemService(InputMethodManager::class.java))

    private var connection: Connection? = null

    init {
        isFocusableInTouchMode = true
        contentDescription = context.getString(R.string.ime_editor)
        importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        post {
            if (isAttachedToWindow && requestFocus()) {
                ime.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT)
            }
        }
    }

    override fun onDetachedFromWindow() {
        ime.hideSoftInputFromWindow(windowToken, 0)
        super.onDetachedFromWindow()
    }

    override fun onCheckIsTextEditor() = true

    override fun onCreateInputConnection(info: EditorInfo): InputConnection {
        info.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or
            InputType.TYPE_TEXT_FLAG_MULTI_LINE
        info.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or EditorInfo.IME_ACTION_NONE
        info.initialSelStart = 0
        info.initialSelEnd = 0
        return Connection().also { connection = it }
    }

    // A virtual keyboard can also dispatch a KeyEvent directly to the
    // focused view. Physical keys are handled by the viewer capture phase.
    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (event.scanCode == 0 && connection?.sendKeyEvent(event) == true) return true
        return super.onKeyDown(keyCode, event)
    }

    private inner class Connection : BaseInputConnection(this@ViewerIme, true) {
        private val pending = SpannableStringBuilder().apply { Selection.setSelection(this, 0) }

        override fun getEditable(): Editable = pending

        private fun update() {
            preview(pending.toString())
            ime.updateSelection(
                this@ViewerIme, Selection.getSelectionStart(pending), Selection.getSelectionEnd(pending),
                getComposingSpanStart(pending), getComposingSpanEnd(pending),
            )
        }

        private fun clear() {
            removeComposingSpans(pending)
            pending.clear()
            Selection.setSelection(pending, 0)
            update()
        }

        override fun setComposingText(text: CharSequence, newCursorPosition: Int): Boolean {
            val ok = super.setComposingText(text, newCursorPosition)
            update()
            return ok
        }

        override fun commitText(text: CharSequence, newCursorPosition: Int): Boolean {
            val value = text.toString()
            clear()
            if (value.isNotEmpty()) send(value)
            return true
        }

        override fun finishComposingText(): Boolean {
            if (pending.isNotEmpty()) commitText(pending, 1)
            return true
        }

        override fun closeConnection() {
            // BaseInputConnection closes by calling finishComposingText.
            // Teardown is not an instruction to type an unfinished word.
            pending.clear()
            if (connection === this) {
                connection = null
                preview("")
            }
            super.closeConnection()
        }

        override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean =
            delete(beforeLength, afterLength, false)

        override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean =
            delete(beforeLength, afterLength, true)

        private fun delete(before: Int, after: Int, codePoints: Boolean): Boolean {
            if (before < 0 || after < 0) return false
            if (pending.isNotEmpty()) {
                val cursor = Selection.getSelectionEnd(pending)
                val start = if (codePoints) {
                    val count = Character.codePointCount(pending, 0, cursor)
                    Character.offsetByCodePoints(pending, cursor, -minOf(before, count))
                } else cursor - minOf(cursor, before)
                val end = if (codePoints) {
                    val count = Character.codePointCount(pending, cursor, pending.length)
                    Character.offsetByCodePoints(pending, cursor, minOf(after, count))
                } else cursor + minOf(pending.length - cursor, after)
                pending.delete(start, end)
                update()
            } else {
                // Bulk edits are not safe without a remote selection. Bound the
                // number of individual taps a single IME request can enqueue.
                if (before.toLong() + after > 48) return false
                repeat(before) { remote.tap(14) }
                repeat(after) { remote.tap(111) }
            }
            return true
        }

        override fun performEditorAction(actionCode: Int): Boolean {
            finishComposingText()
            remote.tap(28)
            return true
        }

        // Some IMEs emit synthetic keys instead of commitText for individual
        // characters. Consume them here so they never reach the hardware path.
        override fun sendKeyEvent(event: KeyEvent): Boolean {
            if (event.action == KeyEvent.ACTION_UP) return true
            if (event.action != KeyEvent.ACTION_DOWN) return false
            when (event.keyCode) {
                KeyEvent.KEYCODE_DEL -> return delete(1, 0, true)
                KeyEvent.KEYCODE_FORWARD_DEL -> return delete(0, 1, true)
                KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> return performEditorAction(0)
                KeyEvent.KEYCODE_TAB -> remote.tap(15)
                KeyEvent.KEYCODE_DPAD_LEFT -> remote.tap(105)
                KeyEvent.KEYCODE_DPAD_RIGHT -> remote.tap(106)
                KeyEvent.KEYCODE_DPAD_UP -> remote.tap(103)
                KeyEvent.KEYCODE_DPAD_DOWN -> remote.tap(108)
                else -> {
                    val code = event.unicodeChar
                    if (code <= 0 || !Character.isValidCodePoint(code)) return false
                    send(String(Character.toChars(code)))
                }
            }
            return true
        }
    }

    private fun send(value: String) {
        // Short ASCII commits work even in apps without text-input-v3.
        // Never split a mixed-language IME commit or flood the control queue
        // with an arbitrary clipboard payload expanded into key transitions.
        if (value.length > 48 || value.any { it !in plain && it !in shifted }) {
            remote.clearModifiers()
            commit(value)
            return
        }
        for (character in value) {
            val index = plain.indexOf(character)
            if (index >= 0) {
                remote.tap(codes[index])
            } else {
                // An IME may capitalize the first letter of a shortcut.
                if (remote.latched.isEmpty()) remote.toggle(42)
                remote.tap(codes[shifted.indexOf(character)])
            }
        }
    }

    private companion object {
        const val plain = "1234567890-=qwertyuiop[]asdfghjkl;'`\\zxcvbnm,./ \n\t\r"
        const val shifted = "!@#$%^&*()_+QWERTYUIOP{}ASDFGHJKL:\"~|ZXCVBNM<>?"
        val codes = (2..13) + (16..27) + (30..41) + 43 + (44..53) + listOf(57, 28, 15, 28)
    }
}
