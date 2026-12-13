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
import android.view.*
import android.webkit.*
import android.widget.*
import java.net.*
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

class MainActivity : Activity() {
    private var webView: WebView? = null
    private lateinit var overlay: ScrollView
    private lateinit var ipInput: EditText
    private lateinit var macInput: EditText
    private lateinit var statusText: TextView
    private lateinit var scanBox: LinearLayout
    private lateinit var wakeBtn: Button

    private val prefs by lazy { getSharedPreferences("veltdeck_prefs", Context.MODE_PRIVATE) }
    private val scanning = AtomicBoolean(false)
    private val failingOver = AtomicBoolean(false)
    private var keepScreen = true
    private var isForeground = true
    private var currentUrl = ""

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        keepScreen = prefs.getBoolean("keep_screen_on", true)
        applyKeepScreen(keepScreen)

        val root = FrameLayout(this).apply { setBackgroundColor(Color.parseColor("#0B0C10")) }
        overlay = buildOverlay()

        try {
            webView = WebView(this).apply {
                setBackgroundColor(Color.parseColor("#0B0C10"))
                settings.javaScriptEnabled = true
                settings.domStorageEnabled = true
                settings.mediaPlaybackRequiresUserGesture = false
                settings.cacheMode = WebSettings.LOAD_DEFAULT
                addJavascriptInterface(AndroidBridge(), "AndroidBridge")
                webChromeClient = WebChromeClient()
                webViewClient = object : WebViewClient() {
                    override fun onPageFinished(v: WebView?, url: String?) {
                        if (url != null && url != "about:blank") this@MainActivity.overlay.visibility = View.GONE
                    }
                    override fun onReceivedError(v: WebView?, req: WebResourceRequest?, err: WebResourceError?) {
                        if (req?.isForMainFrame == true) attemptFailover()
                    }
                }
            }
            root.addView(webView, FrameLayout.LayoutParams(-1, -1))
        } catch (t: Throwable) {
            statusText.text = "WebView недоступен: ${t.message}"
        }

        root.addView(overlay, FrameLayout.LayoutParams(-1, -1))
        setContentView(root)
        window.decorView.post { enableImmersive() }

        val last = prefs.getString("last_url", null)
        if (!last.isNullOrBlank() && webView != null) connectTo(last)
        else { overlay.visibility = View.VISIBLE; discoverPc(autoConnect = true) }
    }

    override fun onResume() { super.onResume(); isForeground = true; enableImmersive() }
    override fun onPause() { isForeground = false; super.onPause() }
    override fun onDestroy() {
        webView?.apply { stopLoading(); removeJavascriptInterface("AndroidBridge"); destroy() }
        webView = null
        super.onDestroy()
    }

    /** Foreground-aware seamless USB <-> Wi-Fi failover (#85). */
    private fun attemptFailover() {
        if (!isForeground || !failingOver.compareAndSet(false, true)) return
        Thread {
            try {
                val isUsb = currentUrl.contains("localhost") || currentUrl.contains("127.0.0.1")
                val wifi = prefs.getString("wifi_host", "") ?: ""
                if (isUsb && wifi.isNotBlank()) {
                    val h = wifi.substringBefore(":")
                    val p = wifi.substringAfter(":", "8787").toIntOrNull() ?: 8787
                    if (probe(h, p, 350)) { runOnUiThread { connectTo("http://$h:$p/?mode=wifi") }; return@Thread }
                } else if (!isUsb && probe("127.0.0.1", 8787, 300)) {
                    runOnUiThread { connectTo("http://localhost:8787/?mode=usb") }; return@Thread
                }
                runOnUiThread {
                    statusText.text = "Нет связи с ПК. Нажмите «Найти ПК» или разбудите его по Wake-on-LAN."
                    overlay.visibility = View.VISIBLE
                }
            } finally { failingOver.set(false) }
        }.start()
    }

    private fun buildOverlay(): ScrollView {
        val scroll = ScrollView(this).apply { isFillViewport = true; setBackgroundColor(Color.parseColor("#0B0C10")) }
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL; gravity = Gravity.CENTER
            setPadding(dp(22), dp(26), dp(22), dp(26))
        }
        val logoId = resources.getIdentifier("veltdeck_logo", "drawable", packageName)
        if (logoId != 0) box.addView(ImageView(this).apply { setImageResource(logoId) }, LinearLayout.LayoutParams(dp(68), dp(68)).apply { bottomMargin = dp(8) })
        box.addView(label("VeltDeck v2.0", 25f, "#F8FAFC", true))
        box.addView(label("Пульт · Микшер · Монитор · Часы · USB & Wi-Fi", 12f, "#9CA3AF", false).apply { setPadding(0, dp(3), 0, dp(12)) })

        statusText = label("Поиск VeltDeck на ПК…", 12f, "#A5B4FC", false).apply {
            setPadding(dp(12), dp(8), dp(12), dp(8)); background = rounded("#14161D", "#252936", 12)
        }
        scanBox = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        ipInput = input("IP адрес ПК (192.168.0.155:8787)", prefs.getString("wifi_host", "192.168.0.155:8787") ?: "")
        macInput = input("MAC ПК для Wake-on-LAN (AA:BB:CC:DD:EE:FF)", prefs.getString("pc_mac", "") ?: "")
        wakeBtn = btn("", "#14161D", "#10B981") { keepScreen = !keepScreen; applyKeepScreen(keepScreen); refreshWake() }
        refreshWake()

        val lp = { t: Int -> LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(t) } }
        box.addView(statusText, lp(0))
        box.addView(scanBox, lp(8))
        box.addView(btn("Найти ПК автоматически (USB / Wi-Fi)", "#1E2235", "#6366F1") { discoverPc(false) }, lp(10))
        box.addView(btn("Подключиться по USB (<1 мс)", "#312E81", "#6366F1") { connectTo("http://localhost:8787/?mode=usb") }, lp(8))
        box.addView(ipInput, lp(12))
        box.addView(btn("Подключиться по Wi-Fi", "#065F46", "#10B981") {
            val raw = ipInput.text.toString().trim().removePrefix("http://").removePrefix("https://").substringBefore("/")
            if (raw.isNotEmpty()) {
                val hp = if (":" in raw) raw else "$raw:8787"
                prefs.edit().putString("wifi_host", hp).apply(); connectTo("http://$hp/?mode=wifi")
            }
        }, lp(8))
        box.addView(macInput, lp(12))
        box.addView(btn("⚡ Включить ПК (Wake-on-LAN)", "#1F2937", "#F59E0B") {
            val mac = macInput.text.toString().trim()
            if (mac.isNotEmpty()) { prefs.edit().putString("pc_mac", mac).apply(); sendWol(mac) }
            else statusText.text = "Введите MAC ПК (сохраняется автоматически при 1-м подключении)."
        }, lp(8))
        box.addView(wakeBtn, lp(12))
        scroll.addView(box)
        return scroll
    }

    private fun sendWol(macStr: String) {
        val hex = macStr.replace(":", "").replace("-", "").trim()
        if (hex.length != 12) { statusText.text = "Неверный MAC (нужно 12 hex-символов)"; return }
        statusText.text = "Отправляю Wake-on-LAN на $macStr…"
        Thread {
            try {
                val mac = ByteArray(6) { i -> hex.substring(i * 2, i * 2 + 2).toInt(16).toByte() }
                val pkt = ByteArray(102).apply {
                    for (i in 0 until 6) this[i] = 0xFF.toByte()
                    for (i in 0 until 16) System.arraycopy(mac, 0, this, 6 + i * 6, 6)
                }
                DatagramSocket().use { s ->
                    s.broadcast = true
                    s.send(DatagramPacket(pkt, pkt.size, InetAddress.getByName("255.255.255.255"), 9))
                    for (p in lanPrefixes()) try { s.send(DatagramPacket(pkt, pkt.size, InetAddress.getByName("$p.255"), 9)) } catch (_: Throwable) {}
                }
                runOnUiThread { statusText.text = "⚡ Magic Packet отправлен! Подождите 10–20 сек и нажмите «Найти ПК»." }
            } catch (t: Throwable) { runOnUiThread { statusText.text = "Ошибка WoL: ${t.message}" } }
        }.start()
    }

    /** Fast-path: checks USB and cached Wi-Fi host FIRST (<30ms!) before scanning /24. */
    private fun discoverPc(autoConnect: Boolean) {
        if (!scanning.compareAndSet(false, true)) return
        runOnUiThread { statusText.text = "Поиск ПК по USB и Wi-Fi…"; scanBox.removeAllViews() }
        val pool = Executors.newFixedThreadPool(24)
        Thread {
            try {
                if (probe("127.0.0.1", 8787, 250)) {
                    runOnUiThread {
                        addCard("USB-мост (localhost:8787)", "http://localhost:8787/?mode=usb", true)
                        statusText.text = "Найден ПК по USB!"
                        if (autoConnect) connectTo("http://localhost:8787/?mode=usb")
                    }
                    return@Thread
                }
                val saved = prefs.getString("wifi_host", "") ?: ""
                if (saved.isNotBlank()) {
                    val h = saved.substringBefore(":"); val p = saved.substringAfter(":", "8787").toIntOrNull() ?: 8787
                    if (probe(h, p, 280)) {
                        runOnUiThread {
                            addCard("Wi-Fi ПК · $h:$p", "http://$h:$p/?mode=wifi", false)
                            statusText.text = "Найден VeltDeck ПК: $h"
                            if (autoConnect) connectTo("http://$h:$p/?mode=wifi")
                        }
                        return@Thread
                    }
                }
                val prefixes = lanPrefixes()
                if (prefixes.isEmpty()) { runOnUiThread { statusText.text = "Wi-Fi не обнаружен." }; return@Thread }
                val found = mutableListOf<String>()
                val futs = prefixes.flatMap { pre ->
                    (1..254).map { host ->
                        val ip = "$pre.$host"
                        pool.submit {
                            if (probe(ip, 8787, 260)) {
                                synchronized(found) { found.add(ip) }
                                runOnUiThread {
                                    ipInput.setText("$ip:8787"); prefs.edit().putString("wifi_host", "$ip:8787").apply()
                                    addCard("Wi-Fi ПК · $ip:8787", "http://$ip:8787/?mode=wifi", false)
                                    statusText.text = "Найден VeltDeck ПК: $ip"
                                    if (autoConnect && found.size == 1) connectTo("http://$ip:8787/?mode=wifi")
                                }
                            }
                        }
                    }
                }
                futs.forEach { try { it.get() } catch (_: Throwable) {} }
                if (found.isEmpty()) runOnUiThread { statusText.text = "ПК не найден. Проверьте, что VeltDeck открыт и порт 8787 разрешён." }
            } finally { pool.shutdownNow(); scanning.set(false) }
        }.start()
    }

    private fun addCard(title: String, url: String, usb: Boolean) {
        scanBox.addView(btn("$title — Открыть", if (usb) "#1E1B4B" else "#064E3B", if (usb) "#818CF8" else "#34D399") { connectTo(url) },
            LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(6) })
    }

    private fun probe(host: String, port: Int, ms: Int): Boolean = try {
        val c = (URL("http://$host:$port/api/health").openConnection() as HttpURLConnection).apply { connectTimeout = ms; readTimeout = ms }
        (c.responseCode == 200).also { c.disconnect() }
    } catch (_: Throwable) { false }

    private fun lanPrefixes(): List<String> = linkedSetOf<String>().apply {
        try {
            NetworkInterface.getNetworkInterfaces()?.toList()?.filter { it.isUp && !it.isLoopback }?.forEach { ni ->
                ni.inetAddresses.toList().filterIsInstance<Inet4Address>().filter { !it.isLoopbackAddress }.forEach { a ->
                    val p = a.hostAddress?.split(".") ?: return@forEach
                    if (p.size == 4 && p[0] in setOf("192", "10", "172")) add("${p[0]}.${p[1]}.${p[2]}")
                }
            }
        } catch (_: Throwable) {}
    }.toList()

    private fun refreshWake() {
        wakeBtn.text = if (keepScreen) "Режим «Всегда экран»: ВКЛЮЧЁН" else "Режим «Всегда экран»: ВЫКЛЮЧЕН"
        wakeBtn.background = rounded(if (keepScreen) "#0B241E" else "#14161D", if (keepScreen) "#10B981" else "#252936", 12)
    }

    private fun connectTo(url: String) {
        currentUrl = url; statusText.text = "Подключение к $url…"
        prefs.edit().putString("last_url", url).apply(); webView?.loadUrl(url)
    }

    private fun applyKeepScreen(on: Boolean) {
        prefs.edit().putBoolean("keep_screen_on", on).apply()
        if (on) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }

    private fun enableImmersive() {
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                window.setDecorFitsSystemWindows(false)
                window.insetsController?.apply {
                    hide(WindowInsets.Type.statusBars() or WindowInsets.Type.navigationBars())
                    systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                }
            } else {
                @Suppress("DEPRECATION")
                window.decorView.systemUiVisibility = 0x1706
            }
        } catch (_: Throwable) {}
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) { super.onWindowFocusChanged(hasFocus); if (hasFocus) enableImmersive() }
    @Deprecated("Deprecated in Java") override fun onBackPressed() { if (overlay.visibility != View.VISIBLE) overlay.visibility = View.VISIBLE else super.onBackPressed() }

    private fun dp(v: Int) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()
    private fun rounded(fill: String, stroke: String, r: Int) = GradientDrawable().apply { setColor(Color.parseColor(fill)); cornerRadius = dp(r).toFloat(); setStroke(dp(1), Color.parseColor(stroke)) }
    private fun label(t: String, sp: Float, hex: String, bold: Boolean) = TextView(this).apply { text = t; setTextColor(Color.parseColor(hex)); setTextSize(TypedValue.COMPLEX_UNIT_SP, sp); typeface = Typeface.create("sans-serif-medium", if (bold) Typeface.BOLD else Typeface.NORMAL); gravity = Gravity.CENTER }
    private fun input(h: String, v: String) = EditText(this).apply { hint = h; setText(v); setTextColor(Color.parseColor("#F8FAFC")); setHintTextColor(Color.parseColor("#64748B")); setSingleLine(true); setPadding(dp(14), dp(12), dp(14), dp(12)); background = rounded("#14161D", "#252936", 12) }
    private fun btn(t: String, fill: String, stroke: String, onClick: () -> Unit) = Button(this).apply { text = t; isAllCaps = false; setTextColor(Color.parseColor("#F8FAFC")); setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f); setPadding(dp(14), dp(12), dp(14), dp(12)); background = rounded(fill, stroke, 12); setOnClickListener { onClick() } }
    private fun stableId() = prefs.getString("device_id", null) ?: ("and_" + UUID.randomUUID().toString().replace("-", "").take(12)).also { prefs.edit().putString("device_id", it).apply() }

    inner class AndroidBridge {
        @JavascriptInterface fun setKeepScreenOn(on: Boolean) = runOnUiThread { keepScreen = on; applyKeepScreen(on); refreshWake() }
        @JavascriptInterface fun openConnectionMenu() = runOnUiThread { overlay.visibility = View.VISIBLE }
        @JavascriptInterface fun setOrientation(m: String) = runOnUiThread {
            requestedOrientation = when (m) {
                "portrait" -> ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
                "landscape" -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                else -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
            }
        }
        @JavascriptInterface fun getDeviceId() = stableId()
        @JavascriptInterface fun getDeviceName() = "${Build.MANUFACTURER} ${Build.MODEL}".trim()
        @JavascriptInterface fun savePcMac(mac: String) { if (mac.isNotBlank()) { prefs.edit().putString("pc_mac", mac).apply(); runOnUiThread { macInput.setText(mac) } } }
        @JavascriptInterface fun onConnectionLost() = attemptFailover()
    }
}
