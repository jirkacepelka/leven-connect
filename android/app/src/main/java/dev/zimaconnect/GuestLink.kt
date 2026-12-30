package dev.zimaconnect

import android.content.Intent
import android.os.SystemClock
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

@Composable
fun GuestLinkButton() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var open by remember { mutableStateOf(false) }
    var minutes by remember { mutableIntStateOf(10) }
    var url by remember { mutableStateOf("") }
    var remaining by remember { mutableLongStateOf(0L) }
    var end by remember { mutableLongStateOf(0L) }
    var error by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }

    fun runCommand(method: String) {
        if (busy) return
        busy = true
        error = ""
        scope.launch {
            try {
                val info = Api.call(method, Api.args("seconds" to minutes * 60)) as? JSONObject
                remaining = info?.getLong("seconds") ?: 0L
                end = SystemClock.elapsedRealtime() + remaining * 1000
                url = info?.getString("url").orEmpty()
            } catch (e: Exception) {
                error = e.message ?: "Could not manage the guest link."
            } finally { busy = false }
        }
    }
    LaunchedEffect(Unit) { runCommand("guest_status") }
    LaunchedEffect(end) {
        while (url.isNotEmpty()) {
            remaining = ((end - SystemClock.elapsedRealtime() + 999) / 1000).coerceAtLeast(0L)
            if (remaining == 0L) {
                url = ""
                error = "Link expired."
                break
            }
            delay(500)
        }
    }
    val timer = "%d:%02d".format(remaining / 60, remaining % 60)
    OutlinedButton(onClick = { open = true; runCommand("guest_status") },
        modifier = Modifier.fillMaxWidth().padding(bottom = 10.dp)) {
        Icon(Icons.Outlined.QrCodeScanner, null, Modifier.size(18.dp))
        Spacer(Modifier.width(8.dp))
        Text(if (url.isEmpty()) "Receive via guest link" else "Guest link · $timer")
    }
    if (!open) return
    AlertDialog(
        onDismissRequest = { open = false },
        title = { Text(if (url.isEmpty()) "Receive from a guest" else "Open for $timer") },
        text = {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (url.isEmpty()) {
                    Text("Anyone with the link on this Wi-Fi can send files up to 64 MiB, text or links from a browser. You approve each request.")
                    Text("Link duration")
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        listOf(5, 10, 30, 60).forEach { m ->
                            FilterChip(selected = m == minutes, onClick = { minutes = m }, label = { Text("${m}m") })
                        }
                    }
                } else {
                    Image(remember(url) { qrBitmap(url).asImageBitmap() }, "Scan to send",
                        Modifier.size(212.dp).align(Alignment.CenterHorizontally))
                    Text("Scan with a camera on the same Wi-Fi. Keep Leven Connect running.")
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        TextButton(onClick = { TextOffers.copy(context, url) }) { Text("Copy link") }
                        TextButton(onClick = {
                            val share = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url)
                            context.startActivity(Intent.createChooser(share, "Share guest link"))
                        }) { Text("Share link") }
                    }
                }
                Text("Use trusted networks only. Local HTTP is unencrypted.", style = MaterialTheme.typography.bodySmall)
                if (error.isNotEmpty()) Text(error, color = MaterialTheme.colorScheme.error)
            }
        },
        confirmButton = {
            if (url.isEmpty()) Button(enabled = !busy, onClick = { runCommand("guest_start") }) { Text("Create link") }
            else Button(enabled = !busy, onClick = { runCommand("guest_stop") }) { Text("Stop link") }
        },
        dismissButton = { TextButton(onClick = { open = false }) { Text(if (url.isEmpty()) "Cancel" else "Hide") } },
    )
}

