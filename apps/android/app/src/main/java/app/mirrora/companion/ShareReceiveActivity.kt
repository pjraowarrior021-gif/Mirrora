package app.mirrora.companion

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.appcompat.app.AppCompatActivity

/**
 * Android share-sheet target ("Send to PC").
 * Accepts shared text, links, or SAF/content:// file URIs without requesting broad storage access,
 * and routes them to MainActivity with explicit user confirmation when not yet connected.
 */
class ShareReceiveActivity : AppCompatActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val forward = Intent(this, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        }

        when (intent?.action) {
            Intent.ACTION_SEND -> {
                val text = intent.getStringExtra(Intent.EXTRA_TEXT)
                val streamUri: Uri? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableExtra(Intent.EXTRA_STREAM)
                }
                if (!text.isNullOrBlank()) {
                    forward.putExtra(EXTRA_SHARED_TEXT, text)
                }
                if (streamUri != null) {
                    forward.putExtra(EXTRA_SHARED_URI, streamUri.toString())
                    forward.putExtra(EXTRA_SHARED_MIME, intent.type ?: "application/octet-stream")
                    forward.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
            }
        }

        startActivity(forward)
        finish()
    }

    companion object {
        const val EXTRA_SHARED_TEXT = "app.mirrora.companion.EXTRA_SHARED_TEXT"
        const val EXTRA_SHARED_URI = "app.mirrora.companion.EXTRA_SHARED_URI"
        const val EXTRA_SHARED_MIME = "app.mirrora.companion.EXTRA_SHARED_MIME"
    }
}
