package app.mirrora.companion

import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID
import javax.crypto.SecretKey

/**
 * Local persistent store backed by SharedPreferences with AES-256-GCM encryption
 * (key stored in Android Keystore) for sensitive fields such as clipboard history
 * and paired peer records.
 */
class LocalStore(
    context: Context,
    private val storageKey: SecretKey,
) {
    private val prefs: SharedPreferences = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    data class PairedPeer(
        val deviceId: String,
        val name: String,
        val platform: String,
        val fingerprint: String,
        val host: String,
        val port: Int,
        val pairedAtMs: Long,
        val clipboardSync: Boolean = false,
        val autoReconnect: Boolean = true,
        val alias: String? = null,
    ) {
        fun displayName(): String = alias?.trim()?.takeIf { it.isNotEmpty() } ?: name
    }

    data class ClipboardItem(
        val id: String,
        val text: String,
        val direction: String, // "sent" | "received" | "local"
        val peerName: String,
        val ts: Long,
    )

    data class AuditEvent(
        val id: String,
        val ts: Long,
        val category: String,
        val severity: String, // "info" | "warning" | "critical"
        val action: String,
        val detail: String,
    )

    // ---- Device Identity Metadata ----

    fun getOrCreateDeviceId(): String {
        val existing = prefs.getString(KEY_DEVICE_ID, null)
        if (!existing.isNullOrBlank()) return existing
        val created = "android-${UUID.randomUUID()}"
        prefs.edit().putString(KEY_DEVICE_ID, created).apply()
        return created
    }

    fun getDeviceName(): String {
        val saved = prefs.getString(KEY_DEVICE_NAME, null)
        if (!saved.isNullOrBlank()) return saved
        return "${Build.MANUFACTURER} ${Build.MODEL}".trim().take(64).ifBlank { "Android Device" }
    }

    fun setDeviceName(name: String) {
        val clean = LinkProtocol.validatePeerText(name, 64)
            ?: throw IllegalArgumentException("Device name must be 1–64 printable characters.")
        prefs.edit().putString(KEY_DEVICE_NAME, clean).apply()
    }

    // ---- Preferences / Feature Toggles (matched to desktop Settings) ----

    var themeMode: String
        get() = prefs.getString(KEY_THEME_MODE, "dark").let { if (it == "light") "light" else "dark" }
        set(value) = prefs.edit().putString(KEY_THEME_MODE, if (value == "light") "light" else "dark").apply()

    var clipboardSyncEnabled: Boolean
        get() = prefs.getBoolean(KEY_CLIPBOARD_SYNC, false)
        set(value) = prefs.edit().putBoolean(KEY_CLIPBOARD_SYNC, value).apply()

    var clipboardAutoCopy: Boolean
        get() = prefs.getBoolean(KEY_CLIPBOARD_AUTO_COPY, false)
        set(value) = prefs.edit().putBoolean(KEY_CLIPBOARD_AUTO_COPY, value).apply()

    var autoReconnectEnabled: Boolean
        get() = prefs.getBoolean(KEY_AUTO_RECONNECT, true)
        set(value) = prefs.edit().putBoolean(KEY_AUTO_RECONNECT, value).apply()

    var lowResourceMode: Boolean
        get() = prefs.getBoolean(KEY_LOW_RESOURCE, false)
        set(value) = prefs.edit().putBoolean(KEY_LOW_RESOURCE, value).apply()

    var reduceMotion: Boolean
        get() = prefs.getBoolean(KEY_REDUCE_MOTION, false)
        set(value) = prefs.edit().putBoolean(KEY_REDUCE_MOTION, value).apply()

    var auditRetentionDays: Int
        get() = prefs.getInt(KEY_AUDIT_RETENTION_DAYS, 30).coerceIn(1, 365)
        set(value) = prefs.edit().putInt(KEY_AUDIT_RETENTION_DAYS, value.coerceIn(1, 365)).apply()

    var keepAliveInBackground: Boolean
        get() = prefs.getBoolean(KEY_KEEP_ALIVE_BG, true)
        set(value) = prefs.edit().putBoolean(KEY_KEEP_ALIVE_BG, value).apply()

    // ---- Privacy Lock PIN ----

    fun hasPin(): Boolean = !prefs.getString(KEY_PIN_HASH, null).isNullOrBlank()

    fun getPinHash(): String? = prefs.getString(KEY_PIN_HASH, null)

    fun setPin(rawPin: String) {
        val hash = SecurityUtils.hashPin(rawPin)
        prefs.edit().putString(KEY_PIN_HASH, hash).apply()
    }

    fun clearPin() {
        prefs.edit().remove(KEY_PIN_HASH).apply()
    }

    var isPrivacyLocked: Boolean
        get() = prefs.getBoolean(KEY_PRIVACY_LOCKED, false)
        set(value) = prefs.edit().putBoolean(KEY_PRIVACY_LOCKED, value).apply()

    // ---- Paired Peers (encrypted at rest) ----

    fun getPairedPeers(): List<PairedPeer> {
        val raw = prefs.getString(KEY_PAIRED_PEERS, null) ?: return emptyList()
        val jsonStr = SecurityUtils.AesGcmBox.decrypt(storageKey, raw) ?: return emptyList()
        return try {
            val arr = JSONArray(jsonStr)
            val list = ArrayList<PairedPeer>(arr.length())
            for (i in 0 until arr.length()) {
                val obj = arr.getJSONObject(i)
                val alias = if (obj.has("alias") && !obj.isNull("alias")) obj.optString("alias", "").ifBlank { null } else null
                list.add(
                    PairedPeer(
                        deviceId = obj.getString("deviceId"),
                        name = obj.optString("name", "MIRRORA PC"),
                        platform = obj.optString("platform", "windows"),
                        fingerprint = obj.getString("fingerprint"),
                        host = obj.getString("host"),
                        port = obj.optInt("port", LinkProtocol.LINK_PORT),
                        pairedAtMs = obj.optLong("pairedAtMs", 0L),
                        clipboardSync = obj.optBoolean("clipboardSync", false),
                        autoReconnect = obj.optBoolean("autoReconnect", true),
                        alias = alias,
                    ),
                )
            }
            list.sortedByDescending { it.pairedAtMs }
        } catch (_: Exception) {
            emptyList()
        }
    }

    fun savePairedPeer(peer: PairedPeer) {
        val peers = getPairedPeers().toMutableList()
        val existing = peers.firstOrNull { it.deviceId == peer.deviceId }
        val merged = if (existing != null) {
            peer.copy(
                alias = peer.alias ?: existing.alias,
                clipboardSync = existing.clipboardSync || peer.clipboardSync,
                autoReconnect = existing.autoReconnect,
            )
        } else {
            peer
        }
        peers.removeAll { it.deviceId == peer.deviceId }
        peers.add(0, merged)
        persistPeers(peers.take(MAX_PEERS))
    }

    fun setPeerClipboardSync(deviceId: String, enabled: Boolean) {
        val updated = getPairedPeers().map {
            if (it.deviceId == deviceId) it.copy(clipboardSync = enabled) else it
        }
        persistPeers(updated)
    }

    fun setPeerAutoReconnect(deviceId: String, enabled: Boolean) {
        val updated = getPairedPeers().map {
            if (it.deviceId == deviceId) it.copy(autoReconnect = enabled) else it
        }
        persistPeers(updated)
    }

    fun setPeerAlias(deviceId: String, rawAlias: String?) {
        val clean = rawAlias?.trim()?.takeIf { it.isNotEmpty() }?.take(64)
        val updated = getPairedPeers().map {
            if (it.deviceId == deviceId) it.copy(alias = clean) else it
        }
        persistPeers(updated)
    }

    fun removePairedPeer(deviceId: String) {
        val updated = getPairedPeers().filterNot { it.deviceId == deviceId }
        persistPeers(updated)
    }

    private fun persistPeers(peers: List<PairedPeer>) {
        val arr = JSONArray()
        for (p in peers) {
            arr.put(
                JSONObject().apply {
                    put("deviceId", p.deviceId)
                    put("name", p.name)
                    put("platform", p.platform)
                    put("fingerprint", p.fingerprint)
                    put("host", p.host)
                    put("port", p.port)
                    put("pairedAtMs", p.pairedAtMs)
                    put("clipboardSync", p.clipboardSync)
                    put("autoReconnect", p.autoReconnect)
                    if (p.alias != null) put("alias", p.alias) else put("alias", JSONObject.NULL)
                },
            )
        }
        val encrypted = SecurityUtils.AesGcmBox.encrypt(storageKey, arr.toString())
        prefs.edit().putString(KEY_PAIRED_PEERS, encrypted).apply()
    }

    // ---- Clipboard History (encrypted at rest) ----

    fun getClipboardHistory(): List<ClipboardItem> {
        val raw = prefs.getString(KEY_CLIPBOARD_HISTORY, null) ?: return emptyList()
        val jsonStr = SecurityUtils.AesGcmBox.decrypt(storageKey, raw) ?: return emptyList()
        return try {
            val arr = JSONArray(jsonStr)
            val list = ArrayList<ClipboardItem>(arr.length())
            for (i in 0 until arr.length()) {
                val obj = arr.getJSONObject(i)
                list.add(
                    ClipboardItem(
                        id = obj.getString("id"),
                        text = obj.getString("text"),
                        direction = obj.optString("direction", "local"),
                        peerName = obj.optString("peerName", "This phone"),
                        ts = obj.optLong("ts", 0L),
                    ),
                )
            }
            list.sortedByDescending { it.ts }
        } catch (_: Exception) {
            emptyList()
        }
    }

    fun addClipboardItem(text: String, direction: String, peerName: String): ClipboardItem {
        val item = ClipboardItem(
            id = UUID.randomUUID().toString(),
            text = text,
            direction = direction,
            peerName = peerName,
            ts = System.currentTimeMillis(),
        )
        val updated = (listOf(item) + getClipboardHistory()).take(MAX_CLIPBOARD_HISTORY)
        persistClipboard(updated)
        return item
    }

    fun deleteClipboardItem(id: String) {
        persistClipboard(getClipboardHistory().filterNot { it.id == id })
    }

    fun clearClipboardHistory() {
        prefs.edit().remove(KEY_CLIPBOARD_HISTORY).apply()
    }

    private fun persistClipboard(items: List<ClipboardItem>) {
        val arr = JSONArray()
        for (c in items) {
            arr.put(
                JSONObject().apply {
                    put("id", c.id)
                    put("text", c.text)
                    put("direction", c.direction)
                    put("peerName", c.peerName)
                    put("ts", c.ts)
                },
            )
        }
        val encrypted = SecurityUtils.AesGcmBox.encrypt(storageKey, arr.toString())
        prefs.edit().putString(KEY_CLIPBOARD_HISTORY, encrypted).apply()
    }

    // ---- Audit Log (with retention pruning & JSON export) ----

    fun getAuditLog(): List<AuditEvent> {
        val raw = prefs.getString(KEY_AUDIT_LOG, null) ?: return emptyList()
        val cutoff = System.currentTimeMillis() - (auditRetentionDays.toLong() * 86_400_000L)
        return try {
            val arr = JSONArray(raw)
            val list = ArrayList<AuditEvent>(arr.length())
            for (i in 0 until arr.length()) {
                val obj = arr.getJSONObject(i)
                val ts = obj.optLong("ts", 0L)
                if (ts < cutoff) continue
                list.add(
                    AuditEvent(
                        id = obj.getString("id"),
                        ts = ts,
                        category = obj.optString("category", "app"),
                        severity = obj.optString("severity", "info"),
                        action = obj.optString("action", ""),
                        detail = obj.optString("detail", ""),
                    ),
                )
            }
            list.sortedByDescending { it.ts }
        } catch (_: Exception) {
            emptyList()
        }
    }

    fun logAudit(category: String, severity: String, action: String, detail: String) {
        val entry = AuditEvent(
            id = UUID.randomUUID().toString(),
            ts = System.currentTimeMillis(),
            category = category,
            severity = severity,
            action = action,
            detail = detail,
        )
        val updated = (listOf(entry) + getAuditLog()).take(MAX_AUDIT_EVENTS)
        val arr = JSONArray()
        for (e in updated) {
            arr.put(
                JSONObject().apply {
                    put("id", e.id)
                    put("ts", e.ts)
                    put("category", e.category)
                    put("severity", e.severity)
                    put("action", e.action)
                    put("detail", e.detail)
                },
            )
        }
        prefs.edit().putString(KEY_AUDIT_LOG, arr.toString()).apply()
    }

    fun exportAuditJson(): String {
        val arr = JSONArray()
        for (e in getAuditLog()) {
            arr.put(
                JSONObject().apply {
                    put("id", e.id)
                    put("ts", e.ts)
                    put("category", e.category)
                    put("severity", e.severity)
                    put("action", e.action)
                    put("detail", e.detail)
                },
            )
        }
        return arr.toString(2)
    }

    fun clearAuditLog() {
        prefs.edit().remove(KEY_AUDIT_LOG).apply()
    }

    companion object {
        private const val PREFS_NAME = "mirrora_companion_secure"
        private const val KEY_DEVICE_ID = "device_id"
        private const val KEY_DEVICE_NAME = "device_name"
        private const val KEY_THEME_MODE = "theme_mode"
        private const val KEY_CLIPBOARD_SYNC = "clipboard_sync_enabled"
        private const val KEY_CLIPBOARD_AUTO_COPY = "clipboard_auto_copy"
        private const val KEY_AUTO_RECONNECT = "auto_reconnect_enabled"
        private const val KEY_LOW_RESOURCE = "low_resource_mode"
        private const val KEY_REDUCE_MOTION = "reduce_motion"
        private const val KEY_AUDIT_RETENTION_DAYS = "audit_retention_days"
        private const val KEY_KEEP_ALIVE_BG = "keep_alive_background"
        private const val KEY_PIN_HASH = "privacy_pin_hash"
        private const val KEY_PRIVACY_LOCKED = "privacy_locked"
        private const val KEY_PAIRED_PEERS = "paired_peers_enc"
        private const val KEY_CLIPBOARD_HISTORY = "clipboard_history_enc"
        private const val KEY_AUDIT_LOG = "audit_log"
        private const val MAX_PEERS = 20
        private const val MAX_CLIPBOARD_HISTORY = 80
        private const val MAX_AUDIT_EVENTS = 150
    }
}
