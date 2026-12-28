package com.kumopixel.dynamicislandbridge

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.text.InputFilter
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast
import org.json.JSONObject
import java.util.concurrent.Executors

class MainActivity : Activity() {
    private lateinit var prefs: BridgePrefs
    private lateinit var permBadge: TextView
    private lateinit var smsBadge: TextView
    private lateinit var statusText: TextView
    private lateinit var hostInput: EditText
    private lateinit var portInput: EditText
    private lateinit var tokenInput: EditText
    private lateinit var blockedSummary: TextView
    private val worker = Executors.newSingleThreadExecutor()

    private val bgColor = Color.parseColor("#09090C")
    private val cardColor = Color.parseColor("#17171C")
    private val borderColor = Color.parseColor("#262830")
    private val accentColor = Color.parseColor("#38BDF8")
    private val greenColor = Color.parseColor("#30D158")
    private val amberColor = Color.parseColor("#F59E0B")
    private val textPrimary = Color.parseColor("#F8FAFC")
    private val textMuted = Color.parseColor("#94A3B8")

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        prefs = BridgePrefs(this)
        setContentView(buildUi())
    }

    override fun onResume() {
        super.onResume()
        refreshPermissionBadges()
        refreshBlockedSummary()
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_SMS_PERMISSION) {
            refreshPermissionBadges()
            val granted = grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED
            if (granted) {
                if (isXiaomiDevice()) {
                    AlertDialog.Builder(this)
                        .setTitle("短信权限已开启")
                        .setMessage("小米 HyperOS 默认会拦截验证码类短信，请再点一次「小米权限管理」→ 权限 → 短信 → 同时勾选「通知类短信 / 服务类短信」，否则银行/验证码短信可能收不到。")
                        .setPositiveButton("去设置") { _, _ -> openMiuiPermissionEditor() }
                        .setNegativeButton("稍后", null)
                        .show()
                } else {
                    Toast.makeText(this, "短信直通转发已授权", Toast.LENGTH_SHORT).show()
                }
            } else {
                Toast.makeText(this, "未授予短信权限，可点击「小米权限管理」手动开启", Toast.LENGTH_LONG).show()
            }
        }
    }

    override fun onDestroy() {
        worker.shutdownNow()
        super.onDestroy()
    }

    private fun isXiaomiDevice(): Boolean {
        val mfr = Build.MANUFACTURER?.lowercase().orEmpty()
        val brand = Build.BRAND?.lowercase().orEmpty()
        return mfr.contains("xiaomi") || mfr.contains("redmi") || mfr.contains("poco") ||
            brand.contains("xiaomi") || brand.contains("redmi") || brand.contains("poco")
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()

    private fun roundedBg(fill: Int, radiusDp: Int, strokeColor: Int = Color.TRANSPARENT): GradientDrawable {
        return GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(radiusDp).toFloat()
            setColor(fill)
            if (strokeColor != Color.TRANSPARENT) {
                setStroke(dp(1), strokeColor)
            }
        }
    }

    private fun makeCard(): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        background = roundedBg(cardColor, 18, borderColor)
        setPadding(dp(18), dp(16), dp(18), dp(16))
        layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(14) }
    }

    private fun makeButton(label: String, primary: Boolean, tintFill: Int? = null): Button = Button(this).apply {
        text = label
        isAllCaps = false
        textSize = 13.5f
        setTextColor(if (primary) bgColor else textPrimary)
        background = roundedBg(
            tintFill ?: if (primary) accentColor else Color.parseColor("#23252E"),
            12
        )
        setPadding(dp(14), dp(10), dp(14), dp(10))
        layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { topMargin = dp(9) }
    }

    private fun makeInput(hintText: String, value: String, inputTypeFlag: Int): EditText = EditText(this).apply {
        hint = hintText
        setText(value)
        setHintTextColor(textMuted)
        setTextColor(textPrimary)
        textSize = 15f
        inputType = inputTypeFlag
        background = roundedBg(Color.parseColor("#0F1014"), 10, borderColor)
        setPadding(dp(12), dp(10), dp(12), dp(10))
        layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { topMargin = dp(8) }
    }

    private fun buildUi(): View {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(bgColor)
            setPadding(dp(20), dp(28), dp(20), dp(28))
        }

        // Header
        root.addView(TextView(this).apply {
            text = "灵动岛伴侣 v0.5.0"
            textSize = 25f
            setTextColor(textPrimary)
            paint.isFakeBoldText = true
        })
        root.addView(TextView(this).apply {
            text = "局域网零云端直连 · 实时同步通知、短信验证码与电量"
            textSize = 13f
            setTextColor(textMuted)
            setPadding(0, dp(4), 0, dp(16))
        })

        // Card 1: Xiaomi HyperOS / Android 13+ Unlock Wizard
        val permCard = makeCard()
        permCard.addView(TextView(this).apply {
            text = if (isXiaomiDevice()) "小米 HyperOS 权限解锁向导" else "权限配置与解锁向导"
            textSize = 15f
            setTextColor(textPrimary)
            paint.isFakeBoldText = true
            setPadding(0, 0, 0, dp(6))
        })
        permBadge = TextView(this).apply {
            textSize = 13.5f
            paint.isFakeBoldText = true
        }
        smsBadge = TextView(this).apply {
            textSize = 13.5f
            paint.isFakeBoldText = true
            setPadding(0, dp(4), 0, dp(6))
        }
        permCard.addView(permBadge)
        permCard.addView(smsBadge)

        permCard.addView(TextView(this).apply {
            text = "如点通知使用权提示「受限制的设置 / 不可用」：\n" +
                "先点一次②触发系统提示，再点①进入应用信息 → 右上角 ⋮（或页面底部）→「允许受限制的设置」，最后回到②打开即可；" +
                "短信验证码请同时开启下方③短信直通，并在小米权限管理中允许「通知类短信」。"
            textSize = 12f
            setTextColor(textMuted)
            setLineSpacing(dp(2).toFloat(), 1f)
            setPadding(0, 0, 0, dp(4))
        })

        permCard.addView(makeButton("① 打开「应用信息」（解除受限制的设置）", false).apply {
            setOnClickListener { openAppDetails() }
        })
        permCard.addView(makeButton("② 打开「通知使用权」开关", false).apply {
            setOnClickListener {
                try {
                    startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
                } catch (_: Exception) {
                    openAppDetails()
                }
            }
        })
        permCard.addView(makeButton("③ 授权「短信直通转发」（推荐小米）", true).apply {
            setOnClickListener { requestSmsPermission() }
        })

        val permEditorLabel = if (isXiaomiDevice()) {
            "小米专属：权限管理 / 通知类短信与自启动"
        } else {
            "打开应用权限管理"
        }
        permCard.addView(
            makeButton(
                permEditorLabel,
                false,
                if (isXiaomiDevice()) Color.parseColor("#2A2418") else null
            ).apply {
                setOnClickListener { openMiuiPermissionEditor() }
            }
        )
        permCard.addView(makeButton("关闭省电限制（防后台被杀）", false).apply {
            setOnClickListener { requestIgnoreBatteryOptimization() }
        })
        permCard.addView(makeButton("小米仍打不开？查看 ADB 一键解锁命令", false).apply {
            setOnClickListener { showAdbUnlockDialog() }
        })
        root.addView(permCard)

        // Card 2: Pairing settings
        val pairCard = makeCard()
        pairCard.addView(TextView(this).apply {
            text = "电脑端配对（同 Wi-Fi）"
            textSize = 15f
            setTextColor(textPrimary)
            paint.isFakeBoldText = true
        })
        pairCard.addView(TextView(this).apply {
            text = "在 Windows 灵动岛托盘右键 → 手机同步 (Android) 查看 6 位配对码"
            textSize = 12f
            setTextColor(textMuted)
            setPadding(0, dp(3), 0, dp(6))
        })

        hostInput = makeInput("电脑局域网 IP（如 192.168.1.20）", prefs.host, InputType.TYPE_CLASS_TEXT)
        portInput = makeInput("端口（默认 19420）", prefs.port.toString(), InputType.TYPE_CLASS_NUMBER)
        tokenInput = makeInput("6 位配对码", prefs.token, InputType.TYPE_CLASS_NUMBER).apply {
            filters = arrayOf(InputFilter.LengthFilter(8))
        }
        pairCard.addView(hostInput)
        pairCard.addView(portInput)
        pairCard.addView(tokenInput)

        pairCard.addView(makeButton("自动扫描同 Wi-Fi 电脑", false).apply {
            setOnClickListener { scanLanDesktops() }
        })
        pairCard.addView(makeButton("保存并测试连接（同步电量）", true).apply {
            setOnClickListener { saveAndTestConnection() }
        })
        pairCard.addView(makeButton("发送一条测试验证码到电脑", false).apply {
            setOnClickListener { sendTestOtp() }
        })

        statusText = TextView(this).apply {
            text = "等待连接"
            textSize = 12.5f
            setTextColor(textMuted)
            gravity = Gravity.CENTER
            setPadding(0, dp(10), 0, 0)
        }
        pairCard.addView(statusText)
        root.addView(pairCard)

        // Card 3: Switches & app filter
        val optCard = makeCard()
        optCard.addView(makeSwitchRow("启用通知实时推送", prefs.enabled) { prefs.enabled = it })
        optCard.addView(makeSwitchRow("启用短信直通转发（推荐小米）", prefs.directSmsEnabled) {
            prefs.directSmsEnabled = it
        })
        optCard.addView(makeSwitchRow("跳过微信 / QQ（防电脑双弹窗）", prefs.skipDesktopIm) {
            prefs.skipDesktopIm = it
        })
        optCard.addView(makeSwitchRow("同步手机电量到灵动岛", prefs.syncBattery) {
            prefs.syncBattery = it
        })
        blockedSummary = TextView(this).apply {
            textSize = 12f
            setTextColor(textMuted)
            setPadding(0, dp(8), 0, 0)
        }
        optCard.addView(blockedSummary)
        optCard.addView(makeButton("选择额外屏蔽的应用", false).apply {
            setOnClickListener { showAppFilterDialog() }
        })
        root.addView(optCard)

        return ScrollView(this).apply {
            setBackgroundColor(bgColor)
            addView(root)
        }
    }

    private fun makeSwitchRow(label: String, initial: Boolean, onChange: (Boolean) -> Unit): Switch {
        return Switch(this).apply {
            text = label
            textSize = 14f
            setTextColor(textPrimary)
            isChecked = initial
            setPadding(0, dp(6), 0, dp(6))
            setOnCheckedChangeListener { _, checked -> onChange(checked) }
        }
    }

    private fun refreshPermissionBadges() {
        val flat = Settings.Secure.getString(contentResolver, "enabled_notification_listeners") ?: ""
        val cn = ComponentName(this, IslandNotificationListener::class.java).flattenToString()
        val notifGranted = flat.contains(cn)
        permBadge.text = if (notifGranted) {
            "● 通知监听权限：已开启"
        } else {
            "● 通知监听权限：未开启（受限设置需解锁）"
        }
        permBadge.setTextColor(if (notifGranted) greenColor else amberColor)

        val smsGranted = checkSelfPermission(Manifest.permission.RECEIVE_SMS) == PackageManager.PERMISSION_GRANTED
        smsBadge.text = if (smsGranted) {
            "● 短信直通转发：已开启（可绕过系统脱敏）"
        } else {
            "● 短信直通转发：未授权（小米强烈推荐）"
        }
        smsBadge.setTextColor(if (smsGranted) greenColor else amberColor)
    }

    private fun openAppDetails() {
        val intent = Intent(
            Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
            Uri.fromParts("package", packageName, null)
        )
        startActivity(intent)
    }

    private fun requestSmsPermission() {
        if (checkSelfPermission(Manifest.permission.RECEIVE_SMS) == PackageManager.PERMISSION_GRANTED) {
            Toast.makeText(this, "短信直通权限已开启", Toast.LENGTH_SHORT).show()
            if (isXiaomiDevice()) {
                openMiuiPermissionEditor()
            }
            return
        }
        requestPermissions(arrayOf(Manifest.permission.RECEIVE_SMS), REQ_SMS_PERMISSION)
    }

    private fun openMiuiPermissionEditor() {
        try {
            val intent = Intent("miui.intent.action.APP_PERM_EDITOR").apply {
                putExtra("extra_pkgname", packageName)
            }
            startActivity(intent)
        } catch (_: Exception) {
            openAppDetails()
        }
    }

    private fun requestIgnoreBatteryOptimization() {
        val pm = getSystemService(Context.POWER_SERVICE) as? PowerManager
        if (pm != null && pm.isIgnoringBatteryOptimizations(packageName)) {
            Toast.makeText(this, "已处于省电白名单（无限制）", Toast.LENGTH_SHORT).show()
            return
        }
        try {
            val intent = Intent(
                Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                Uri.parse("package:$packageName")
            )
            startActivity(intent)
        } catch (_: Exception) {
            try {
                startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
            } catch (_: Exception) {
                openAppDetails()
            }
        }
    }

    private fun showAdbUnlockDialog() {
        val cmd = "adb shell appops set $packageName ACCESS_RESTRICTED_SETTINGS allow\n" +
            "adb shell cmd notification allow_listener $packageName/$packageName.IslandNotificationListener"
        AlertDialog.Builder(this)
            .setTitle("ADB 一键解锁命令（无需 Root）")
            .setMessage(
                "如果当前 HyperOS 版本隐藏了右上角「允许受限制的设置」，" +
                    "连接电脑并开启 USB 调试（及 USB 调试（安全设置））后执行：\n\n$cmd\n\n" +
                    "也可以在手机上配合 Shizuku + App Ops 开启 ACCESS_RESTRICTED_SETTINGS。"
            )
            .setPositiveButton("复制命令") { _, _ ->
                val cm = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                cm?.setPrimaryClip(ClipData.newPlainText("ADB Unlock Commands", cmd))
                Toast.makeText(this, "已复制 ADB 解锁命令", Toast.LENGTH_SHORT).show()
            }
            .setNegativeButton("关闭", null)
            .show()
    }

    private fun refreshBlockedSummary() {
        val count = prefs.excludedPackages.size
        blockedSummary.text = if (count == 0) {
            "当前未额外屏蔽其他应用"
        } else {
            "已额外屏蔽 $count 个应用"
        }
    }

    private fun scanLanDesktops() {
        statusText.text = "正在扫描局域网…"
        statusText.setTextColor(textMuted)
        worker.execute {
            val hosts = LanClient.discoverDesktop()
            runOnUiThread {
                if (hosts.isEmpty()) {
                    statusText.text = "未发现电脑，请确认同一 Wi-Fi 且电脑端已开启同步"
                    statusText.setTextColor(amberColor)
                } else if (hosts.size == 1) {
                    val h = hosts[0]
                    hostInput.setText(h.ip)
                    portInput.setText(h.port.toString())
                    prefs.host = h.ip
                    prefs.port = h.port
                    statusText.text = "已发现：${h.hostName} (${h.ip}:${h.port})，请输入配对码后测试"
                    statusText.setTextColor(greenColor)
                } else {
                    val labels = hosts.map { "${it.hostName} (${it.ip}:${it.port})" }.toTypedArray()
                    AlertDialog.Builder(this)
                        .setTitle("选择电脑")
                        .setItems(labels) { _, which ->
                            val h = hosts[which]
                            hostInput.setText(h.ip)
                            portInput.setText(h.port.toString())
                            prefs.host = h.ip
                            prefs.port = h.port
                            statusText.text = "已选择：${h.hostName}"
                            statusText.setTextColor(greenColor)
                        }
                        .show()
                }
            }
        }
    }

    private fun saveInputs(): Triple<String, Int, String>? {
        val host = hostInput.text.toString().trim()
        val port = portInput.text.toString().trim().toIntOrNull() ?: 19420
        val token = tokenInput.text.toString().trim()
        if (host.isEmpty() || token.isEmpty()) {
            statusText.text = "请填写电脑 IP 与 6 位配对码"
            statusText.setTextColor(amberColor)
            return null
        }
        prefs.host = host
        prefs.port = port
        prefs.token = token
        return Triple(host, port, token)
    }

    private fun saveAndTestConnection() {
        val (host, port, token) = saveInputs() ?: return
        statusText.text = "正在连接 $host:$port …"
        statusText.setTextColor(textMuted)

        worker.execute {
            val res = LanClient.ping(host, port, token)
            if (res.isSuccess && prefs.syncBattery) {
                val battery = IslandNotificationListener.readBattery(this)
                if (battery != null) {
                    val statusPayload = JSONObject().apply {
                        put("token", token)
                        put("device", LanClient.deviceName())
                        put("battery", battery.first)
                        put("charging", battery.second)
                    }
                    LanClient.postJson(host, port, "/v1/status", token, statusPayload)
                }
            }
            runOnUiThread {
                res.onSuccess { hostName ->
                    statusText.text = "● 已连接：$hostName（电量与通知同步就绪）"
                    statusText.setTextColor(greenColor)
                }.onFailure { err ->
                    statusText.text = "连接失败：${err.message ?: "请检查网络或防火墙"}"
                    statusText.setTextColor(amberColor)
                }
            }
        }
    }

    private fun sendTestOtp() {
        val (host, port, token) = saveInputs() ?: return
        statusText.text = "正在发送测试验证码到 $host:$port …"
        statusText.setTextColor(textMuted)

        worker.execute {
            val battery = if (prefs.syncBattery) IslandNotificationListener.readBattery(this) else null
            val payload = JSONObject().apply {
                put("token", token)
                put("package", "com.android.mms")
                put("app", "短信")
                put("title", "10690000")
                put("body", "【灵动岛伴侣】连接测试成功，验证码 839204，5分钟内有效。")
                put("source", "phone")
                put("priority", "high")
                if (battery != null) {
                    put("device", LanClient.deviceName())
                    put("battery", battery.first)
                    put("charging", battery.second)
                }
            }
            val ok = LanClient.postJson(host, port, "/v1/notify", token, payload)
            runOnUiThread {
                if (ok) {
                    statusText.text = "● 测试验证码已发送，请查看电脑灵动岛！"
                    statusText.setTextColor(greenColor)
                } else {
                    statusText.text = "发送失败：请先确认配对码与防火墙（专用网络 19420）"
                    statusText.setTextColor(amberColor)
                }
            }
        }
    }

    private fun showAppFilterDialog() {
        val pm = packageManager
        val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val apps = pm.queryIntentActivities(intent, PackageManager.MATCH_ALL)
            .map { it.activityInfo.packageName to it.loadLabel(pm).toString() }
            .distinctBy { it.first }
            .filter { it.first != packageName }
            .sortedBy { it.second.lowercase() }

        val excluded = prefs.excludedPackages.toMutableSet()
        val labels = apps.map { it.second }.toTypedArray()
        val checked = BooleanArray(apps.size) { idx -> apps[idx].first in excluded }

        AlertDialog.Builder(this)
            .setTitle("勾选需要屏蔽的应用")
            .setMultiChoiceItems(labels, checked) { _, which, isChecked ->
                val pkg = apps[which].first
                if (isChecked) excluded.add(pkg) else excluded.remove(pkg)
            }
            .setPositiveButton("保存") { _, _ ->
                prefs.excludedPackages = excluded
                refreshBlockedSummary()
            }
            .setNegativeButton("取消", null)
            .show()
    }

    companion object {
        private const val REQ_SMS_PERMISSION = 1001
    }
}
