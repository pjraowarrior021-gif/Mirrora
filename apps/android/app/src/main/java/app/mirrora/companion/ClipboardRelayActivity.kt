package app.mirrora.companion

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity

/**
 * Brief foreground activity launched by [ClipboardTileService].
 * Reads the clipboard strictly on window focus gain (respecting Android 10+ background restrictions)
 * and forwards the text to MainActivity for transmission over the pinned TLS 1.3 Link.
 */
class ClipboardRelayActivity : AppCompatActivity() {

    private var dispatched = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus || dispatched) return
        dispatched = true

        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        val clip = cm?.primaryClip
        val text = clip?.getItemAt(0)?.coerceToText(this)?.toString().orEmpty()
        if (text.isBlank()) {
            Toast.makeText(this, "Clipboard is empty.", Toast.LENGTH_SHORT).show()
            finish()
            return
        }

        val sendIntent = Intent(this, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            putExtra(ShareReceiveActivity.EXTRA_SHARED_TEXT, text)
            putExtra(EXTRA_FROM_CLIPBOARD_TILE, true)
        }
        startActivity(sendIntent)
        finish()
    }

    companion object {
        const val EXTRA_FROM_CLIPBOARD_TILE = "app.mirrora.companion.EXTRA_FROM_CLIPBOARD_TILE"
    }
}
