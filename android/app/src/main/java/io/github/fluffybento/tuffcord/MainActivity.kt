package io.github.fluffybento.tuffcord

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import android.webkit.JavascriptInterface
import android.webkit.PermissionRequest
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.Executors

class MainActivity : Activity() {
    private lateinit var webView: WebView
    private lateinit var dataDirPath: String
    private val ioExecutor = Executors.newCachedThreadPool()
    private var fileUploadCallback: ValueCallback<Array<Uri>>? = null
    private var pendingWebPermission: PermissionRequest? = null

    companion object {
        private const val REQ_MEDIA_PERMS = 1001
        private const val REQ_FILE_CHOOSER = 1002
        private const val MOBILE_UA =
            "Mozilla/5.0 (Linux; Android 15; Mobile) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Mobile Safari/537.36"
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val dir = File(filesDir, "tuffcord")
        dir.mkdirs()
        dataDirPath = dir.absolutePath

        webView = WebView(this)
        webView.setBackgroundColor(0xFF0B0D14.toInt())

        webView.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            databaseEnabled = true
            mediaPlaybackRequiresUserGesture = false
            allowFileAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
            userAgentString = MOBILE_UA
            useWideViewPort = true
            loadWithOverviewMode = true
        }

        webView.addJavascriptInterface(TuffcordJsBridge(), "ipc")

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

        setContentView(webView)

        val deepPath = intent?.data?.takeIf { it.scheme == "discord" }?.path
        ioExecutor.execute {
            ensureVencordDownloaded(false)
            val baseUrl = NativeBridge.getStartUrl(dataDirPath)
            val targetUrl = if (!deepPath.isNullOrEmpty() && deepPath != "/") {
                baseUrl.removeSuffix("/app") + deepPath
            } else {
                baseUrl
            }
            runOnUiThread {
                webView.loadUrl(targetUrl)
            }
        }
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
            setRequestProperty("User-Agent", "Tuffcord/1.8.1")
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

    inner class TuffcordJsBridge {
        @JavascriptInterface
        fun postMessage(payload: String) {
            ioExecutor.execute {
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
                if (grantResults.isNotEmpty() && grantResults.all { it == PackageManager.PERMISSION_GRANTED }) {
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
