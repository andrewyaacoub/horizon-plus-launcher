package dev.horizon.android

import android.app.NativeActivity
import android.content.Context
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.system.Os
import android.util.Log
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.StandardCopyOption
import kotlin.system.exitProcess

/** One native game per process. The Rust host records completion and exits this process. */
class GameActivity : NativeActivity() {
    override fun onCreate(state: Bundle?) {
        var play: File? = null
        try {
            // NativeActivity creates the Rust thread in super.onCreate(). Bootstrap must be
            // complete before then, including room for the guest's 128 MiB stack.
            play = GameSession.folder(this, intent.getStringExtra(GameSession.EXTRA_PLAY))
            GameSession.environment(play).forEach { (name, value) -> Os.setenv(name, value, true) }
            Os.setenv("HOME", filesDir.canonicalPath, true)
            Os.setenv("TMPDIR", cacheDir.canonicalPath, true)
            Os.setenv("HORIZON_ANDROID_APK", applicationInfo.sourceDir, true)
            Os.setenv("HORIZON_ANDROID_PROGRAMS", applicationInfo.nativeLibraryDir, true)
            Os.setenv("HORIZON_ANDROID_PLAY", play.path, true)
            Os.setenv("RUST_MIN_STACK", "150994944", true)
            super.onCreate(state)
            configureFullscreen()
        } catch (error: Exception) {
            if (play != null) GameSession.failed(play, error)
            else Log.e("HorizonGame", "Invalid Android game session", error)
            terminate()
        } catch (error: LinkageError) {
            if (play != null) GameSession.failed(play, error)
            else Log.e("HorizonGame", "Missing Android game library", error)
            terminate()
        }
    }

    @Suppress("DEPRECATION")
    private fun configureFullscreen() {
        if (Build.VERSION.SDK_INT >= 28) {
            window.attributes = window.attributes.apply {
                layoutInDisplayCutoutMode = if (Build.VERSION.SDK_INT >= 30)
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
                else WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            }
        }
        if (Build.VERSION.SDK_INT >= 30) {
            if (Build.VERSION.SDK_INT < 35) window.setDecorFitsSystemWindows(false)
            window.insetsController?.apply {
                systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                hide(WindowInsets.Type.systemBars())
            }
        } else {
            window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_LAYOUT_STABLE or
                View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or
                View.SYSTEM_UI_FLAG_FULLSCREEN or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) configureFullscreen()
    }

    override fun onResume() {
        super.onResume()
        configureFullscreen()
    }

    private fun terminate(): Nothing {
        // A native activity owns process-global state, including winit's single event loop.
        // Reusing a failed process for another launch is unsafe.
        Process.killProcess(Process.myPid())
        exitProcess(1)
    }
}

/** Shared protocol with launcher/src/android.rs and the Android Rust host. */
internal object GameSession {
    const val EXTRA_PLAY = "dev.horizon.android.PLAY"

    fun folder(context: Context, path: String?): File {
        require(path != null && File(path).isAbsolute) { "The game session folder is missing." }
        val home = context.filesDir.canonicalFile
        val expected = File(home, "play")
        require(Files.isDirectory(expected.toPath(), LinkOption.NOFOLLOW_LINKS) &&
            File(path).canonicalFile == expected) { "The game session must be in app-private storage." }
        for (name in listOf("arguments.json", "environment.json")) {
            val file = File(expected, name)
            require(Files.isRegularFile(file.toPath(), LinkOption.NOFOLLOW_LINKS) &&
                file.length() <= 1024 * 1024) { "The game session has invalid $name." }
        }
        return expected
    }

    fun environment(play: File): Map<String, String> {
        val json = JSONObject(File(play, "environment.json").readText(Charsets.UTF_8))
        val values = linkedMapOf<String, String>()
        for (name in json.keys()) {
            require(name.matches(Regex("[A-Za-z_][A-Za-z0-9_]*")) && allowed(name)) {
                "The game session contains a forbidden environment variable."
            }
            val value = json.get(name)
            require(value is String && '\u0000' !in value) { "The game session environment is invalid." }
            values[name] = value
        }
        return values
    }

    private fun allowed(name: String): Boolean =
        (name.startsWith("HORIZON_") && name != "HORIZON_HOME" &&
            !name.startsWith("HORIZON_ANDROID_") && !name.startsWith("HORIZON_LAUNCHER_")) ||
            name.startsWith("INST_") || name.startsWith("WGPU_") || name == "RUST_LOG"

    fun failed(play: File, error: Throwable) {
        Log.e("HorizonGame", "Could not start Android game", error)
        try {
            File(play, "stderr.log").appendText("Could not start Android game. ${error.message}\n")
            Os.chmod(File(play, "stderr.log").path, 384)
        } catch (writeError: Exception) {
            Log.e("HorizonGame", "Could not write game startup log", writeError)
        }
        var temporary: File? = null
        try {
            // AtomicFile wrote directly to the base path on older supported Android
            // releases. A same-directory atomic rename also protects the Rust reader.
            temporary = File.createTempFile(".ended-", ".tmp", play)
            FileOutputStream(temporary).use { stream ->
                Os.fchmod(stream.fd, 384)
                stream.write("1\n".toByteArray(Charsets.UTF_8))
                stream.fd.sync()
            }
            Files.move(temporary.toPath(), File(play, "ended").toPath(),
                StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        } catch (writeError: Exception) {
            Log.e("HorizonGame", "Could not record game startup failure", writeError)
        } finally {
            temporary?.delete()
        }
    }
}
