package app.mirrora.companion

import android.app.Notification
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import org.json.JSONObject

/**
 * Opt-in notification mirror service.
 *
 * Security rules:
 * - Strictly allow-listed per package name (default empty = nothing sent).
 * - Drops all events immediately while Privacy Lock is engaged.
 * - Never writes notification titles or text contents to logs or disk.
 * - Respects Android visibility flags: sensitive/secret notifications set `redacted = true` and
 *   omit body text.
 */
class MirroraNotificationListener : NotificationListenerService() {

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        if (sbn == null) return
        val store = LocalStore(applicationContext, MirroraKeyStore.getOrCreateStorageKey())
        if (store.isPrivacyLocked) return
        val pkg = sbn.packageName ?: return
        if (pkg == packageName) return

        val allowed = allowListProvider?.invoke() ?: return
        if (pkg !in allowed) return

        val notification = sbn.notification ?: return
        if ((notification.flags and Notification.FLAG_ONGOING_EVENT) != 0) return

        val extras = notification.extras
        val isRedacted = notification.visibility == Notification.VISIBILITY_SECRET ||
            notification.visibility == Notification.VISIBILITY_PRIVATE
        val appName = try {
            val ai = packageManager.getApplicationInfo(pkg, 0)
            packageManager.getApplicationLabel(ai).toString()
        } catch (_: Exception) {
            pkg
        }
        val title = if (isRedacted) {
            appName
        } else {
            extras.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty().take(120)
        }
        val text = if (isRedacted) {
            ""
        } else {
            extras.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
                .take(LinkProtocol.MAX_NOTIFICATION_TEXT_BYTES)
        }

        val frame = JSONObject().apply {
            put("type", "notification")
            put("id", sbn.key ?: "${pkg}_${sbn.id}")
            put("package_name", pkg)
            put("app_name", appName.take(80))
            put("title", title)
            put("text", text)
            put("timestamp", sbn.postTime)
            put("redacted", isRedacted)
        }
        sender?.invoke(frame)
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification?) {
        if (sbn == null) return
        val id = sbn.key ?: return
        val frame = JSONObject().apply {
            put("type", "notification_dismiss")
            put("id", id)
        }
        sender?.invoke(frame)
    }

    companion object {
        @Volatile
        var allowListProvider: (() -> Set<String>)? = null

        @Volatile
        var sender: ((JSONObject) -> Unit)? = null
    }
}
