package dev.zimaconnect

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import org.json.JSONObject

/** The catalogue is bundled. No request or account is needed to choose a connection. */
@Composable
internal fun ConnectionOptions(show: () -> Unit, enter: () -> Unit, join: () -> Unit) {
    val context = LocalContext.current
    val plans = remember {
        context.assets.open("connection-plans.json").bufferedReader().use { JSONObject(it.readText()) }
    }
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        val direct = plans.getJSONObject("direct")
        Text(direct.getString("title"), style = MaterialTheme.typography.titleMedium)
        Text(direct.getString("detail"), style = MaterialTheme.typography.bodyMedium)
        Button(onClick = enter, modifier = Modifier.fillMaxWidth()) { Text("Scan or enter code") }
        OutlinedButton(onClick = show, modifier = Modifier.fillMaxWidth()) { Text("Show my code") }
        val server = plans.getJSONObject("selfHosted")
        Surface(shape = MaterialTheme.shapes.medium, color = MaterialTheme.colorScheme.surfaceVariant) {
            Column(Modifier.fillMaxWidth().clickable(onClick = join).padding(14.dp)) {
                Text(server.getString("title"), style = MaterialTheme.typography.titleSmall)
                Text(server.getString("detail"), style = MaterialTheme.typography.bodySmall)
                Spacer(Modifier.height(6.dp))
                Text("Join server →", color = MaterialTheme.colorScheme.primary)
            }
        }
        val cloud = plans.getJSONObject("managed")
        Text(cloud.getString("title") + " · Coming soon", style = MaterialTheme.typography.titleSmall)
        Text(cloud.getString("detail") + " Planned price: $" + cloud.getInt("monthlyUsd") + "/month.",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
