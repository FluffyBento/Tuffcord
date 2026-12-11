package io.github.fluffybento.tuffcord

object NativeBridge {
    init {
        System.loadLibrary("tuffcord_mobile")
    }

    external fun hasVencordFiles(dataDir: String): Boolean
    external fun saveVencordFiles(dataDir: String, js: String, css: String)
    external fun buildBootstrapScripts(dataDir: String): String
    external fun dispatchIpc(dataDir: String, payload: String): String
    external fun getStartUrl(dataDir: String): String
}
