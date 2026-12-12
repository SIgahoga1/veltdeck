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
import java.net.HttpURLConnection
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.URL
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

class MainActivity : Activity() {

    private var webView: WebView? = null
    private lateinit var connectOverlay: ScrollView
    private lateinit var ipInput: EditText
    private lateinit var statusText: TextView
    private lateinit var scanResultBox: LinearLayout
    private lateinit var wakeToggleBtn: Button

    private val prefs by lazy { getSharedPreferences("veltdeck_prefs", Context.MODE_PRIVATE) }
    private val scanning = AtomicBoolean(false)
    private var keepScreenEnabled = true

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        keepScreenEnabled = prefs.getBoolean("keep_screen_on", true)
        applyKeepScreenOn(keepScreenEnabled)

        val root = FrameLayout(this).apply {
            setBackgroundColor(Color.parseColor("#050507"))
        }

        connectOverlay = buildConnectOverlay()

        try {
            val wv = WebView(this).apply {
                setBackgroundColor(Color.parseColor("#050507"))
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
                            runOnUiThread {
                                statusText.text =
                                    "Не удалось подключиться к ${request.url}. Запустите VeltDeck Studio на ПК или нажмите «Найти ПК»."
                                connectOverlay.visibility = View.VISIBLE
                            }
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

    private fun buildConnectOverlay(): ScrollView {
        val scroll = ScrollView(this).apply {
            isFillViewport = true
            setBackgroundColor(Color.parseColor("#050507"))
        }

        val pad = dp(24)
        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(Color.parseColor("#050507"))
            setPadding(pad, dp(36), pad, dp(36))
        }

        // Brand emblem
        val logoRes = resources.getIdentifier("veltdeck_logo", "drawable", packageName)
        if (logoRes != 0) {
            val logoView = ImageView(this).apply {
                setImageResource(logoRes)
                scaleType = ImageView.ScaleType.FIT_CENTER
            }
            val logoLp = LinearLayout.LayoutParams(dp(84), dp(84)).apply {
                bottomMargin = dp(14)
            }
            container.addView(logoView, logoLp)
        }

        val title = TextView(this).apply {
            text = "VeltDeck"
            setTextColor(Color.parseColor("#F8FAFC"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 28f)
            typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
            gravity = Gravity.CENTER
        }

        val subtitle = TextView(this).apply {
            text = "Tactile OLED Stream Deck · USB & Wi-Fi"
            setTextColor(Color.parseColor("#7C8296"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            gravity = Gravity.CENTER
            setPadding(0, dp(4), 0, dp(18))
        }

        statusText = TextView(this).apply {
            text = "Поиск VeltDeck Studio в локальной сети…"
            setTextColor(Color.parseColor("#A5B4FC"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            gravity = Gravity.CENTER
            setPadding(dp(12), dp(8), dp(12), dp(8))
            background = roundedBox("#10121B", "#262B40", 12)
        }

        scanResultBox = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
        }

        val scanBtn = styledButton("🔍 Найти ПК автоматически (USB / Wi-Fi)", "#1E2235", "#6366F1").apply {
            setOnClickListener { startLanAndUsbDiscovery(autoConnect = false) }
        }

        val usbBtn = styledButton("🔌 Подключиться по USB (<1 мс)", "#5B21B6", "#8B5CF6").apply {
            setOnClickListener { connectTo("http://localhost:8787/?mode=usb") }
        }

        ipInput = EditText(this).apply {
            hint = "IP адрес ПК (например 192.168.0.155:8787)"
            setText(prefs.getString("wifi_host", "192.168.0.155:8787"))
            setTextColor(Color.parseColor("#F8FAFC"))
            setHintTextColor(Color.parseColor("#64748B"))
            setSingleLine(true)
            setPadding(dp(16), dp(14), dp(16), dp(14))
            background = roundedBox("#10121A", "#282E42", 14)
        }

        val wifiBtn = styledButton("📶 Подключиться по Wi-Fi", "#065F46", "#10B981").apply {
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

        wakeToggleBtn = styledButton("", "#121520", "#10B981").apply {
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
        container.addView(scanResultBox, fullWidth(12))
        container.addView(scanBtn, fullWidth(12))
        container.addView(usbBtn, fullWidth(10))
        container.addView(ipInput, fullWidth(16))
        container.addView(wifiBtn, fullWidth(10))
        container.addView(wakeToggleBtn, fullWidth(16))

        scroll.addView(container)
        return scroll
    }

    private fun refreshWakeButtonLabel() {
        wakeToggleBtn.text = if (keepScreenEnabled) {
            "☀ Режим «Всегда экран»: ВКЛЮЧЁН"
        } else {
            "🌙 Режим «Всегда экран»: ВЫКЛЮЧЕН"
        }
        wakeToggleBtn.background = roundedBox(
            if (keepScreenEnabled) "#0B241E" else "#121520",
            if (keepScreenEnabled) "#10B981" else "#282E42",
            14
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
                // 1. Check USB adb reverse first (instant)
                if (probeVeltDeck("127.0.0.1", 8787, 300)) {
                    runOnUiThread {
                        addDiscoveredCard("USB-мост (localhost:8787)", "http://localhost:8787/?mode=usb", true)
                        statusText.text = "Найден ПК по USB!"
                        if (autoConnect) connectTo("http://localhost:8787/?mode=usb")
                    }
                    return@Thread
                }

                // 2. Determine phone's Wi-Fi /24 prefix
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
                        statusText.text = "ПК не найден автоматически. Проверьте, что VeltDeck Studio открыт и порт 8787 разрешён в Брандмауэре Windows."
                    }
                }
            } finally {
                executor.shutdownNow()
                scanning.set(false)
            }
        }.start()
    }

    private fun addDiscoveredCard(label: String, url: String, isUsb: Boolean) {
        val btn = styledButton("⚡ $label — Открыть", if (isUsb) "#1E1B4B" else "#064E3B", if (isUsb) "#818CF8" else "#34D399").apply {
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
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            setPadding(dp(16), dp(14), dp(16), dp(14))
            background = roundedBox(fillHex, strokeHex, 14)
        }
    }

    private fun connectTo(url: String) {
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
    }
}
