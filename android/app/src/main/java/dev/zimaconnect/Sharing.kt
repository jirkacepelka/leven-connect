package dev.zimaconnect

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.util.Base64
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import kotlinx.coroutines.launch
import org.json.JSONObject

data class Request(val id: Long, val peer: String, val from: String, val type: String,
    val value: String, val detail: String, val preview: String?, val notice: Int, val local: String? = null)
data class Progress(val name: String, val waiting: Boolean, val outgoing: Boolean, val size: Long,
    val bytes: Long, val start: Long)

private fun volume(n: Long) = when {
    n >= 1048576 -> "%.1f MB".format(n / 1048576.0)
    n >= 1024 -> "%.1f KB".format(n / 1024.0)
    else -> "$n B"
}

object Sharing {
    var requests by mutableStateOf(listOf<Request>())
    var transfers by mutableStateOf(mapOf<Long, Progress>())
    private fun prefs(ctx: Context) = ctx.getSharedPreferences("zc", Context.MODE_PRIVATE)

    @Synchronized fun close(ctx: Context, id: Long) {
        requests.firstOrNull { it.id == id }?.let {
            NotificationManagerCompat.from(ctx).cancel(it.notice)
        }
        requests = requests.filterNot { it.id == id }
    }

    @Synchronized fun add(request: Request) {
        requests = requests + request
    }

    fun progress(e: JSONObject) {
        val id = e.getLong("id")
        val prev = transfers[id]
        val start = prev?.takeUnless { it.waiting }?.start ?: android.os.SystemClock.elapsedRealtime()
        transfers = if (e.getBoolean("finished")) transfers - id else transfers + (id to
            Progress(e.getString("name"), e.getBoolean("waiting"), e.getBoolean("outgoing"),
                e.getLong("size"), e.getLong("bytes"), start))
    }

    suspend fun offer(ctx: Context, e: JSONObject, notice: Int) {
        val data = e.getJSONObject("share")
        val r = Request(e.getLong("req_id"), e.getString("from"), e.getString("from_name"),
            data.getString("type"), data.optString("value"),
            data.optString("name") + " · " + volume(data.optLong("size")),
            if (data.isNull("preview")) null else data.getString("preview"), notice)
        val automatic = !r.peer.startsWith("guest-") && when (r.type) {
            "file" -> prefs(ctx).getBoolean("trusted_files_" + r.peer, false)
            "text" -> TextOffers.automatic(ctx) && AppModel.contacts.any { it.id == r.peer && it.mine }
            else -> false
        }
        if (automatic) {
            answer(ctx, r, true)
            return
        }
        add(r)
        val open = PendingIntent.getActivity(ctx, notice, Intent(ctx, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val notification = NotificationCompat.Builder(ctx, ZimaConnectApp.CH_ASK)
            .setSmallIcon(R.drawable.ic_stat).setContentTitle("Share from ${r.from}")
            .setContentText("Review incoming ${r.type} in Leven Connect")
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setContentIntent(open).setAutoCancel(true).setTimeoutAfter(120_000).build()
        runCatching { NotificationManagerCompat.from(ctx).notify(notice, notification) }
    }

    suspend fun answer(ctx: Context, r: Request, accept: Boolean) {
        if (r.local != null) {
            Api.call("ls_decide", Api.args("id" to r.local, "accept" to accept))
        } else {
            Api.call("answer_share", Api.args("call_id" to r.id, "accept" to accept))
        }
        close(ctx, r.id)
        if (accept && r.type != "file") {
            AppModel.log(if (r.type == "link") "link" else "clipboard", "Copied ${r.type}", "from ${r.from}", value = r.value)
            TextOffers.copy(ctx, r.value)
        }
    }
}

@Composable
fun ShareHost(say: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val ctx = LocalContext.current
    val r = Sharing.requests.firstOrNull() ?: return
    var busy by remember(r.id) { mutableStateOf(false) }
    fun answer(yes: Boolean) {
        if (busy) return
        busy = true
        scope.launch {
            runCatching { Sharing.answer(ctx, r, yes) }.onFailure {
                Sharing.close(ctx, r.id)
                say(it.message ?: "Request expired")
            }
        }
    }
    AlertDialog(
        onDismissRequest = {},
        title = { Text("${r.from} wants to share " + if (r.type == "text") "text" else "a ${r.type}") },
        text = {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                r.preview?.let { png ->
                    val image = remember(png) {
                        val bytes = Base64.decode(png, Base64.DEFAULT)
                        BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
                    }
                    if (image != null) Image(image, "Image preview", Modifier.fillMaxWidth().height(150.dp))
                }
                Text(if (r.type == "file") r.detail else r.value.take(2000) + if (r.value.length > 2000) "…" else "")
                Text(if (r.peer.startsWith("guest-")) "Guest link" else if (r.local == null) "Local Connect" else "LocalSend · Nearby device", style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = { Button(enabled = !busy, onClick = { answer(true) }) { Text(if (r.type == "file") "Accept" else "Copy") } },
        dismissButton = { TextButton(enabled = !busy, onClick = { answer(false) }) { Text("Decline") } },
    )
}

@Composable
fun TransferStrip() {
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxWidth().animateContentSize().heightIn(max = 180.dp).verticalScroll(rememberScrollState())) {
        Sharing.transfers.forEach { (id, t) ->
            val seconds = ((android.os.SystemClock.elapsedRealtime() - t.start) / 1000.0).coerceAtLeast(.1)
            val speed = (t.bytes / seconds).toLong()
            val fraction = if (t.size == 0L) 1f else t.bytes.toFloat() / t.size
            Row(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text((if (t.outgoing) "Sending " else "Receiving ") + t.name, maxLines = 1)
                    if (t.waiting) {
                        Text("Waiting for acceptance…", style = MaterialTheme.typography.bodySmall)
                    } else {
                        LinearProgressIndicator(progress = { fraction }, modifier = Modifier.fillMaxWidth())
                        Text("${(fraction * 100).toInt()}% · ${volume(speed)}/s" +
                            if (speed > 0) " · ${(t.size - t.bytes) / speed}s left" else "", style = MaterialTheme.typography.bodySmall)
                    }
                }
                TextButton(onClick = { scope.launch { runCatching { Api.call("cancel_transfer", Api.args("call_id" to id)) } } }) { Text("Cancel") }
            }
        }
    }
}

@Composable
fun PreferencesCard() {
    val ctx = LocalContext.current
    val prefs = remember { ctx.getSharedPreferences("zc", Context.MODE_PRIVATE) }
    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface)) {
        Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Appearance", style = MaterialTheme.typography.titleMedium)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf("System", "Light", "Dark").forEach { mode ->
                    FilterChip(selected = appearance == mode, onClick = {
                        appearance = mode
                        prefs.edit().putString("appearance", mode).apply()
                    }, label = { Text(mode) })
                }
            }
            Text("Trusted devices", style = MaterialTheme.typography.titleMedium)
            Text("Automatically save files from selected devices. Files never open automatically.", style = MaterialTheme.typography.bodySmall)
            AppModel.contacts.forEach { c ->
                val key = "trusted_files_" + c.id
                var trusted by remember(key) { mutableStateOf(prefs.getBoolean(key, false)) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(c.name + " · " + c.id.take(8), Modifier.weight(1f))
                    Switch(checked = trusted, onCheckedChange = {
                        trusted = it
                        prefs.edit().putBoolean(key, it).apply()
                    })
                }
            }
        }
    }
}
