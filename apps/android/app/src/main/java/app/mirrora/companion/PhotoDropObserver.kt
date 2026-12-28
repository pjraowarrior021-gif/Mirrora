package app.mirrora.companion

import android.content.ContentResolver
import android.database.ContentObserver
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore

/**
 * Opt-in photo drop watcher using MediaStore ContentObserver (no broad MANAGE_EXTERNAL_STORAGE).
 * Emits newly added image URIs only when explicitly enabled by the user and Privacy Lock is off.
 */
class PhotoDropObserver(
    private val resolver: ContentResolver,
    private val isEnabled: () -> Boolean,
    private val isLocked: () -> Boolean,
    private val onNewPhoto: (Uri) -> Unit,
) : ContentObserver(Handler(Looper.getMainLooper())) {

    @Volatile
    private var lastSeenId: Long = -1L

    fun start() {
        lastSeenId = queryLatestImageId()
        resolver.registerContentObserver(
            MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
            true,
            this,
        )
    }

    fun stop() {
        resolver.unregisterContentObserver(this)
    }

    override fun onChange(selfChange: Boolean, uri: Uri?) {
        super.onChange(selfChange, uri)
        if (!isEnabled() || isLocked()) return
        val latest = queryLatestImageId()
        if (latest > 0L && latest != lastSeenId) {
            lastSeenId = latest
            val photoUri = Uri.withAppendedPath(
                MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                latest.toString(),
            )
            onNewPhoto(photoUri)
        }
    }

    private fun queryLatestImageId(): Long {
        val projection = arrayOf(MediaStore.Images.Media._ID)
        return try {
            resolver.query(
                MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                projection,
                null,
                null,
                "${MediaStore.Images.Media.DATE_ADDED} DESC",
            )?.use { cursor ->
                if (cursor.moveToFirst()) cursor.getLong(0) else -1L
            } ?: -1L
        } catch (_: SecurityException) {
            -1L
        }
    }
}
