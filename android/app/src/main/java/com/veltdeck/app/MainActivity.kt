package com.veltdeck.app

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.content.pm.ActivityInfo
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.webkit.JavascriptInterface
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.HttpURLConnection
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.URL
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

class MainActivity : Activity() {

    private var webView: WebView? = null
    private lateinit var connectOverlay: ScrollView
    private lateinit var ipInput: EditText
    private lateinit var macInput: EditText
    private lateinit var statusText: TextView
    private lateinit var scanResultBox: LinearLayout
    private lateinit var wakeToggleBtn: Button

    private val prefs by lazy { getSharedPreferences("veltdeck_prefs", Context.MODE_PRIVATE) }
    private val scanning = AtomicBoolean(false)
    private val failingOver = AtomicBoolean(false)
    private var keepScreenEnabled = true
    private var currentUrl: String = ""

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        keepScreenEnabled = prefs.getBoolean("keep_screen_on", true)
        applyKeepScreenOn(keepScreenEnabled)

        val root = FrameLayout(this).apply {
            setBackgroundColor(Color.parseColor("#0B0C10"))
        }

        connectOverlay = buildConnectOverlay()

        try {
            val wv = WebView(this).apply {
                setBackgroundColor(Color.parseColor("#0B0C10"))
                settings.javaScriptEnabled = true
                settings.domStorageEnabled = true
                settings.mediaPlaybackRequiresUserGesture = false
                settings.cacheMode = WebSettings.LOAD_NO_CACHE
                addJavascriptInterface(AndroidBridge(), "AndroidBridge")
                webChromeClient = WebChromeClient()
                webViewClient = object : WebViewClient() {
                    override fun onPageFinished(view: WebView?, url: String?) {
                        super.onPageFinished(view, url)
                        if (url != null && url != "about:blank") {
                            connectOverlay.visibility = View.GONE
                        }
                    }

                    override fun onReceivedError(
                        view: WebView?,
                        request: WebResourceRequest?,
                        error: WebResourceError?
                    ) {
                        if (request?.isForMainFrame == true) {
                            attemptSeamlessFailover()
                        }
                    }
                }
            }
            webView = wv
            root.addView(
                wv,
                FrameLayout.LayoutParams(
                    FrameLayout.LayoutParams.MATCH_PARENT,
                    FrameLayout.LayoutParams.MATCH_PARENT
                )
            )
        } catch (t: Throwable) {
            statusText.text = "Android WebView недоступен: ${t.message}. Откройте VeltDeck в Chrome."
        }

        root.addView(
            connectOverlay,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        )

        // IMPORTANT: setContentView MUST happen before touching decorView / WindowInsetsController
        setContentView(root)

        window.decorView.post {
            enableImmersiveFullscreen()
        }

        val lastUrl = prefs.getString("last_url", null)
        if (!lastUrl.isNullOrBlank() && webView != null) {
            connectTo(lastUrl)
        } else {
            connectOverlay.visibility = View.VISIBLE
            startLanAndUsbDiscovery(autoConnect = true)
        }
    }

    /** Seamless USB <-> Wi-Fi failover without dropping into a dead screen (#85) */
    private fun attemptSeamlessFailover() {
        if (!failingOver.compareAndSet(false, true)) return
        Thread {
            try {
                val isCurrentlyUsb = currentUrl.contains("localhost") || currentUrl.contains("127.0.0.1")
                val savedWifi = prefs.getString("wifi_host", "") ?: ""
                if (isCurrentlyUsb && savedWifi.isNotBlank()) {
                    val host = savedWifi.substringBefore(":")
                    val port = savedWifi.substringAfter(":", "8787").toIntOrNull() ?: 8787
                    if (probeVeltDeck(host, port, 450)) {
                        runOnUiThread {
                            connectTo("http://$host:$port/?mode=wifi")
                        }
                        return@Thread
                    }
                } else if (!isCurrentlyUsb && probeVeltDeck("127.0.0.1", 8787, 350)) {
                    runOnUiThread {
                        connectTo("http://localhost:8787/?mode=usb")
                    }
                    return@Thread
                }

                runOnUiThread {
                    statusText.text = "Нет связи с ПК. Проверьте VeltDeck на ПК, нажмите «Найти ПК» или разбудите ПК по Wake-on-LAN."
                    connectOverlay.visibility = View.VISIBLE
                }
            } finally {
                failingOver.set(false)
            }
        }.start()
    }

    private fun buildConnectOverlay(): ScrollView {
        val scroll = ScrollView(this).apply {
            isFillViewport = true
            setBackgroundColor(Color.parseColor("#0B0C10"))
        }

        val pad = dp(22)
        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(Color.parseColor("#0B0C10"))
            setPadding(pad, dp(28), pad, dp(28))
        }

        val logoRes = resources.getIdentifier("veltdeck_logo", "drawable", packageName)
        if (logoRes != 0) {
            val logoView = ImageView(this).apply {
                setImageResource(logoRes)
                scaleType = ImageView.ScaleType.FIT_CENTER
            }
            val logoLp = LinearLayout.LayoutParams(dp(72), dp(72)).apply {
                bottomMargin = dp(10)
            }
            container.addView(logoView, logoLp)
        }

        val title = TextView(this).apply {
            text = "VeltDeck v2.0"
            setTextColor(Color.parseColor("#F8FAFC"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 26f)
            typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
            gravity = Gravity.CENTER
        }

        val subtitle = TextView(this).apply {
            text = "Пульт · Микшер · Монитор · Часы · USB & Wi-Fi"
            setTextColor(Color.parseColor("#9CA3AF"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            gravity = Gravity.CENTER
            setPadding(0, dp(4), 0, dp(14))
        }

        statusText = TextView(this).apply {
            text = "Поиск VeltDeck на ПК…"
            setTextColor(Color.parseColor("#A5B4FC"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            gravity = Gravity.CENTER
            setPadding(dp(12), dp(8), dp(12), dp(8))
            background = roundedBox("#14161D", "#252936", 12)
        }

        scanResultBox = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
        }

        val scanBtn = styledButton("Найти ПК автоматически (USB / Wi-Fi)", "#1E2235", "#6366F1").apply {
            setOnClickListener { startLanAndUsbDiscovery(autoConnect = false) }
        }

        val usbBtn = styledButton("Подключиться по USB (<1 мс)", "#312E81", "#6366F1").apply {
            setOnClickListener { connectTo("http://localhost:8787/?mode=usb") }
        }

        ipInput = EditText(this).apply {
            hint = "IP адрес ПК (напр. 192.168.0.155:8787)"
            setText(prefs.getString("wifi_host", "192.168.0.155:8787"))
            setTextColor(Color.parseColor("#F8FAFC"))
            setHintTextColor(Color.parseColor("#64748B"))
            setSingleLine(true)
            setPadding(dp(14), dp(12), dp(14), dp(12))
            background = roundedBox("#14161D", "#252936", 12)
        }

        val wifiBtn = styledButton("Подключиться по Wi-Fi", "#065F46", "#10B981").apply {
            setOnClickListener {
                val raw = ipInput.text.toString().trim()
                if (raw.isNotEmpty()) {
                    val clean = raw.removePrefix("http://").removePrefix("https://").substringBefore("/")
                    val hostPort = if (clean.contains(":")) clean else "$clean:8787"
                    prefs.edit().putString("wifi_host", hostPort).apply()
                    connectTo("http://$hostPort/?mode=wifi")
                }
            }
        }

        macInput = EditText(this).apply {
            hint = "MAC ПК для Wake-on-LAN (AA:BB:CC:DD:EE:FF)"
            setText(prefs.getString("pc_mac", ""))
            setTextColor(Color.parseColor("#F8FAFC"))
            setHintTextColor(Color.parseColor("#64748B"))
            setSingleLine(true)
            setPadding(dp(14), dp(12), dp(14), dp(12))
            background = roundedBox("#14161D", "#252936", 12)
        }

        val wolBtn = styledButton("⚡ Включить ПК (Wake-on-LAN)", "#1F2937", "#F59E0B").apply {
            setOnClickListener {
                val mac = macInput.text.toString().trim()
                if (mac.isNotEmpty()) {
                    prefs.edit().putString("pc_mac", mac).apply()
                    sendWakeOnLan(mac)
                } else {
                    statusText.text = "Введите MAC-адрес ПК (он сохранится автоматически при 1-м подключении)."
                }
            }
        }

        wakeToggleBtn = styledButton("", "#14161D", "#10B981").apply {
            setOnClickListener {
                keepScreenEnabled = !keepScreenEnabled
                applyKeepScreenOn(keepScreenEnabled)
                refreshWakeButtonLabel()
            }
        }
        refreshWakeButtonLabel()

        val fullWidth = { top: Int ->
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = dp(top)
            }
        }

        container.addView(title)
        container.addView(subtitle)
        container.addView(statusText, fullWidth(0))
        container.addView(scanResultBox, fullWidth(10))
        container.addView(scanBtn, fullWidth(10))
        container.addView(usbBtn, fullWidth(8))
        container.addView(ipInput, fullWidth(14))
        container.addView(wifiBtn, fullWidth(8))
        container.addView(macInput, fullWidth(14))
        container.addView(wolBtn, fullWidth(8))
        container.addView(wakeToggleBtn, fullWidth(12))

        scroll.addView(container)
        return scroll
    }

    /** Send Wake-on-LAN UDP Magic Packet (6x 0xFF + 16x MAC) to local broadcast (#84) */
    private fun sendWakeOnLan(macStr: String) {
        val hex = macStr.replace(":", "").replace("-", "").trim()
        if (hex.length != 12) {
            statusText.text = "Неверный MAC-адрес (нужно 12 hex-символов, напр. AA:BB:CC:DD:EE:FF)"
            return
        }
        statusText.text = "Отправляю Magic Packet на $macStr…"
        Thread {
            try {
                val macBytes = ByteArray(6) { i -> hex.substring(i * 2, i * 2 + 2).toInt(16).toByte() }
                val packet = ByteArray(6 + 16 * 6)
                for (i in 0 until 6) packet[i] = 0xFF.toByte()
                for (i in 0 until 16) System.arraycopy(macBytes, 0, packet, 6 + i * 6, 6)

                DatagramSocket().use { sock ->
                    sock.broadcast = true
                    val bcast = InetAddress.getByName("255.255.255.255")
                    sock.send(DatagramPacket(packet, packet.size, bcast, 9))
                    for (prefix in getLocalIpv4Prefixes()) {
                        try {
                            val sub = InetAddress.getByName("$prefix.255")
                            sock.send(DatagramPacket(packet, packet.size, sub, 9))
                        } catch (_: Throwable) {}
                    }
                }
                runOnUiThread {
                    statusText.text = "⚡ Сигнал Wake-on-LAN отправлен! Подождите 10–20 сек и нажмите «Найти ПК»."
                }
            } catch (t: Throwable) {
                runOnUiThread {
                    statusText.text = "Ошибка Wake-on-LAN: ${t.message}"
                }
            }
        }.start()
    }

    private fun refreshWakeButtonLabel() {
        wakeToggleBtn.text = if (keepScreenEnabled) {
            "Режим «Всегда экран»: ВКЛЮЧЁН"
        } else {
            "Режим «Всегда экран»: ВЫКЛЮЧЕН"
        }
        wakeToggleBtn.background = roundedBox(
            if (keepScreenEnabled) "#0B241E" else "#14161D",
            if (keepScreenEnabled) "#10B981" else "#252936",
            12
        )
    }

    private fun startLanAndUsbDiscovery(autoConnect: Boolean) {
        if (!scanning.compareAndSet(false, true)) return
        runOnUiThread {
            statusText.text = "Сканирую USB и локальную Wi-Fi сеть…"
            scanResultBox.removeAllViews()
        }

        val executor = Executors.newFixedThreadPool(24)
        Thread {
            try {
                if (probeVeltDeck("127.0.0.1", 8787, 300)) {
                    runOnUiThread {
                        addDiscoveredCard("USB-мост (localhost:8787)", "http://localhost:8787/?mode=usb", true)
                        statusText.text = "Найден ПК по USB!"
                        if (autoConnect) connectTo("http://localhost:8787/?mode=usb")
                    }
                    return@Thread
                }

                val prefixes = getLocalIpv4Prefixes()
                if (prefixes.isEmpty()) {
                    runOnUiThread {
                        statusText.text = "Wi-Fi не обнаружен. Подключите USB или введите IP вручную."
                    }
                    return@Thread
                }

                val found = mutableListOf<String>()
                val futures = mutableListOf<java.util.concurrent.Future<*>>()
                for (prefix in prefixes) {
                    for (host in 1..254) {
                        val ip = "$prefix.$host"
                        futures.add(executor.submit {
                            if (probeVeltDeck(ip, 8787, 320)) {
                                synchronized(found) { found.add(ip) }
                                runOnUiThread {
                                    ipInput.setText("$ip:8787")
                                    prefs.edit().putString("wifi_host", "$ip:8787").apply()
                                    addDiscoveredCard("Wi-Fi ПК · $ip:8787", "http://$ip:8787/?mode=wifi", false)
                                    statusText.text = "Найден VeltDeck ПК: $ip"
                                    if (autoConnect && found.size == 1) {
                                        connectTo("http://$ip:8787/?mode=wifi")
                                    }
                                }
                            }
                        })
                    }
                }
                for (f in futures) {
                    try { f.get() } catch (_: Throwable) {}
                }
                if (found.isEmpty()) {
                    runOnUiThread {
                        statusText.text = "ПК не найден. Проверьте, что VeltDeck запущен и порт 8787 открыт."
                    }
                }
            } finally {
                executor.shutdownNow()
                scanning.set(false)
            }
        }.start()
    }

    private fun addDiscoveredCard(label: String, url: String, isUsb: Boolean) {
        val btn = styledButton("$label — Открыть", if (isUsb) "#1E1B4B" else "#064E3B", if (isUsb) "#818CF8" else "#34D399").apply {
            setOnClickListener { connectTo(url) }
        }
        val lp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply { topMargin = dp(6) }
        scanResultBox.addView(btn, lp)
    }

    private fun probeVeltDeck(host: String, port: Int, timeoutMs: Int): Boolean {
        return try {
            val conn = (URL("http://$host:$port/api/health").openConnection() as HttpURLConnection).apply {
                connectTimeout = timeoutMs
                readTimeout = timeoutMs
                requestMethod = "GET"
            }
            val ok = conn.responseCode == 200
            conn.disconnect()
            ok
        } catch (_: Throwable) {
            false
        }
    }

    private fun getLocalIpv4Prefixes(): List<String> {
        val out = linkedSetOf<String>()
        try {
            val ifaces = NetworkInterface.getNetworkInterfaces()
            while (ifaces != null && ifaces.hasMoreElements()) {
                val iface = ifaces.nextElement()
                if (!iface.isUp || iface.isLoopback) continue
                val addrs = iface.inetAddresses
                while (addrs.hasMoreElements()) {
                    val addr = addrs.nextElement()
                    if (addr is Inet4Address && !addr.isLoopbackAddress) {
                        val ip = addr.hostAddress ?: continue
                        val parts = ip.split(".")
                        if (parts.size == 4 && (parts[0] == "192" || parts[0] == "10" || parts[0] == "172")) {
                            out.add("${parts[0]}.${parts[1]}.${parts[2]}")
                        }
                    }
                }
            }
        } catch (_: Throwable) {}
        return out.toList()
    }

    private fun roundedBox(fillHex: String, strokeHex: String, radiusDp: Int): GradientDrawable {
        return GradientDrawable().apply {
            setColor(Color.parseColor(fillHex))
            cornerRadius = dp(radiusDp).toFloat()
            setStroke(dp(1), Color.parseColor(strokeHex))
        }
    }

    private fun styledButton(label: String, fillHex: String, strokeHex: String): Button {
        return Button(this).apply {
            text = label
            isAllCaps = false
            setTextColor(Color.parseColor("#F8FAFC"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            setPadding(dp(14), dp(12), dp(14), dp(12))
            background = roundedBox(fillHex, strokeHex, 12)
        }
    }

    private fun connectTo(url: String) {
        currentUrl = url
        statusText.text = "Подключение к $url…"
        prefs.edit().putString("last_url", url).apply()
        webView?.loadUrl(url)
    }

    private fun applyKeepScreenOn(enabled: Boolean) {
        prefs.edit().putBoolean("keep_screen_on", enabled).apply()
        if (enabled) {
            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
    }

    private fun enableImmersiveFullscreen() {
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                window.setDecorFitsSystemWindows(false)
                window.insetsController?.let { controller ->
                    controller.hide(WindowInsets.Type.statusBars() or WindowInsets.Type.navigationBars())
                    controller.systemBarsBehavior =
                        WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                }
            } else {
                @Suppress("DEPRECATION")
                window.decorView.systemUiVisibility = (
                    View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                        or View.SYSTEM_UI_FLAG_FULLSCREEN
                        or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                        or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                    )
            }
        } catch (_: Throwable) {}
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) enableImmersiveFullscreen()
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        if (connectOverlay.visibility != View.VISIBLE) {
            connectOverlay.visibility = View.VISIBLE
        } else {
            super.onBackPressed()
        }
    }

    private fun dp(value: Int): Int =
        TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP,
            value.toFloat(),
            resources.displayMetrics
        ).toInt()

    private fun stableDeviceId(): String {
        val saved = prefs.getString("device_id", null)
        if (!saved.isNullOrBlank()) return saved
        val created = "and_" + UUID.randomUUID().toString().replace("-", "").take(12)
        prefs.edit().putString("device_id", created).apply()
        return created
    }

    inner class AndroidBridge {
        @JavascriptInterface
        fun setKeepScreenOn(enabled: Boolean) {
            runOnUiThread {
                keepScreenEnabled = enabled
                applyKeepScreenOn(enabled)
                refreshWakeButtonLabel()
            }
        }

        @JavascriptInterface
        fun openConnectionMenu() {
            runOnUiThread { connectOverlay.visibility = View.VISIBLE }
        }

        @JavascriptInterface
        fun setOrientation(mode: String) {
            runOnUiThread {
                requestedOrientation = when (mode) {
                    "portrait" -> ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
                    "landscape" -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                    else -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                }
            }
        }

        @JavascriptInterface
        fun getDeviceId(): String = stableDeviceId()

        @JavascriptInterface
        fun getDeviceName(): String = "${Build.MANUFACTURER} ${Build.MODEL}".trim()

        @JavascriptInterface
        fun savePcMac(mac: String) {
            if (mac.isNotBlank()) {
                prefs.edit().putString("pc_mac", mac).apply()
                runOnUiThread { macInput.setText(mac) }
            }
        }

        @JavascriptInterface
        fun onConnectionLost() {
            attemptSeamlessFailover()
        }
    }
}
