package dev.zimaconnect

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat

class MainActivity : ComponentActivity() {
    private var sharedText by mutableStateOf<String?>(null)
    private var shared by mutableStateOf<List<Uri>>(emptyList())

    private val askNotifications =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { /* optional */ }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        appearance = getSharedPreferences("zc", MODE_PRIVATE).getString("appearance", "System") ?: "System"
        handleIntent(intent)

        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            askNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
        }

        setContent {
            ZimaTheme {
                App(shared, sharedText) { shared = emptyList(); sharedText = null; setIntent(Intent()) }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    override fun onStart() {
        super.onStart()
        AppModel.setVisible(true)
    }

    override fun onStop() {
        AppModel.setVisible(false)
        super.onStop()
    }

    override fun onResume() {
        super.onResume()
        Ringer.stop(this) // opening the app silences "find my phone"
    }

    /** Files shared to Leven Connect from other apps (gallery, files, …). */
    private fun handleIntent(intent: Intent?) {
        if (intent?.getBooleanExtra("ask_screen", false) == true) {
            intent.removeExtra("ask_screen")
            ScreenAsk.pending = true
        }
        when (intent?.action) {
            Intent.ACTION_SEND -> {
                @Suppress("DEPRECATION")
                val uri = if (Build.VERSION.SDK_INT >= 33) {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM)
                }
                shared = listOfNotNull(uri?.takeIf { it.scheme == "content" && it.authority != "$packageName.files" })
                sharedText = if (shared.isEmpty()) intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()?.takeIf { it.isNotBlank() } else null
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                @Suppress("DEPRECATION")
                val uris = if (Build.VERSION.SDK_INT >= 33) {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
                }
                sharedText = null
                shared = uris.orEmpty().filter { it.scheme == "content" && it.authority != "$packageName.files" }
            }
        }
    }
}
