package dev.zimaconnect

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.app.DownloadManager
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

// Keep the original content grant for this session, never the temporary outgoing copy.
object Sources {
    private val sources = java.util.WeakHashMap<File, Uri>()
    @Synchronized fun record(f: File, uri: Uri) { sources[f] = uri }
    @Synchronized fun get(f: File) = sources[f]
    @Synchronized fun release(f: File) {
        if (sources.remove(f) != null) {
            f.delete()
            f.parentFile?.delete() // unique, now empty staging directory
        }
    }
}

data class Saved(val folder: String, val uri: Uri)

fun publishDownload(ctx: Context, file: File): Saved {
    val resolver = ctx.contentResolver
    if (Build.VERSION.SDK_INT >= 29) {
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, file.name)
            put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/Leven Connect")
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        // Insert always creates a distinct file, including for two simultaneous equal names.
        runCatching {
            val uri = requireNotNull(resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values))
            try {
                requireNotNull(resolver.openOutputStream(uri)).use { out -> file.inputStream().use { it.copyTo(out) } }
                val ready = ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }
                check(resolver.update(uri, ready, null, null) == 1)
            } catch (e: Exception) {
                resolver.delete(uri, null, null)
                throw e
            }
            file.delete()
            return Saved("Downloads/Leven Connect", uri)
        }
    }
    return Saved("the app's folder", FileProvider.getUriForFile(ctx, "${ctx.packageName}.files", file))
}

suspend fun sendContent(c: Contact, text: String): Boolean {
    if ((text.startsWith("https://") || text.startsWith("http://")) && text.none { it.isWhitespace() }) {
        AppModel.sendUrl(c, text)
        return false
    }
    return AppModel.sendClipboard(c, text) == Delivery.Queued
}

internal fun openActivity(ctx: Context, a: Activity, say: (String) -> Unit) {
    runCatching {
        if (a.value != null) {
            TextOffers.copy(ctx, a.value)
            say("Copied")
        } else if (a.uri != null) {
            ctx.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(a.uri, ctx.contentResolver.getType(a.uri) ?: "*/*")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
        }
    }.onFailure { say("This item is unavailable or no app can open it") }
}

@Composable
fun ActivityScreen(say: (String) -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var query by remember { mutableStateOf("") }
    var kind by remember { mutableStateOf("All") }
    var resend by remember { mutableStateOf<Activity?>(null) }
    val rows = AppModel.activities.filter {
        (kind == "All" || it.kind == kind) && (it.title + " " + it.detail + " " + it.value.orEmpty()).contains(query, true)
    }
    Column(Modifier.padding(horizontal = 16.dp)) {
        OutlinedTextField(query, { query = it }, singleLine = true, placeholder = { Text("Search history") }, modifier = Modifier.fillMaxWidth())
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf("All", "file", "clipboard", "link").forEach { type ->
                FilterChip(selected = kind == type, onClick = { kind = type },
                    label = { Text(if (type == "clipboard") "Text" else type.replaceFirstChar { it.uppercase() }) })
            }
        }
        LazyColumn {
            if (rows.isEmpty()) item { Text("No matching activity") }
            items(rows) { a ->
                val active = a.uri != null || a.value != null
                Column(Modifier.fillMaxWidth().clickable(enabled = active) { openActivity(ctx, a, say) }.padding(vertical = 12.dp)) {
                    Row {
                        Text(a.title, style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f))
                        Text(ago(a.ts), style = MaterialTheme.typography.bodySmall)
                    }
                    Text(a.detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (active) Row {
                        TextButton(onClick = { resend = a }) { Text("Send again") }
                        if (a.uri != null) TextButton(onClick = {
                            runCatching { ctx.startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS)) }
                                .onFailure { say("Downloads unavailable") }
                        }) { Text("Downloads") }
                    }
                }
                HorizontalDivider()
            }
        }
    }
    resend?.let { row ->
        AlertDialog(onDismissRequest = { resend = null }, title = { Text("Send again") },
            confirmButton = {}, dismissButton = { TextButton(onClick = { resend = null }) { Text("Cancel") } },
            text = {
                Column {
                    val targets = AppModel.contacts.filter { (if (row.uri == null) "clipboard" else "files") in it.caps }
                    if (targets.isEmpty()) Text("No compatible devices")
                    targets.forEach { c ->
                        TextButton(onClick = {
                            resend = null
                            scope.launch {
                                runCatching {
                                    val queued = if (row.uri != null) {
                                        val (file, label) = withContext(Dispatchers.IO) { copyToCache(ctx, row.uri) }
                                        try { AppModel.sendFile(c, file, label) == Delivery.Queued } finally { Sources.release(file) }
                                    } else sendContent(c, requireNotNull(row.value))
                                    say(if (queued) "Queued" else "Sent")
                                }.onFailure { say(it.message ?: "Could not send") }
                            }
                        }) { Text(c.name) }
                    }
                }
            })
    }
}
