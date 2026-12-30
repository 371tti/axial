package dev.axial.rd

import android.content.res.Configuration
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat

class MainActivity : ComponentActivity() {
    private var session by mutableStateOf<Session?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            AxialTheme {
                val active = session
                var forget by remember { mutableStateOf<Pc?>(null) }
                var editor by rememberSaveable { mutableStateOf<String?>(null) }
                if (active?.stage !is Stage.Desktop) Home(editor, { editor = it }, ::connect) { forget = it }
                forget?.let { pc ->
                    val keys = Session.keys(this)
                    val exists = keys.contains(pc.endpoint)
                    Prompt(
                        stringResource(R.string.home_forget), { forget = null },
                        if (exists) R.string.home_forget else android.R.string.ok,
                        {
                            if (exists) keys.edit().remove(pc.endpoint).apply()
                            forget = null
                        },
                    ) {
                        Text(stringResource(if (exists) R.string.forget_prompt else R.string.no_key, pc.endpoint))
                    }
                }
                if (active != null) key(active) {
                    Connection(active) {
                        disconnect()
                        editor = active.pc.id
                    }
                }
            }
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        enableEdgeToEdge()
    }

    private fun connect(pc: Pc) {
        disconnect()
        session = Session(applicationContext, pc).also { it.start() }
    }

    private fun disconnect() {
        session?.close()
        session = null
    }

    override fun onStop() {
        disconnect()
        super.onStop()
    }

    @Composable
    private fun Connection(active: Session, edit: () -> Unit) {
        val pc = active.pc
        val account = "${pc.user}@${pc.endpoint}"
        when (val step = active.stage) {
            Stage.Connecting -> Prompt(stringResource(R.string.connecting), ::disconnect) {
                LinearProgressIndicator(Modifier.fillMaxWidth())
                Text(account)
            }
            is Stage.Trust -> Prompt(stringResource(R.string.check_key), ::disconnect,
                R.string.trust, { active.approve(step.key) }) {
                Text(pc.endpoint, style = MaterialTheme.typography.titleMedium)
                Text(stringResource(R.string.fingerprint))
                Text(step.key.chunked(16).joinToString("\n"), fontFamily = FontFamily.Monospace,
                    color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleMedium)
            }
            Stage.Password -> {
                var reveal by remember { mutableStateOf(false) }
                var password by remember { mutableStateOf("") }
                val focus = remember { FocusRequester() }
                fun submit() {
                    if (password.isNotEmpty()) {
                        active.login(password)
                        password = ""
                    }
                }
                Prompt(stringResource(R.string.sign_in, pc.title), ::disconnect, R.string.connect,
                    ::submit, password.isNotEmpty()) {
                    Text(account)
                    OutlinedTextField(
                        value = password, onValueChange = { password = it },
                        label = { Text(stringResource(R.string.password)) },
                        modifier = Modifier.fillMaxWidth().focusRequester(focus), singleLine = true,
                        visualTransformation = if (reveal) VisualTransformation.None else PasswordVisualTransformation(),
                        trailingIcon = {
                            IconButton(onClick = { reveal = !reveal }) {
                                Icon(if (reveal) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility,
                                    stringResource(if (reveal) R.string.hide_password else R.string.show_password))
                            }
                        },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Go),
                        keyboardActions = KeyboardActions(onGo = { submit() }),
                    )
                    LaunchedEffect(Unit) { focus.requestFocus() }
                }
            }
            is Stage.Failure -> Prompt(stringResource(R.string.failed), ::disconnect,
                R.string.retry, { connect(pc) }) {
                Text(account)
                Text(step.reason)
                TextButton(onClick = edit) { Text(stringResource(R.string.home_edit)) }
            }
            is Stage.Choose -> Prompt(stringResource(R.string.choose_view), ::disconnect) {
                if (step.names.isEmpty()) {
                    Text(stringResource(R.string.no_view))
                    FilledTonalButton(onClick = edit) { Text(stringResource(R.string.home_edit)) }
                }
                step.names.forEachIndexed { index, name ->
                    FilledTonalButton({ active.choose(index) }, Modifier.fillMaxWidth()) { Text(name) }
                }
            }
            is Stage.Desktop -> {
                var confirm by remember { mutableStateOf(false) }
                DisposableEffect(Unit) {
                    val bars = WindowCompat.getInsetsController(window, window.decorView)
                    bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                    bars.hide(WindowInsetsCompat.Type.systemBars())
                    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                    onDispose {
                        window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                        bars.show(WindowInsetsCompat.Type.systemBars())
                    }
                }
                BackHandler { confirm = true }
                Viewer(
                    if (pc.viewport == null) pc.title else "${pc.title} · ${step.name}", step.width, step.height,
                    pc.viewOnly, active::surface, active::input, active::commit,
                ) { confirm = true }
                if (confirm) Prompt(stringResource(R.string.disconnect_pc, pc.title), { confirm = false },
                    R.string.viewer_disconnect, ::disconnect) { Text(account) }
            }
        }
    }
}

@Composable
private fun Prompt(
    title: String, cancel: () -> Unit, action: Int? = null, confirm: () -> Unit = {},
    enabled: Boolean = true, content: @Composable ColumnScope.() -> Unit,
) {
    AlertDialog(
        onDismissRequest = cancel,
        title = { Text(title) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(14.dp), content = content)
        },
        confirmButton = {
            if (action != null) Button(onClick = confirm, enabled = enabled) { Text(stringResource(action)) }
        },
        dismissButton = { TextButton(onClick = cancel) { Text(stringResource(android.R.string.cancel)) } },
    )
}
