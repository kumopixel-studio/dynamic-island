package com.kumopixel.dynamicislandbridge

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.provider.Telephony
import org.json.JSONObject
import java.util.concurrent.Executors

/**
 * Direct SMS broadcast receiver to bypass Android 15 / Xiaomi HyperOS
 * sensitive-notification OTP redaction on NotificationListenerService.
 */
class SmsReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context?, intent: Intent?) {
        if (context == null || intent?.action != Telephony.Sms.Intents.SMS_RECEIVED_ACTION) {
            return
        }

        val prefs = BridgePrefs(context)
        if (!prefs.enabled || !prefs.directSmsEnabled || !prefs.isConfigured()) {
            return
        }

        val messages = Telephony.Sms.Intents.getMessagesFromIntent(intent)
        if (messages.isNullOrEmpty()) return

        val sender = messages[0].displayOriginatingAddress?.trim().orEmpty().ifBlank { "短信" }
        val body = messages.joinToString("") { it.displayMessageBody.orEmpty() }.trim()
        if (body.isEmpty()) return

        if (!LanClient.shouldForward("sms|$sender|$body", 4000L)) return
        LanClient.markDirectSmsSent()

        val battery = if (prefs.syncBattery) IslandNotificationListener.readBattery(context) else null
        val payload = JSONObject().apply {
            put("token", prefs.token)
            put("package", "com.android.mms")
            put("app", "短信")
            put("title", sender)
            put("body", body)
            put("source", "phone")
            put("priority", "high")
            if (battery != null) {
                put("device", LanClient.deviceName())
                put("battery", battery.first)
                put("charging", battery.second)
            }
        }

        val host = prefs.host
        val port = prefs.port
        val token = prefs.token
        val pending = goAsync()
        executor.execute {
            try {
                LanClient.postJson(host, port, "/v1/notify", token, payload)
            } finally {
                pending.finish()
            }
        }
    }

    companion object {
        private val executor = Executors.newSingleThreadExecutor()
    }
}
