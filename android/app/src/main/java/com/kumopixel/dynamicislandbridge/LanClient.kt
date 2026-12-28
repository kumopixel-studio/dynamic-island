package com.kumopixel.dynamicislandbridge

import android.os.Build
import org.json.JSONObject
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.HttpURLConnection
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.URL

data class DiscoveredHost(
    val hostName: String,
    val ip: String,
    val port: Int
)

object LanClient {
    private const val DISCOVERY_PORT = 19421
    private val DISCOVERY_MSG = "DISCOVER_DYNAMIC_ISLAND".toByteArray(Charsets.UTF_8)
    private val recentDedup = HashMap<String, Long>()

    @Volatile
    private var lastDirectSmsAt: Long = 0L

    fun shouldForward(key: String, windowMs: Long = 3500L): Boolean {
        val now = System.currentTimeMillis()
        synchronized(recentDedup) {
            val prev = recentDedup[key]
            if (prev != null && now - prev < windowMs) {
                return false
            }
            recentDedup[key] = now
            if (recentDedup.size > 64) {
                recentDedup.entries.removeAll { now - it.value > 10_000L }
            }
            return true
        }
    }

    fun markDirectSmsSent() {
        lastDirectSmsAt = System.currentTimeMillis()
    }

    fun wasRecentDirectSms(windowMs: Long = 5000L): Boolean {
        return System.currentTimeMillis() - lastDirectSmsAt < windowMs
    }

    fun deviceName(): String {
        val model = Build.MODEL?.trim().orEmpty()
        return if (model.isNotEmpty()) model else "Android"
    }

    fun discoverDesktop(timeoutMs: Int = 1200): List<DiscoveredHost> {
        val found = LinkedHashMap<String, DiscoveredHost>()
        var socket: DatagramSocket? = null
        try {
            socket = DatagramSocket().apply {
                broadcast = true
                soTimeout = 350
            }

            val targets = LinkedHashSet<InetAddress>()
            targets.add(InetAddress.getByName("255.255.255.255"))
            try {
                val interfaces = NetworkInterface.getNetworkInterfaces()
                while (interfaces != null && interfaces.hasMoreElements()) {
                    val nif = interfaces.nextElement()
                    if (!nif.isUp || nif.isLoopback) continue
                    for (ia in nif.interfaceAddresses) {
                        val bcast = ia.broadcast
                        if (bcast is Inet4Address) {
                            targets.add(bcast)
                        }
                    }
                }
            } catch (_: Exception) {
            }

            for (addr in targets) {
                try {
                    val pkt = DatagramPacket(DISCOVERY_MSG, DISCOVERY_MSG.size, addr, DISCOVERY_PORT)
                    socket.send(pkt)
                } catch (_: Exception) {
                }
            }

            val deadline = System.currentTimeMillis() + timeoutMs
            val buf = ByteArray(1024)
            while (System.currentTimeMillis() < deadline) {
                try {
                    val resp = DatagramPacket(buf, buf.size)
                    socket.receive(resp)
                    val text = String(resp.data, 0, resp.length, Charsets.UTF_8)
                    val json = JSONObject(text)
                    if (json.optString("service") == "dynamic-island") {
                        // Prefer the actual UDP packet source IP (avoids VPN/TUN fake-IP like 198.18.0.1).
                        val ip = resp.address.hostAddress.orEmpty().ifBlank { json.optString("ip") }
                        val port = json.optInt("port", 19420)
                        val name = json.optString("host", ip)
                        if (ip.isNotBlank()) {
                            found["$ip:$port"] = DiscoveredHost(name, ip, port)
                        }
                    }
                } catch (_: Exception) {
                    // Timeout waiting for another reply.
                }
            }
        } catch (_: Exception) {
        } finally {
            socket?.close()
        }
        return found.values.toList()
    }

    fun ping(host: String, port: Int, token: String): Result<String> {
        var conn: HttpURLConnection? = null
        return try {
            val url = URL("http://$host:$port/v1/ping")
            conn = (url.openConnection() as HttpURLConnection).apply {
                requestMethod = "GET"
                connectTimeout = 2000
                readTimeout = 2000
                setRequestProperty("X-DI-Token", token)
            }
            val code = conn.responseCode
            val body = (if (code in 200..299) conn.inputStream else conn.errorStream)
                ?.bufferedReader(Charsets.UTF_8)?.use { it.readText() } ?: ""
            if (code in 200..299) {
                val json = JSONObject(body)
                Result.success(json.optString("host", host))
            } else if (code == 401) {
                Result.failure(Exception("配对码不正确"))
            } else {
                Result.failure(Exception("连接失败 (HTTP $code)"))
            }
        } catch (e: Exception) {
            Result.failure(e)
        } finally {
            conn?.disconnect()
        }
    }

    fun postJson(host: String, port: Int, path: String, token: String, payload: JSONObject): Boolean {
        var conn: HttpURLConnection? = null
        return try {
            val bytes = payload.toString().toByteArray(Charsets.UTF_8)
            val url = URL("http://$host:$port$path")
            conn = (url.openConnection() as HttpURLConnection).apply {
                requestMethod = "POST"
                doOutput = true
                connectTimeout = 2000
                readTimeout = 2000
                setRequestProperty("Content-Type", "application/json; charset=utf-8")
                setRequestProperty("X-DI-Token", token)
                setFixedLengthStreamingMode(bytes.size)
            }
            conn.outputStream.use { out ->
                out.write(bytes)
                out.flush()
            }
            conn.responseCode in 200..299
        } catch (_: Exception) {
            false
        } finally {
            conn?.disconnect()
        }
    }
}
