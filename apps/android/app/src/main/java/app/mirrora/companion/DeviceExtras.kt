package app.mirrora.companion

import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.Ringtone
import android.media.RingtoneManager
import android.os.BatteryManager
import org.json.JSONObject

/**
 * Battery telemetry and explicit "Ring my phone" helper for MIRRORA Link (M7).
 */
object DeviceExtras {

    @Volatile
    private var activeRingtone: Ringtone? = null

    fun batteryStatusFrame(context: Context, appVersion: String): JSONObject {
        val intent = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val level = intent?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
        val scale = intent?.getIntExtra(BatteryManager.EXTRA_SCALE, -1) ?: -1
        val pct = if (level >= 0 && scale > 0) (level * 100) / scale else null
        val status = intent?.getIntExtra(BatteryManager.EXTRA_STATUS, -1) ?: -1
        val charging = status == BatteryManager.BATTERY_STATUS_CHARGING ||
            status == BatteryManager.BATTERY_STATUS_FULL
        return JSONObject().apply {
            put("type", "device_status")
            if (pct != null) put("battery_pct", pct) else put("battery_pct", JSONObject.NULL)
            put("charging", charging)
            put("platform", "android")
            put("app_version", appVersion)
        }
    }

    fun startRing(context: Context) {
        stopRing()
        val uri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
            ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE)
            ?: return
        val r = RingtoneManager.getRingtone(context, uri)
        activeRingtone = r
        r?.play()
    }

    fun stopRing() {
        try {
            activeRingtone?.stop()
        } catch (_: Exception) {
        }
        activeRingtone = null
    }
}
