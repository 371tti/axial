package dev.axial.rd

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowForward
import androidx.compose.material.icons.automirrored.rounded.HelpOutline
import androidx.compose.material.icons.automirrored.rounded.ScreenShare
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.json.JSONObject
import java.util.UUID

data class Pc(
    val name: String,
    val host: String,
    val port: Int,
    val user: String,
    val width: Int,
    val height: Int,
    val viewport: String?,
    val viewOnly: Boolean,
    val bitrate: Int,
    val fps: Int,
    val id: String = UUID.randomUUID().toString(),
) {
    val title get() = name.ifBlank { host }

    fun encode() = JSONObject()
        .put("name", name).put("host", host).put("port", port).put("user", user)
        .put("width", width).put("height", height).put("viewport", viewport)
        .put("viewOnly", viewOnly).put("bitrate", bitrate).put("fps", fps).toString()
}

private class Profiles(context: Context) {
    private val prefs = context.getSharedPreferences("pcs", Context.MODE_PRIVATE)
    var list by mutableStateOf(load())
        private set

    private fun load() = prefs.all.map { (id, json) ->
        with(JSONObject(json as String)) {
            Pc(
                getString("name"), getString("host"), getInt("port"), getString("user"),
                getInt("width"), getInt("height"), if (has("viewport")) getString("viewport") else null,
                getBoolean("viewOnly"), getInt("bitrate"), getInt("fps"), id,
            )
        }
    }.sortedBy { it.title.lowercase() }

    fun save(pc: Pc) {
        prefs.edit().putString(pc.id, pc.encode()).apply()
        list = load()
    }

    fun remove(pc: Pc) {
        prefs.edit().remove(pc.id).apply()
        list = load()
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Home(
    editor: String?, edit: (String?) -> Unit, onConnect: (Pc) -> Unit, onForgetKey: (Pc) -> Unit,
) {
    val context = LocalContext.current
    val profiles = remember { Profiles(context) }
    var help by rememberSaveable { mutableStateOf(false) }
    var removal by remember { mutableStateOf<Pc?>(null) }
    var query by rememberSaveable { mutableStateOf<String?>(null) }
    if (editor != null) {
        PcEditor(
            original = profiles.list.find { it.id == editor },
            close = { edit(null) },
            save = { pc, connect ->
                profiles.save(pc)
                edit(null)
                query = null
                if (connect) onConnect(pc)
            },
        )
        return
    }
    BackHandler(query != null) { query = null }
    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    if (query == null) {
                        Text("Axial RD")
                    } else {
                        val focus = remember { FocusRequester() }
                        OutlinedTextField(
                            query.orEmpty(), { query = it }, Modifier.fillMaxWidth().focusRequester(focus),
                            singleLine = true, placeholder = { Text(stringResource(R.string.home_search)) },
                            leadingIcon = { Icon(Icons.Rounded.Search, null) },
                            shape = RoundedCornerShape(28.dp),
                        )
                        LaunchedEffect(Unit) { focus.requestFocus() }
                    }
                },
                navigationIcon = {
                    if (query == null) {
                        Image(
                            painterResource(R.drawable.axial), null,
                            Modifier.padding(horizontal = 12.dp).size(32.dp),
                        )
                    }
                },
                actions = {
                    if (profiles.list.isNotEmpty()) {
                        IconButton(onClick = { query = if (query == null) "" else null }) {
                            if (query == null) Icon(Icons.Rounded.Search, stringResource(R.string.home_search))
                            else Icon(Icons.Rounded.Close, stringResource(R.string.home_close))
                        }
                    }
                    if (query == null && profiles.list.isNotEmpty()) {
                        IconButton(onClick = { help = true }) {
                            Icon(Icons.AutoMirrored.Rounded.HelpOutline, stringResource(R.string.home_help))
                        }
                    }
                },
            )
        },
        floatingActionButton = {
            if (profiles.list.isNotEmpty() && query == null) {
                ExtendedFloatingActionButton(
                    modifier = Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal)),
                    onClick = { edit("") },
                    icon = { Icon(Icons.Rounded.Add, null) },
                    text = { Text(stringResource(R.string.home_add)) },
                )
            }
        },
    ) { insets ->
        val body = Modifier.fillMaxSize().padding(insets)
        if (profiles.list.isEmpty()) {
            Column(
                body.verticalScroll(rememberScrollState()).padding(24.dp),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                WelcomeArt()
                Spacer(Modifier.height(24.dp))
                Text(
                    stringResource(R.string.home_empty), style = MaterialTheme.typography.headlineSmall,
                    textAlign = TextAlign.Center,
                )
                Text(
                    stringResource(R.string.home_intro),
                    Modifier.widthIn(max = 336.dp).padding(top = 10.dp, bottom = 24.dp),
                    textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Button(onClick = { edit("") }, Modifier.heightIn(min = 48.dp)) {
                    Icon(Icons.Rounded.Add, null)
                    Spacer(Modifier.width(8.dp))
                    Text(stringResource(R.string.home_add))
                }
                TextButton(onClick = { help = true }) { Text(stringResource(R.string.home_help)) }
            }
        } else {
            val search = query.orEmpty().trim()
            val visible = profiles.list.filter {
                it.title.contains(search, true) || it.host.contains(search, true) || it.user.contains(search, true)
            }
            LazyVerticalGrid(
                columns = GridCells.Adaptive(300.dp), modifier = body.imePadding(),
                contentPadding = PaddingValues(start = 20.dp, end = 20.dp, bottom = 108.dp, top = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Text(stringResource(R.string.home_pcs), style = MaterialTheme.typography.headlineSmall)
                }
                if (visible.isEmpty()) item { Text(stringResource(R.string.home_no_results)) }
                items(visible, key = { it.id }) { pc ->
                    PcCard(
                        pc, connect = { onConnect(pc) }, edit = { edit(pc.id) },
                        forget = { onForgetKey(pc) }, remove = { removal = pc },
                    )
                }
            }
        }
    }
    if (help) {
        AlertDialog(
            onDismissRequest = { help = false },
            title = { Text(stringResource(R.string.home_help)) },
            text = { Text(stringResource(R.string.home_setup), Modifier.verticalScroll(rememberScrollState())) },
            confirmButton = { TextButton(onClick = { help = false }) { Text(stringResource(R.string.home_close)) } },
        )
    }
    removal?.let { pc ->
        AlertDialog(
            onDismissRequest = { removal = null },
            title = { Text(stringResource(R.string.home_remove)) },
            text = { Text(stringResource(R.string.home_confirm_remove, pc.title)) },
            confirmButton = {
                TextButton(onClick = {
                    profiles.remove(pc)
                    if (profiles.list.isEmpty()) query = null
                    removal = null
                }) { Text(stringResource(R.string.home_remove), color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { removal = null }) { Text(stringResource(android.R.string.cancel)) } },
        )
    }
}

@Composable
private fun PcCard(pc: Pc, connect: () -> Unit, edit: () -> Unit, forget: () -> Unit, remove: () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Card(
        onClick = connect, shape = RoundedCornerShape(20.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
        elevation = CardDefaults.cardElevation(1.dp),
    ) {
        val colors = MaterialTheme.colorScheme
        Row(Modifier.padding(start = 16.dp, end = 4.dp, top = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Surface(
                color = if (pc.viewport == null) colors.primaryContainer else colors.secondaryContainer,
                shape = RoundedCornerShape(15.dp),
            ) {
                Icon(if (pc.viewport == null) Icons.Rounded.DesktopWindows else Icons.AutoMirrored.Rounded.ScreenShare,
                    null, Modifier.padding(12.dp))
            }
            Column(Modifier.weight(1f).padding(start = 14.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(pc.title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text("${pc.user}@${pc.endpoint}", style = MaterialTheme.typography.bodyMedium,
                    color = colors.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            }
            Box {
                IconButton(onClick = { menu = true }) {
                    Icon(Icons.Rounded.MoreVert, stringResource(R.string.home_more, pc.title))
                }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.home_edit)) },
                        leadingIcon = { Icon(Icons.Rounded.Edit, null) }, onClick = { menu = false; edit() },
                    )
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.home_forget)) },
                        leadingIcon = { Icon(Icons.Rounded.KeyOff, null) }, onClick = { menu = false; forget() },
                    )
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.home_remove)) },
                        leadingIcon = { Icon(Icons.Rounded.DeleteOutline, null) }, onClick = { menu = false; remove() },
                    )
                }
            }
        }
        Row(
            Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                if (pc.viewport == null) "${stringResource(R.string.home_new)}  ·  ${pc.width} × ${pc.height}"
                else pc.viewport.ifBlank { stringResource(R.string.home_share) },
                Modifier.weight(1f), style = MaterialTheme.typography.labelLarge,
                color = colors.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            if (pc.viewOnly) {
                Icon(Icons.Rounded.Visibility, null, Modifier.size(16.dp), tint = colors.onSurfaceVariant)
                Text(stringResource(R.string.home_view_only), style = MaterialTheme.typography.labelMedium)
            }
            Text(stringResource(R.string.connect), color = colors.primary, style = MaterialTheme.typography.labelLarge)
            Icon(Icons.AutoMirrored.Rounded.ArrowForward, null, Modifier.size(18.dp), tint = colors.primary)
        }
    }
}
