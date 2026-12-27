package com.kumopixel.dynamicislandbridge

import android.app.Activity
import android.app.AlertDialog
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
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
import org.json.JSONObject
import java.util.concurrent.Executors

class MainActivity : Activity() {
    private lateinit var prefs: BridgePrefs
    private lateinit var permBadge: TextView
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
        refreshPermissionBadge()
        refreshBlockedSummary()
    }

    override fun onDestroy() {
        worker.shutdownNow()
        super.onDestroy()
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

    private fun makeButton(label: String, primary: Boolean): Button = Button(this).apply {
        text = label
        isAllCaps = false
        textSize = 14f
        setTextColor(if (primary) bgColor else textPrimary)
        background = roundedBg(
            if (primary) accentColor else Color.parseColor("#23252E"),
            12
        )
        setPadding(dp(14), dp(10), dp(14), dp(10))
        layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { topMargin = dp(10) }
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
            text = "灵动岛伴侣"
            textSize = 26f
            setTextColor(textPrimary)
            paint.isFakeBoldText = true
        })
        root.addView(TextView(this).apply {
            text = "局域网零云端直连 · 实时同步通知、验证码与电量"
            textSize = 13f
            setTextColor(textMuted)
            setPadding(0, dp(4), 0, dp(18))
        })

        // Card 1: Notification permission
        val permCard = makeCard()
        permBadge = TextView(this).apply {
            textSize = 14f
            paint.isFakeBoldText = true
        }
        permCard.addView(permBadge)
        permCard.addView(makeButton("打开系统通知使用权设置", false).apply {
            setOnClickListener {
                startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
            }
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

    private fun refreshPermissionBadge() {
        val flat = Settings.Secure.getString(contentResolver, "enabled_notification_listeners") ?: ""
        val cn = ComponentName(this, IslandNotificationListener::class.java).flattenToString()
        val granted = flat.contains(cn)
        permBadge.text = if (granted) "● 通知监听权限已开启" else "● 请先开启通知使用权"
        permBadge.setTextColor(if (granted) greenColor else amberColor)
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

    private fun saveAndTestConnection() {
        val host = hostInput.text.toString().trim()
        val port = portInput.text.toString().trim().toIntOrNull() ?: 19420
        val token = tokenInput.text.toString().trim()
        if (host.isEmpty() || token.isEmpty()) {
            statusText.text = "请填写电脑 IP 与 6 位配对码"
            statusText.setTextColor(amberColor)
            return
        }
        prefs.host = host
        prefs.port = port
        prefs.token = token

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
}
