package io.github.fluffybento.tuffcord

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.webkit.JavascriptInterface
import android.webkit.PermissionRequest
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.Executors

class MainActivity : Activity() {
    private lateinit var rootLayout: FrameLayout
    private lateinit var webView: WebView
    private lateinit var dataDirPath: String
    private val ioExecutor = Executors.newCachedThreadPool()
    private var fileUploadCallback: ValueCallback<Array<Uri>>? = null
    private var pendingWebPermission: PermissionRequest? = null
    private var statusBarHidden: Boolean = true

    companion object {
        private const val REQ_MEDIA_PERMS = 1001
        private const val REQ_FILE_CHOOSER = 1002
        // Desktop Linux Chromium UA so Discord enables full WebRTC DM Voice/Video Calls & voice channels
        private const val DESKTOP_COMPAT_UA =
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36"
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        // Keep layout clear of notch/punch-hole while hiding status bar cleanly
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            window.attributes.layoutInDisplayCutoutMode =
                WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_NEVER
        }

        rootLayout = FrameLayout(this).apply {
            setBackgroundColor(0xFF070B14.toInt())
        }

        // Apply IME (software keyboard) + nav-bar safe insets cleanly without overlapping status bar
        rootLayout.setOnApplyWindowInsetsListener { view, insets ->
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val nav = insets.getInsets(WindowInsets.Type.navigationBars() or WindowInsets.Type.ime())
                val statusTop = if (statusBarHidden) 0 else insets.getInsets(WindowInsets.Type.statusBars()).top
                view.setPadding(nav.left, statusTop, nav.right, nav.bottom)
            } else {
                @Suppress("DEPRECATION")
                view.setPadding(
                    insets.systemWindowInsetLeft,
                    if (statusBarHidden) 0 else insets.systemWindowInsetTop,
                    insets.systemWindowInsetRight,
                    insets.systemWindowInsetBottom
                )
            }
            insets
        }

        val dir = File(filesDir, "tuffcord")
        dir.mkdirs()
        dataDirPath = dir.absolutePath

        webView = WebView(this)
        webView.setBackgroundColor(0xFF070B14.toInt())

        webView.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            databaseEnabled = true
            mediaPlaybackRequiresUserGesture = false
            allowFileAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
            userAgentString = DESKTOP_COMPAT_UA
            useWideViewPort = true
            loadWithOverviewMode = true
            setSupportZoom(false)
        }

        webView.addJavascriptInterface(TuffcordJsBridge(), "ipc")
        webView.addJavascriptInterface(AndroidHostBridge(), "tuffcordAndroid")

        webView.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(
                view: WebView?,
                request: WebResourceRequest?
            ): Boolean {
                val url = request?.url?.toString() ?: return false
                return if (isEmbeddedHost(url)) {
                    false
                } else {
                    openExternal(url)
                    true
                }
            }

            override fun onPageStarted(view: WebView?, url: String?, favicon: android.graphics.Bitmap?) {
                super.onPageStarted(view, url, favicon)
                if (url != null && isDiscordHost(url)) {
                    injectTuffcord(view)
                }
            }

            override fun onPageFinished(view: WebView?, url: String?) {
                super.onPageFinished(view, url)
                if (url != null && isDiscordHost(url)) {
                    injectTuffcord(view)
                }
            }
        }

        webView.webChromeClient = object : WebChromeClient() {
            override fun onPermissionRequest(request: PermissionRequest?) {
                val req = request ?: return
                val origin = req.origin?.toString() ?: ""
                if (!isDiscordHost(origin)) {
                    req.deny()
                    return
                }

                // Configure Android audio routing for voice calls
                try {
                    val am = getSystemService(Context.AUDIO_SERVICE) as AudioManager
                    am.mode = AudioManager.MODE_IN_COMMUNICATION
                    am.isMicrophoneMute = false
                } catch (_: Exception) {
                }

                val needed = mutableListOf<String>()
                for (res in req.resources) {
                    if (res == PermissionRequest.RESOURCE_AUDIO_CAPTURE &&
                        checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED
                    ) {
                        needed.add(Manifest.permission.RECORD_AUDIO)
                    }
                    if (res == PermissionRequest.RESOURCE_VIDEO_CAPTURE &&
                        checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED
                    ) {
                        needed.add(Manifest.permission.CAMERA)
                    }
                }

                if (needed.isEmpty()) {
                    req.grant(req.resources)
                } else {
                    pendingWebPermission = req
                    requestPermissions(needed.toTypedArray(), REQ_MEDIA_PERMS)
                }
            }

            override fun onShowFileChooser(
                webView: WebView?,
                filePathCallback: ValueCallback<Array<Uri>>?,
                fileChooserParams: FileChooserParams?
            ): Boolean {
                fileUploadCallback?.onReceiveValue(null)
                fileUploadCallback = filePathCallback
                val intent = fileChooserParams?.createIntent() ?: Intent(Intent.ACTION_GET_CONTENT).apply {
                    addCategory(Intent.CATEGORY_OPENABLE)
                    type = "*/*"
                }
                return try {
                    startActivityForResult(intent, REQ_FILE_CHOOSER)
                    true
                } catch (_: Exception) {
                    fileUploadCallback = null
                    false
                }
            }
        }

        rootLayout.addView(
            webView,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        )
        setContentView(rootLayout)
        applySystemBarsVisibility()

        // Proactively ask microphone permission so voice calls don't stall on first ring
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), REQ_MEDIA_PERMS)
        }

        val deepPath = intent?.data?.takeIf { it.scheme == "discord" }?.path
        ioExecutor.execute {
            ensureVencordDownloaded(false)
            val baseUrl = NativeBridge.getStartUrl(dataDirPath)
            val targetUrl = if (!deepPath.isNullOrEmpty() && deepPath != "/") {
                baseUrl.removeSuffix("/channels/@me").removeSuffix("/app") + deepPath
            } else {
                baseUrl
            }
            runOnUiThread {
                webView.loadUrl(targetUrl)
            }
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            applySystemBarsVisibility()
        }
    }

    private fun applySystemBarsVisibility() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false)
            window.insetsController?.let { controller ->
                controller.systemBarsBehavior =
                    WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                if (statusBarHidden) {
                    controller.hide(WindowInsets.Type.statusBars())
                } else {
                    controller.show(WindowInsets.Type.statusBars())
                }
            }
        } else {
            @Suppress("DEPRECATION")
            if (statusBarHidden) {
                window.decorView.systemUiVisibility = (
                    View.SYSTEM_UI_FLAG_FULLSCREEN
                        or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                        or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                        or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    )
            } else {
                window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_VISIBLE
            }
        }
        rootLayout.requestApplyInsets()
    }

    private fun ensureVencordDownloaded(force: Boolean) {
        if (!force && NativeBridge.hasVencordFiles(dataDirPath)) return
        try {
            val js = fetchText("https://github.com/Vendicated/Vencord/releases/download/devbuild/vencordDesktopRenderer.js")
            val css = fetchText("https://github.com/Vendicated/Vencord/releases/download/devbuild/vencordDesktopRenderer.css")
            NativeBridge.saveVencordFiles(dataDirPath, js, css)
        } catch (_: Exception) {
        }
    }

    private fun fetchText(rawUrl: String): String {
        val conn = (java.net.URL(rawUrl).openConnection() as java.net.HttpURLConnection).apply {
            instanceFollowRedirects = true
            connectTimeout = 10000
            readTimeout = 15000
            setRequestProperty("User-Agent", "Tuffcord/1.8.3")
        }
        return conn.inputStream.bufferedReader().use { it.readText() }
    }

    private fun injectTuffcord(view: WebView?) {
        val wv = view ?: return
        val scriptsJson = NativeBridge.buildBootstrapScripts(dataDirPath)
        try {
            val arr = JSONArray(scriptsJson)
            for (i in 0 until arr.length()) {
                val script = arr.getString(i)
                if (script.isNotBlank()) {
                    wv.evaluateJavascript(script, null)
                }
            }
        } catch (_: Exception) {
        }
    }

    inner class AndroidHostBridge {
        @JavascriptInterface
        fun toggleStatusBar(): Boolean {
            statusBarHidden = !statusBarHidden
            runOnUiThread { applySystemBarsVisibility() }
            return statusBarHidden
        }

        @JavascriptInterface
        fun isStatusBarHidden(): Boolean = statusBarHidden
    }

    inner class TuffcordJsBridge {
        @JavascriptInterface
        fun postMessage(payload: String) {
            ioExecutor.execute {
                try {
                    val req = JSONObject(payload)
                    if (req.optString("method") == "TuffcordHttpFetch") {
                        handleHttpFetch(req.optLong("id", 0), req.optJSONObject("args"))
                        return@execute
                    }
                } catch (_: Exception) {
                }

                val replyRaw = NativeBridge.dispatchIpc(dataDirPath, payload)
                try {
                    val obj = JSONObject(replyRaw)
                    val id = obj.optLong("id", 0)
                    val ok = obj.optBoolean("ok", false)
                    val resultVal = obj.opt("result")
                    val resultJson = JSONObject.quote(resultVal?.toString() ?: "")
                    val rawJson = if (resultVal == null || resultVal == JSONObject.NULL) {
                        "null"
                    } else if (resultVal is Boolean || resultVal is Number || resultVal is JSONObject || resultVal is JSONArray) {
                        resultVal.toString()
                    } else {
                        resultJson
                    }
                    val js =
                        "window.__tuffcordResolveIpc && window.__tuffcordResolveIpc($id, $ok, $rawJson);"
                    val action = obj.optString("action", "")
                    runOnUiThread {
                        webView.evaluateJavascript(js, null)
                        when {
                            action == "relaunch" -> webView.reload()
                            action == "repair" -> ioExecutor.execute {
                                ensureVencordDownloaded(true)
                                runOnUiThread { webView.reload() }
                            }
                            action.startsWith("open_external:") -> {
                                openExternal(action.removePrefix("open_external:"))
                            }
                        }
                    }
                } catch (_: Exception) {
                }
            }
        }

        private fun handleHttpFetch(id: Long, args: JSONObject?) {
            try {
                val rawUrl = args?.optString("url", "") ?: ""
                val uri = Uri.parse(rawUrl)
                if (uri.scheme != "https") throw IllegalArgumentException("Only HTTPS allowed")
                val host = (uri.host ?: "").lowercase()
                val allowed = host == "vencord.dev" ||
                    host.endsWith(".vencord.dev") ||
                    host == "raw.githubusercontent.com" ||
                    host == "gist.githubusercontent.com" ||
                    host == "api.github.com" ||
                    host.endsWith(".github.io")
                if (!allowed) throw SecurityException("Blocked external host: $host")

                val method = (args?.optString("method", "GET") ?: "GET").uppercase()
                val conn = (java.net.URL(rawUrl).openConnection() as java.net.HttpURLConnection).apply {
                    requestMethod = method
                    instanceFollowRedirects = true
                    connectTimeout = 10000
                    readTimeout = 15000
                    setRequestProperty("User-Agent", "Tuffcord/1.8.3")
                    setRequestProperty("Origin", "https://discord.com")
                    val hdrs = args?.optJSONObject("headers")
                    if (hdrs != null) {
                        val keys = hdrs.keys()
                        while (keys.hasNext()) {
                            val k = keys.next()
                            val kl = k.lowercase()
                            if (kl != "host" && kl != "content-length" && kl != "origin") {
                                setRequestProperty(k, hdrs.optString(k, ""))
                            }
                        }
                    }
                    val body = args?.opt("body")
                    if (body != null && body != JSONObject.NULL) {
                        doOutput = true
                        outputStream.use { it.write(body.toString().toByteArray(Charsets.UTF_8)) }
                    }
                }

                val status = conn.responseCode
                val statusText = conn.responseMessage ?: ""
                val stream = if (status in 200..399) conn.inputStream else conn.errorStream
                val bytes = stream?.use { it.readBytes() } ?: ByteArray(0)
                val b64 = android.util.Base64.encodeToString(bytes, android.util.Base64.NO_WRAP)

                val outHeaders = JSONArray()
                conn.headerFields.forEach { (k, values) ->
                    if (k != null) {
                        values.forEach { v ->
                            outHeaders.put(JSONArray().put(k).put(v))
                        }
                    }
                }

                val resObj = JSONObject()
                    .put("status", status)
                    .put("statusText", statusText)
                    .put("headers", outHeaders)
                    .put("bodyBase64", b64)
                val js = "window.__tuffcordResolveIpc && window.__tuffcordResolveIpc($id, true, $resObj);"
                runOnUiThread { webView.evaluateJavascript(js, null) }
            } catch (e: Exception) {
                val errJson = JSONObject.quote(e.message ?: "HTTP fetch failed")
                val js = "window.__tuffcordResolveIpc && window.__tuffcordResolveIpc($id, false, $errJson);"
                runOnUiThread { webView.evaluateJavascript(js, null) }
            }
        }
    }

    private fun isDiscordHost(url: String): Boolean {
        val host = Uri.parse(url).host?.lowercase() ?: return false
        return host == "discord.com" || host.endsWith(".discord.com")
    }

    private fun isEmbeddedHost(url: String): Boolean {
        val host = Uri.parse(url).host?.lowercase() ?: return false
        return isDiscordHost(url) ||
            host == "hcaptcha.com" || host.endsWith(".hcaptcha.com") ||
            host == "recaptcha.net" || host.endsWith(".recaptcha.net")
    }

    private fun openExternal(url: String) {
        try {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
        } catch (_: Exception) {
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_MEDIA_PERMS) {
            val req = pendingWebPermission
            pendingWebPermission = null
            if (req != null) {
                if (grantResults.isNotEmpty() && grantResults.any { it == PackageManager.PERMISSION_GRANTED }) {
                    req.grant(req.resources)
                } else {
                    req.deny()
                }
            }
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_FILE_CHOOSER) {
            val res = WebChromeClient.FileChooserParams.parseResult(resultCode, data)
            fileUploadCallback?.onReceiveValue(res)
            fileUploadCallback = null
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        if (this::webView.isInitialized && webView.canGoBack()) {
            webView.goBack()
        } else {
            @Suppress("DEPRECATION")
            super.onBackPressed()
        }
    }
}
