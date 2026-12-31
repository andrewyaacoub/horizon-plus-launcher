package dev.horizon.android

import android.app.ActivityManager
import android.app.AlertDialog
import android.app.NativeActivity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.system.Os
import android.text.InputType
import android.view.KeyEvent
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup.LayoutParams
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.widget.Toast
import java.io.File
import java.nio.file.Files
import java.nio.file.LinkOption
import kotlin.concurrent.thread

/** The Android services used by the Rust GPUI platform in android/src/java.rs. */
class LauncherActivity : NativeActivity() {
    companion object {
        // Registered together by Rust before it calls ready().
        @JvmStatic private external fun typed(back: Int, text: String)
        @JvmStatic private external fun enter()
        @JvmStatic private external fun placed(x: Int, y: Int)
        @JvmStatic private external fun safeInsets(left: Int, top: Int, right: Int, bottom: Int)
        @JvmStatic private external fun picked(id: Long, files: Array<String>)
        @JvmStatic private external fun opened(file: String)

        private const val IMPORT = 1
        private const val EXPORT = 2
    }

    private lateinit var surface: SurfaceView
    private var bridgeReady = false
    private var editing = false
    private var picking: Long? = null
    private var exporting: File? = null
    private var taskLabel: String? = null

    override fun onCreate(state: Bundle?) {
        // NativeActivity starts the Rust thread during super.onCreate().
        Os.setenv("HOME", filesDir.absolutePath, true)
        Os.setenv("TMPDIR", cacheDir.absolutePath, true)
        Os.setenv("HORIZON_ANDROID_APK", applicationInfo.sourceDir, true)
        Os.setenv("HORIZON_ANDROID_PROGRAMS", applicationInfo.nativeLibraryDir, true)
        Os.setenv("HORIZON_LAUNCHER_NO_SELF_UPDATE", "1", true)
        super.onCreate(state)

        // Keep NativeActivity's input queue. Before attachment, route its surface callbacks
        // to a single view that can resize above the IME and inside landscape cutouts.
        window.takeSurface(null)
        configureFullscreen()
        val content = requireNotNull(findViewById<View>(android.R.id.content))
        if (Build.VERSION.SDK_INT >= 30) {
            // Android 15 enforces edge-to-edge for target SDK 35. Older releases need
            // the compatibility call, whose API was deprecated once that became automatic.
            if (Build.VERSION.SDK_INT < 35) configureLegacyEdgeToEdge()
            content.setOnApplyWindowInsetsListener { view, insets ->
                // Only the keyboard resizes the native surface. System bars overlay the
                // scene when swiped in, and cutout safety is applied to the Rust controls.
                val ime = insets.getInsets(WindowInsets.Type.ime())
                if (view.paddingBottom != ime.bottom) view.setPadding(0, 0, 0, ime.bottom)
                reportSafeInsets(insets)
                WindowInsets.CONSUMED
            }
        } else {
            // Fullscreen windows on older Android versions do not reliably adjustResize.
            // Keep the editor visible using the keyboard's visible display frame instead.
            val visible = Rect()
            content.viewTreeObserver.addOnGlobalLayoutListener {
                content.getWindowVisibleDisplayFrame(visible)
                val hidden = (window.decorView.height - visible.bottom).coerceAtLeast(0)
                val keyboard = if (hidden > 100 * resources.displayMetrics.density) hidden else 0
                if (content.paddingBottom != keyboard) content.setPadding(0, 0, 0, keyboard)
                content.rootWindowInsets?.let(::reportSafeInsets)
            }
        }
        surface = object : SurfaceView(this) {
            override fun onCheckIsTextEditor() = editing

            override fun onCreateInputConnection(info: EditorInfo): InputConnection? {
                if (!editing) return null
                info.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                info.imeOptions = EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_FULLSCREEN or
                    EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
                info.initialSelStart = 0
                info.initialSelEnd = 0
                return Typing(this)
            }
        }
        surface.holder.addCallback(this)
        surface.isFocusableInTouchMode = true
        addContentView(surface, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
    }

    @Suppress("DEPRECATION")
    private fun configureLegacyEdgeToEdge() {
        window.setDecorFitsSystemWindows(false)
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

    private fun reportSafeInsets(insets: WindowInsets) {
        if (!bridgeReady) return
        val cutout = if (Build.VERSION.SDK_INT >= 28) insets.displayCutout else null
        safeInsets(cutout?.safeInsetLeft ?: 0, cutout?.safeInsetTop ?: 0,
            cutout?.safeInsetRight ?: 0, cutout?.safeInsetBottom ?: 0)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) configureFullscreen()
    }

    override fun onResume() {
        super.onResume()
        configureFullscreen()
    }

    fun ready() = runOnUiThread {
        bridgeReady = true
        surface.rootWindowInsets?.let(::reportSafeInsets)
        surface.requestApplyInsets()
        val position = IntArray(2)
        fun report() {
            surface.getLocationInWindow(position)
            placed(position[0], position[1])
        }
        surface.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> report() }
        if (surface.isLaidOut) report()
    }

    fun keyboard(shown: Boolean) = runOnUiThread {
        val ime = getSystemService(InputMethodManager::class.java) ?: return@runOnUiThread
        editing = shown
        if (shown) surface.requestFocus()
        ime.restartInput(surface)
        if (shown) ime.showSoftInput(surface, 0)
        else {
            ime.hideSoftInputFromWindow(surface.windowToken, 0)
            configureFullscreen()
        }
    }

    // GPUI owns the field and caret. Keep just the IME's edits since the last tap. Android
    // may replace a composing word many times, and Rust counts backspaces in code points.
    private inner class Typing(view: View) : BaseInputConnection(view, true) {
        private var previous = ""

        override fun endBatchEdit(): Boolean {
            val next = editable?.toString().orEmpty()
            if (next != previous) {
                val keep = previous.commonPrefixWith(next).length
                typed(previous.codePointCount(keep, previous.length), next.substring(keep))
                previous = next
            }
            return super.endBatchEdit()
        }

        override fun commitText(text: CharSequence, newCursorPosition: Int): Boolean {
            if (text.toString() == "\n") return performEditorAction(EditorInfo.IME_ACTION_DONE)
            return super.commitText(text, newCursorPosition)
        }

        override fun deleteSurroundingText(before: Int, after: Int): Boolean {
            if (before > 0 && previous.isEmpty()) typed(1, "")
            val split = previous.length - before
            val pair = split in 1 until previous.length &&
                Character.isSurrogatePair(previous[split - 1], previous[split])
            return super.deleteSurroundingText(if (pair) before + 1 else before, after)
        }

        override fun deleteSurroundingTextInCodePoints(before: Int, after: Int): Boolean {
            if (before > 0 && previous.isEmpty()) typed(1, "")
            return super.deleteSurroundingTextInCodePoints(before, after)
        }

        override fun sendKeyEvent(event: KeyEvent): Boolean {
            if (event.keyCode != KeyEvent.KEYCODE_DEL && event.keyCode != KeyEvent.KEYCODE_ENTER) {
                return super.sendKeyEvent(event)
            }
            if (event.action == KeyEvent.ACTION_DOWN) {
                if (event.keyCode == KeyEvent.KEYCODE_ENTER) return performEditorAction(0)
                finishComposingText()
                deleteSurroundingTextInCodePoints(1, 0)
            }
            return true
        }

        override fun performEditorAction(action: Int): Boolean {
            enter()
            keyboard(false)
            return true
        }
    }

    fun copy(text: String) {
        getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText(null, text))
    }

    fun pasted(): String? {
        val clip = getSystemService(ClipboardManager::class.java)?.primaryClip ?: return null
        return if (clip.itemCount > 0) clip.getItemAt(0).text?.toString() else null
    }

    fun browse(url: String) = runOnUiThread {
        val uri = Uri.parse(url)
        if ((uri.scheme == "http" || uri.scheme == "https") && !uri.host.isNullOrEmpty()) {
            try {
                startActivity(Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE))
            } catch (_: ActivityNotFoundException) {
                // The device has no browser.
            } catch (_: SecurityException) {
                // This profile cannot open the link.
            }
        }
    }

    fun pick(id: Long, folder: Boolean, several: Boolean) = runOnUiThread {
        if (folder) {
            showFolder(filesDir, id)
        } else if (picking != null) {
            picked(id, emptyArray())
        } else {
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = "*/*"
                putExtra(Intent.EXTRA_ALLOW_MULTIPLE, several)
            }
            if (request(intent, IMPORT)) picking = id else picked(id, emptyArray())
        }
    }

    // A tree URI is not a filesystem path. Rust needs a writable directory it can reopen.
    // Keep directory navigation inside HOME and use Android's picker for individual files.
    private fun showFolder(dir: File, id: Long?) {
        thread {
            val entries = document {
                require(dir.canonicalFile.toPath().startsWith(filesDir.canonicalFile.toPath()))
                val names = checkNotNull(dir.listFiles()).mapNotNull { file ->
                    when {
                        Files.isSymbolicLink(file.toPath()) -> null
                        file.isDirectory -> file.name + "/"
                        id == null && file.isFile -> file.name
                        else -> null
                    }
                }.sorted()
                if (dir.canonicalFile == filesDir.canonicalFile) names else listOf("..") + names
            }
            runOnUiThread {
                if (isDestroyed || isFinishing) return@runOnUiThread
                if (entries != null) folderDialog(dir, id, entries.toTypedArray())
                else if (id != null) picked(id, emptyArray())
            }
        }
    }

    private fun folderDialog(dir: File, id: Long?, names: Array<String>) {
        fun cancel() { if (id != null) picked(id, emptyArray()) }
        val dialog = AlertDialog.Builder(this).setTitle(dir.name)
            .setNegativeButton(android.R.string.cancel) { _, _ -> cancel() }
            .setOnCancelListener { cancel() }
            .setItems(names) { _, index ->
                val name = names[index]
                when {
                    name == ".." -> showFolder(requireNotNull(dir.parentFile), id)
                    name.endsWith('/') -> showFolder(File(dir, name), id)
                    else -> reveal(File(dir, name).path)
                }
            }
        if (id != null) {
            dialog.setPositiveButton(android.R.string.ok) { _, _ -> picked(id, arrayOf(dir.path)) }
        }
        dialog.show()
    }

    fun reveal(path: String) = runOnUiThread {
        val file = document {
            val local = File(path).canonicalFile
            require(local.toPath().startsWith(filesDir.canonicalFile.toPath()))
            local
        } ?: return@runOnUiThread
        if (file.isDirectory) {
            showFolder(file, null)
        } else if (file.isFile && exporting == null) {
            val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = "application/octet-stream"
                putExtra(Intent.EXTRA_TITLE, file.name)
            }
            if (request(intent, EXPORT)) exporting = file
        }
    }

    private fun request(intent: Intent, code: Int) = document {
        startActivityForResult(intent, code)
        true
    } ?: false

    override fun onActivityResult(code: Int, result: Int, data: Intent?) {
        super.onActivityResult(code, result, data)
        val answer = data?.takeIf { result == RESULT_OK }
        when (code) {
            IMPORT -> {
                val id = picking ?: return
                picking = null
                val clip = answer?.clipData
                val uris = if (clip == null) listOfNotNull(answer?.data) else
                    (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
                thread {
                    val paths = uris.mapNotNull { uri -> document { importFile(uri) } }
                    runOnUiThread { if (!isDestroyed) picked(id, paths.toTypedArray()) }
                }
            }
            EXPORT -> {
                val file = exporting ?: return
                exporting = null
                val uri = answer?.data ?: return
                thread {
                    document {
                        require(uri.scheme == "content" && file.canonicalFile == file)
                        Files.newInputStream(file.toPath(), LinkOption.NOFOLLOW_LINKS).use { source ->
                            checkNotNull(contentResolver.openOutputStream(uri)).use { source.copyTo(it) }
                        }
                    }
                }
            }
        }
    }

    private fun importFile(uri: Uri): String {
        require(uri.scheme == "content")
        val columns = arrayOf(OpenableColumns.DISPLAY_NAME)
        val name = contentResolver.query(uri, columns, null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0) else null
        } ?: "document"
        require(name.isNotBlank() && name != "." && name != ".." && name == File(name).name)
        require(name.none { it == '\\' || it.isISOControl() })
        // Isolate each import, including files with identical provider-supplied names.
        val dir = Files.createTempDirectory(cacheDir.toPath(), "import-")
        val file = dir.resolve(name)
        try {
            checkNotNull(contentResolver.openInputStream(uri)).use { Files.copy(it, file) }
            return file.toString()
        } catch (error: Exception) {
            Files.deleteIfExists(file)
            Files.deleteIfExists(dir)
            throw error
        }
    }

    private fun <T> document(action: () -> T): T? = try {
        action()
    } catch (_: Exception) {
        documentError()
        null
    }

    private fun documentError() = runOnUiThread {
        Toast.makeText(this, R.string.document_error, Toast.LENGTH_SHORT).show()
    }

    // Show background progress in Recents without requesting notification permission.
    fun working(title: String, thousandths: Int) = runOnUiThread {
        val label = when {
            title.isEmpty() -> applicationInfo.loadLabel(packageManager).toString()
            thousandths in 1..1000 -> title + " " + (thousandths / 10) + "%"
            else -> title
        }
        if (taskLabel != label) {
            taskLabel = label
            val description = if (Build.VERSION.SDK_INT >= 33) {
                ActivityManager.TaskDescription.Builder().setLabel(label).build()
            } else legacyTaskDescription(label)
            setTaskDescription(description)
        }
    }

    @Suppress("DEPRECATION")
    private fun legacyTaskDescription(label: String) = ActivityManager.TaskDescription(label)

    // The launcher-only app has no separate game process to ask about.
    fun crash(): ByteArray? = null
}
