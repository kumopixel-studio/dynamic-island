package com.kumopixel.dynamicislandbridge

import android.app.Notification
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.BatteryManager
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import org.json.JSONObject
import java.util.concurrent.Executors

class IslandNotificationListener : NotificationListenerService() {
    private val executor = Executors.newSingleThreadExecutor()
    private var lastBatterySentAt = 0L

    override fun onListenerConnected() {
        super.onListenerConnected()
        pushBatteryStatus(force = true)
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        sbn ?: return
        val prefs = BridgePrefs(this)
        if (!prefs.enabled || !prefs.isConfigured()) return

        val pkg = sbn.packageName ?: return
        if (prefs.isPackageExcluded(pkg)) return

        val notification = sbn.notification ?: return
        val isCall = notification.category == Notification.CATEGORY_CALL
        val isOngoing = (notification.flags and Notification.FLAG_ONGOING_EVENT) != 0
        val isSummary = (notification.flags and Notification.FLAG_GROUP_SUMMARY) != 0
        if ((isOngoing && !isCall) || isSummary) return

        val extras = notification.extras ?: return
        val title = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString()?.trim().orEmpty()
        val bigText = extras.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()?.trim().orEmpty()
        val normalText = extras.getCharSequence(Notification.EXTRA_TEXT)?.toString()?.trim().orEmpty()
        val body = if (bigText.isNotEmpty()) bigText else normalText
        if (title.isEmpty() && body.isEmpty()) return

        if (pkg in SMS_PACKAGES && prefs.directSmsEnabled && LanClient.wasRecentDirectSms(5000L)) {
            return
        }

        val now = System.currentTimeMillis()
        if (!LanClient.shouldForward("$pkg|$title|$body", 3000L)) return

        val appName = resolveAppLabel(pkg)
        val battery = readBattery(this)
        val payload = JSONObject().apply {
            put("token", prefs.token)
            put("package", pkg)
            put("app", appName)
            put("title", title)
            put("body", body)
            put("source", "phone")
            put("priority", if (isCall) "high" else "normal")
            if (prefs.syncBattery && battery != null) {
                put("device", LanClient.deviceName())
                put("battery", battery.first)
                put("charging", battery.second)
                lastBatterySentAt = now
            }
        }

        executor.execute {
            LanClient.postJson(prefs.host, prefs.port, "/v1/notify", prefs.token, payload)
        }
    }

    private fun pushBatteryStatus(force: Boolean) {
        val prefs = BridgePrefs(this)
        if (!prefs.enabled || !prefs.syncBattery || !prefs.isConfigured()) return
        val now = System.currentTimeMillis()
        if (!force && now - lastBatterySentAt < 60_000L) return
        val battery = readBattery(this) ?: return
        lastBatterySentAt = now

        val payload = JSONObject().apply {
            put("token", prefs.token)
            put("device", LanClient.deviceName())
            put("battery", battery.first)
            put("charging", battery.second)
        }
        executor.execute {
            LanClient.postJson(prefs.host, prefs.port, "/v1/status", prefs.token, payload)
        }
    }

    private fun resolveAppLabel(pkg: String): String = try {
        val pm = packageManager
        val ai = pm.getApplicationInfo(pkg, 0)
        pm.getApplicationLabel(ai).toString().ifBlank { pkg }
    } catch (_: Exception) {
        pkg
    }

    override fun onDestroy() {
        executor.shutdownNow()
        super.onDestroy()
    }

    companion object {
        private val SMS_PACKAGES = setOf(
            "com.android.mms",
            "com.miui.mms",
            "com.google.android.apps.messaging",
            "com.samsung.android.messaging",
            "com.huawei.message",
            "com.hihonor.mms"
        )

        fun readBattery(context: Context): Pair<Int, Boolean>? {
            return try {
                val intent = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
                    ?: return null
                val level = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
                val scale = intent.getIntExtra(BatteryManager.EXTRA_SCALE, 100).coerceAtLeast(1)
                if (level < 0) return null
                val pct = ((level * 100f) / scale).toInt().coerceIn(0, 100)
                val status = intent.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
                val charging = status == BatteryManager.BATTERY_STATUS_CHARGING ||
                    status == BatteryManager.BATTERY_STATUS_FULL
                pct to charging
            } catch (_: Exception) {
                null
            }
        }
    }
}
