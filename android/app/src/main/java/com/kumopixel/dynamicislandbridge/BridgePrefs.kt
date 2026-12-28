package com.kumopixel.dynamicislandbridge

import android.content.Context
import android.content.SharedPreferences

class BridgePrefs(context: Context) {
    private val prefs: SharedPreferences =
        context.getSharedPreferences("dynamic_island_bridge", Context.MODE_PRIVATE)

    var enabled: Boolean
        get() = prefs.getBoolean("enabled", true)
        set(value) = prefs.edit().putBoolean("enabled", value).apply()

    var host: String
        get() = prefs.getString("host", "") ?: ""
        set(value) = prefs.edit().putString("host", value.trim()).apply()

    var port: Int
        get() = prefs.getInt("port", 19420)
        set(value) = prefs.edit().putInt("port", value.coerceIn(1024, 65535)).apply()

    var token: String
        get() = prefs.getString("token", "") ?: ""
        set(value) = prefs.edit().putString("token", value.trim()).apply()

    var skipDesktopIm: Boolean
        get() = prefs.getBoolean("skip_desktop_im", true)
        set(value) = prefs.edit().putBoolean("skip_desktop_im", value).apply()

    var directSmsEnabled: Boolean
        get() = prefs.getBoolean("direct_sms_enabled", true)
        set(value) = prefs.edit().putBoolean("direct_sms_enabled", value).apply()

    var syncBattery: Boolean
        get() = prefs.getBoolean("sync_battery", true)
        set(value) = prefs.edit().putBoolean("sync_battery", value).apply()

    var excludedPackages: Set<String>
        get() = prefs.getStringSet("excluded_packages", emptySet())?.toSet() ?: emptySet()
        set(value) = prefs.edit().putStringSet("excluded_packages", HashSet(value)).apply()

    fun isConfigured(): Boolean = host.isNotBlank() && token.isNotBlank()

    fun isPackageExcluded(pkg: String): Boolean {
        if (pkg == "com.kumopixel.dynamicislandbridge" || pkg == "android" || pkg == "com.android.systemui") {
            return true
        }
        if (skipDesktopIm && pkg in DESKTOP_IM_PACKAGES) {
            return true
        }
        return pkg in excludedPackages
    }

    companion object {
        val DESKTOP_IM_PACKAGES = setOf(
            "com.tencent.mm",
            "com.tencent.mobileqq",
            "com.tencent.tim",
            "com.tencent.qqlite"
        )
    }
}
