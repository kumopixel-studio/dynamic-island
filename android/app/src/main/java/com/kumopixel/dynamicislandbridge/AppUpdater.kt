package com.kumopixel.dynamicislandbridge

import android.content.Context
import android.os.Build
import org.json.JSONObject
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL

data class AndroidUpdateInfo(
    val version: String,
    val apkUrl: String,
    val htmlUrl: String,
    val sizeBytes: Long,
    val notes: String
)

object AppUpdater {
    private const val LATEST_API_URL =
        "https://api.github.com/repos/kumopixel-studio/dynamic-island/releases/latest"
    private const val RELEASES_PAGE_URL =
        "https://github.com/kumopixel-studio/dynamic-island/releases/latest"

    fun currentVersionName(context: Context): String = try {
        val pm = context.packageManager
        @Suppress("DEPRECATION")
        val info = pm.getPackageInfo(context.packageName, 0)
        info.versionName?.takeIf { it.isNotBlank() } ?: "0.5.1"
    } catch (_: Exception) {
        "0.5.1"
    }

    fun cachedApkFile(context: Context): File =
        File(File(context.cacheDir, "updates"), "update.apk")

    fun clearCachedApk(context: Context) {
        try {
            val dir = File(context.cacheDir, "updates")
            if (dir.exists()) {
                dir.listFiles()?.forEach { it.delete() }
            }
        } catch (_: Exception) {
        }
    }

    fun parseSemver(tag: String): Triple<Int, Int, Int>? {
        val clean = tag.trim().trimStart('v', 'V')
        val core = clean.split('-', '+').firstOrNull()?.trim().orEmpty()
        if (core.isEmpty()) return null
        val parts = core.split('.')
        val major = parts.getOrNull(0)?.toIntOrNull() ?: return null
        val minor = parts.getOrNull(1)?.toIntOrNull() ?: 0
        val patch = parts.getOrNull(2)?.toIntOrNull() ?: 0
        return Triple(major, minor, patch)
    }

    fun isNewerVersion(latest: String, current: String): Boolean {
        val l = parseSemver(latest) ?: return false
        val c = parseSemver(current) ?: return false
        if (l.first != c.first) return l.first > c.first
        if (l.second != c.second) return l.second > c.second
        return l.third > c.third
    }

    fun checkLatest(currentVersion: String): Result<AndroidUpdateInfo?> {
        var conn: HttpURLConnection? = null
        return try {
            conn = (URL(LATEST_API_URL).openConnection() as HttpURLConnection).apply {
                requestMethod = "GET"
                connectTimeout = 8000
                readTimeout = 10000
                setRequestProperty("Accept", "application/vnd.github+json")
                setRequestProperty("User-Agent", "DynamicIsland-Bridge/$currentVersion (Android ${Build.VERSION.RELEASE})")
            }
            val code = conn.responseCode
            val stream = if (code in 200..299) conn.inputStream else conn.errorStream
            val body = stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }.orEmpty()
            if (code !in 200..299) {
                return Result.failure(Exception("GitHub 接口返回 HTTP $code"))
            }

            val json = JSONObject(body)
            val tag = json.optString("tag_name").trim()
            if (tag.isEmpty()) {
                return Result.failure(Exception("未读取到最新版本信息"))
            }
            if (!isNewerVersion(tag, currentVersion)) {
                return Result.success(null)
            }

            val htmlUrl = json.optString("html_url").ifBlank { RELEASES_PAGE_URL }
            val notes = json.optString("body").trim()
            val assets = json.optJSONArray("assets")
            var chosenUrl = ""
            var chosenSize = 0L
            var fallbackUrl = ""
            var fallbackSize = 0L
            if (assets != null) {
                for (i in 0 until assets.length()) {
                    val asset = assets.optJSONObject(i) ?: continue
                    val name = asset.optString("name").lowercase()
                    val url = asset.optString("browser_download_url")
                    val size = asset.optLong("size", 0L)
                    if (name.endsWith(".apk") && url.startsWith("https://")) {
                        if (name.contains("bridge")) {
                            chosenUrl = url
                            chosenSize = size
                            break
                        } else if (fallbackUrl.isEmpty()) {
                            fallbackUrl = url
                            fallbackSize = size
                        }
                    }
                }
            }
            val finalUrl = chosenUrl.ifBlank { fallbackUrl }
            val finalSize = if (chosenUrl.isNotBlank()) chosenSize else fallbackSize
            if (finalUrl.isEmpty()) {
                return Result.failure(Exception("发现新版本 $tag，但尚未附带 APK 安装包"))
            }
            Result.success(AndroidUpdateInfo(tag, finalUrl, htmlUrl, finalSize, notes))
        } catch (e: Exception) {
            Result.failure(e)
        } finally {
            conn?.disconnect()
        }
    }

    fun downloadApk(
        context: Context,
        startUrl: String,
        expectedSize: Long,
        onProgress: (Int) -> Unit
    ): Result<File> {
        val dir = File(context.cacheDir, "updates")
        if (!dir.exists() && !dir.mkdirs()) {
            return Result.failure(Exception("无法创建缓存目录"))
        }
        val tmpFile = File(dir, "update.apk.tmp")
        val finalFile = cachedApkFile(context)
        if (tmpFile.exists()) tmpFile.delete()

        var currentUrl = startUrl
        var redirects = 0
        var conn: HttpURLConnection? = null
        try {
            while (true) {
                conn?.disconnect()
                conn = (URL(currentUrl).openConnection() as HttpURLConnection).apply {
                    requestMethod = "GET"
                    instanceFollowRedirects = false
                    connectTimeout = 10000
                    readTimeout = 20000
                    setRequestProperty("User-Agent", "DynamicIsland-Bridge/${currentVersionName(context)}")
                }
                val code = conn.responseCode
                if (code == HttpURLConnection.HTTP_MOVED_PERM ||
                    code == HttpURLConnection.HTTP_MOVED_TEMP ||
                    code == HttpURLConnection.HTTP_SEE_OTHER ||
                    code == 307 || code == 308
                ) {
                    val location = conn.getHeaderField("Location").orEmpty()
                    if (location.isBlank() || redirects >= 5) {
                        return Result.failure(Exception("下载重定向失败"))
                    }
                    currentUrl = URL(URL(currentUrl), location).toString()
                    redirects++
                    continue
                }
                if (code !in 200..299) {
                    return Result.failure(Exception("下载失败 (HTTP $code)"))
                }
                break
            }

            val activeConn = conn ?: return Result.failure(Exception("下载连接异常"))
            val total = activeConn.contentLengthLong.let { if (it > 0) it else expectedSize }
            var downloaded = 0L
            var lastPct = -1
            activeConn.inputStream.use { input ->
                FileOutputStream(tmpFile).use { output ->
                    val buf = ByteArray(16 * 1024)
                    while (true) {
                        val read = input.read(buf)
                        if (read <= 0) break
                        output.write(buf, 0, read)
                        downloaded += read
                        if (total > 0) {
                            val pct = ((downloaded * 100L) / total).toInt().coerceIn(0, 100)
                            if (pct != lastPct) {
                                lastPct = pct
                                onProgress(pct)
                            }
                        }
                    }
                    output.flush()
                }
            }

            if (tmpFile.length() < 10_000L) {
                tmpFile.delete()
                return Result.failure(Exception("下载的安装包不完整"))
            }
            val header = ByteArray(4)
            FileInputStream(tmpFile).use { it.read(header) }
            val isZip = header[0] == 0x50.toByte() &&
                header[1] == 0x4B.toByte() &&
                header[2] == 0x03.toByte() &&
                header[3] == 0x04.toByte()
            if (!isZip) {
                tmpFile.delete()
                return Result.failure(Exception("下载的文件不是有效 APK"))
            }

            if (finalFile.exists()) finalFile.delete()
            if (!tmpFile.renameTo(finalFile)) {
                tmpFile.copyTo(finalFile, overwrite = true)
                tmpFile.delete()
            }
            onProgress(100)
            return Result.success(finalFile)
        } catch (e: Exception) {
            if (tmpFile.exists()) tmpFile.delete()
            return Result.failure(e)
        } finally {
            conn?.disconnect()
        }
    }
}
