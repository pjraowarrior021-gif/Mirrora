package app.mirrora.companion

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.widget.Button
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import java.net.Inet4Address
import java.net.NetworkInterface

class MainActivity : AppCompatActivity() {

    private lateinit var ipText: TextView
    private lateinit var deviceText: TextView
    private var currentIp: String? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        ipText = findViewById(R.id.ipText)
        deviceText = findViewById(R.id.deviceText)

        findViewById<Button>(R.id.copyIpBtn).setOnClickListener {
            val ip = currentIp
            if (ip == null) {
                Toast.makeText(this, "No local Wi-Fi IP detected.", Toast.LENGTH_SHORT).show()
                return@setOnClickListener
            }
            val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            cm.setPrimaryClip(ClipData.newPlainText("MIRRORA IP", ip))
            Toast.makeText(this, "Copied $ip", Toast.LENGTH_SHORT).show()
        }

        findViewById<Button>(R.id.refreshBtn).setOnClickListener { refreshNetwork() }

        findViewById<Button>(R.id.devOptionsBtn).setOnClickListener {
            openSettingsIntent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        }

        findViewById<Button>(R.id.aboutPhoneBtn).setOnClickListener {
            openSettingsIntent(Settings.ACTION_DEVICE_INFO_SETTINGS)
        }

        deviceText.text = "${Build.MANUFACTURER} ${Build.MODEL} · Android ${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT})"
        refreshNetwork()
    }

    override fun onResume() {
        super.onResume()
        refreshNetwork()
    }

    private fun refreshNetwork() {
        currentIp = findLocalIpv4()
        ipText.text = currentIp ?: "Not on local Wi-Fi"
    }

    private fun findLocalIpv4(): String? {
        return try {
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return null
            for (iface in interfaces) {
                if (!iface.isUp || iface.isLoopback) continue
                for (addr in iface.inetAddresses) {
                    if (addr is Inet4Address && !addr.isLoopbackAddress && addr.isSiteLocalAddress) {
                        return addr.hostAddress
                    }
                }
            }
            null
        } catch (_: Exception) {
            null
        }
    }

    private fun openSettingsIntent(action: String) {
        try {
            startActivity(Intent(action))
        } catch (_: Exception) {
            startActivity(Intent(Settings.ACTION_SETTINGS))
        }
    }
}
