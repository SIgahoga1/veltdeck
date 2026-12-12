package com.veltdeck.app

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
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
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity

class MainActivity : AppCompatActivity() {

    private lateinit var webView: WebView
    private lateinit var connectOverlay: LinearLayout
    private lateinit var ipInput: EditText
    private lateinit var statusText: TextView

    private val prefs by lazy { getSharedPreferences("veltdeck_prefs", Context.MODE_PRIVATE) }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        // Default to Keep Screen On at OS level
        val keepScreen = prefs.getBoolean("keep_screen_on", true)
        applyKeepScreenOn(keepScreen)
        enableImmersiveFullscreen()

        val root = FrameLayout(this).apply {
            setBackgroundColor(Color.parseColor("#050507"))
        }

        webView = WebView(this).apply {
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
                    connectOverlay.visibility = View.GONE
                }

                override fun onReceivedError(
                    view: WebView?,
                    request: WebResourceRequest?,
                    error: WebResourceError?
                ) {
                    if (request?.isForMainFrame == true) {
                        statusText.text = "ПК не отвечает по ${request.url}. Запустите VeltDeck на ПК или выберите USB / Wi-Fi."
                        connectOverlay.visibility = View.VISIBLE
                    }
                }
            }
        }

        connectOverlay = buildConnectOverlay()

        root.addView(
            webView,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        )
        root.addView(
            connectOverlay,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        )

        setContentView(root)

        val lastUrl = prefs.getString("last_url", null)
        if (!lastUrl.isNullOrBlank()) {
            connectTo(lastUrl)
        } else {
            connectOverlay.visibility = View.VISIBLE
        }
    }

    private fun buildConnectOverlay(): LinearLayout {
        val pad = dp(24)
        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(Color.parseColor("#050507"))
            setPadding(pad, pad, pad, pad)
        }

        val title = TextView(this).apply {
            text = "⚡ VeltDeck"
            setTextColor(Color.parseColor("#F4F5F8"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 28f)
            gravity = Gravity.CENTER
        }

        val subtitle = TextView(this).apply {
            text = "Выберите способ подключения к ПК"
            setTextColor(Color.parseColor("#7C8296"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            gravity = Gravity.CENTER
            setPadding(0, dp(6), 0, dp(22))
        }

        statusText = TextView(this).apply {
            text = "Запустите VeltDeck Studio на Windows"
            setTextColor(Color.parseColor("#94A3B8"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            gravity = Gravity.CENTER
            setPadding(0, 0, 0, dp(18))
        }

        val usbBtn = styledButton("🔌 Подключиться по USB (<1 мс)", "#7C3AED").apply {
            setOnClickListener {
                connectTo("http://localhost:8787/?mode=usb")
            }
        }

        ipInput = EditText(this).apply {
            hint = "IP адрес ПК (например 192.168.1.50:8787)"
            setText(prefs.getString("wifi_host", "192.168.1.100:8787"))
            setTextColor(Color.parseColor("#F4F5F8"))
            setHintTextColor(Color.parseColor("#64748B"))
            setPadding(dp(16), dp(14), dp(16), dp(14))
            background = GradientDrawable().apply {
                setColor(Color.parseColor("#11131B"))
                cornerRadius = dp(14).toFloat()
                setStroke(dp(1), Color.parseColor("#2A2F42"))
            }
        }

        val wifiBtn = styledButton("📶 Подключиться по Wi-Fi", "#10B981").apply {
            setOnClickListener {
                val raw = ipInput.text.toString().trim()
                if (raw.isNotEmpty()) {
                    val hostPort = if (raw.contains(":")) raw else "$raw:8787"
                    prefs.edit().putString("wifi_host", hostPort).apply()
                    val url = if (hostPort.startsWith("http")) hostPort else "http://$hostPort/?mode=wifi"
                    connectTo(url)
                }
            }
        }

        val lp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply {
            topMargin = dp(12)
        }

        container.addView(title)
        container.addView(subtitle)
        container.addView(statusText)
        container.addView(usbBtn, lp)
        container.addView(ipInput, lp)
        container.addView(wifiBtn, lp)
        return container
    }

    private fun styledButton(label: String, accentHex: String): Button {
        return Button(this).apply {
            text = label
            isAllCaps = false
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            setPadding(dp(16), dp(14), dp(16), dp(14))
            background = GradientDrawable().apply {
                setColor(Color.parseColor(accentHex))
                cornerRadius = dp(14).toFloat()
            }
        }
    }

    private fun connectTo(url: String) {
        statusText.text = "Подключение к $url…"
        prefs.edit().putString("last_url", url).apply()
        webView.loadUrl(url)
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
            runOnUiThread { applyKeepScreenOn(enabled) }
        }

        @JavascriptInterface
        fun openConnectionMenu() {
            runOnUiThread { connectOverlay.visibility = View.VISIBLE }
        }
    }
}
