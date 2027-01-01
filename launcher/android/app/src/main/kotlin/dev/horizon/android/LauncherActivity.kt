package dev.horizon.android

import android.app.ActivityManager
import android.app.AlertDialog
import android.app.ApplicationExitInfo
import android.app.NativeActivity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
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
import java.lang.ref.WeakReference
import java.nio.file.Files
import java.nio.file.LinkOption
import java.util.UUID
import java.util.concurrent.Executors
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
        private const val STATE_PROCESS = "documents.process"
        private const val STATE_EXPORT = "documents.export"
        private const val STATE_IMPORTS = "documents.imports"
        private const val STATE_OPENED = "documents.opened"
        private val process = UUID.randomUUID().toString()
        private val main = Handler(Looper.getMainLooper())
        private val documents = Executors.newSingleThreadExecutor { work ->
            Thread(work, "Horizon documents").apply { isDaemon = true }
        }
        // Only the main thread touches these. Workers use the application context and
        // deliver to the current activity after its native bridge has been registered.
        private var current = WeakReference<LauncherActivity>(null)
        private var picking: PickRequest? = null
        private var exporting: File? = null
        private val importing = linkedSetOf<Uri>()
        private val waitingOpened = mutableListOf<String>()
        private val waitingPicked = mutableListOf<Pair<Long, Array<String>>>()
    }

    private data class PickRequest(val id: Long, val several: Boolean, var folder: File? = null)

    private lateinit var surface: SurfaceView
    private var bridgeReady = false
    private var editing = false
    private var folderDialog: AlertDialog? = null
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
        current = WeakReference(this)
        // A recreated activity in this process already has its transfers. After process
        // death, only incoming files and exports can resume. Rust picker futures are gone.
        if (state != null && state.getString(STATE_PROCESS) != process) {
            exporting = state.getString(STATE_EXPORT)?.let { document { privateFile(it) } }
            waitingOpened += state.getStringArrayList(STATE_OPENED).orEmpty().filter {
                document { privateFile(it).isFile } == true
            }
            importIncoming(state.getStringArrayList(STATE_IMPORTS).orEmpty().map(Uri::parse))
        }
        if (state == null) receive(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        receive(intent)
    }

    override fun onSaveInstanceState(state: Bundle) {
        state.putString(STATE_PROCESS, process)
        state.putString(STATE_EXPORT, exporting?.path)
        state.putStringArrayList(STATE_IMPORTS, ArrayList(importing.map(Uri::toString)))
        state.putStringArrayList(STATE_OPENED, ArrayList(waitingOpened))
        super.onSaveInstanceState(state)
    }

    override fun onDestroy() {
        bridgeReady = false
        folderDialog?.dismiss()
        if (current.get() === this) {
            current.clear()
            if (isFinishing) {
                picking = null
                exporting = null
                waitingPicked.clear()
            }
        }
        super.onDestroy()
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
        flushDocuments()
        picking?.let { request -> request.folder?.let { showFolder(it, request.id) } }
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
                Toast.makeText(this, R.string.browser_error, Toast.LENGTH_LONG).show()
            } catch (_: SecurityException) {
                Toast.makeText(this, R.string.browser_error, Toast.LENGTH_LONG).show()
            }
        }
    }

    // Rust calls from its window thread. Validation is synchronous so launch errors can be
    // returned immediately, while Android activity work stays on the main thread.
    fun openGame(folder: String, built: String?): String? {
        if (built != null) return "This Android package cannot load a separately compiled native mod build."
        val play = try {
            GameSession.folder(applicationContext, folder)
        } catch (error: Exception) {
            return error.message ?: "The Android game session is invalid."
        }
        runOnUiThread {
            try {
                check(!isDestroyed && !isFinishing) { "The launcher activity is closing." }
                startActivity(Intent(this, GameActivity::class.java).apply {
                    putExtra(GameSession.EXTRA_PLAY, play.path)
                })
            } catch (error: Exception) {
                GameSession.failed(play, error)
            }
        }
        return null
    }

    fun pick(id: Long, folder: Boolean, several: Boolean) = runOnUiThread {
        if (picking != null) {
            finishPick(id, emptyArray())
        } else if (folder) {
            picking = PickRequest(id, several, filesDir)
            showFolder(filesDir, id)
        } else {
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = "*/*"
                putExtra(Intent.EXTRA_ALLOW_MULTIPLE, several)
            }
            picking = PickRequest(id, several)
            if (!request(intent, IMPORT)) finishPick(id, emptyArray())
        }
    }

    private fun finishPick(id: Long, paths: Array<String>) {
        if (picking?.id == id) picking = null
        waitingPicked += id to paths
        current.get()?.flushDocuments()
    }

    private fun flushDocuments() {
        if (!bridgeReady || isDestroyed || isFinishing || current.get() !== this) return
        val picks = waitingPicked.toList()
        waitingPicked.clear()
        for ((id, paths) in picks) picked(id, paths)
        val files = waitingOpened.toList()
        waitingOpened.clear()
        for (path in files) opened(path)
    }

    @Suppress("DEPRECATION")
    private fun receive(intent: Intent) {
        if (intent.action !in listOf(Intent.ACTION_VIEW, Intent.ACTION_SEND, Intent.ACTION_SEND_MULTIPLE)) {
            return
        }
        val uris = document {
            val streams = when (intent.action) {
                Intent.ACTION_VIEW -> listOfNotNull(intent.data)
                Intent.ACTION_SEND -> listOfNotNull(if (Build.VERSION.SDK_INT >= 33)
                    intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                    else intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))
                Intent.ACTION_SEND_MULTIPLE -> if (Build.VERSION.SDK_INT >= 33)
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
                    else intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
                else -> emptyList()
            }
            val clip = intent.clipData
            streams + if (clip == null) emptyList() else
                (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
        } ?: return
        importIncoming(uris.distinct())
    }

    private fun importIncoming(uris: List<Uri>) {
        val context = applicationContext
        for (uri in uris) {
            if (!importing.add(uri)) continue
            documents.execute {
                val path = try { importFile(context, uri) } catch (_: Exception) {
                    documentError(context)
                    null
                }
                main.post {
                    importing.remove(uri)
                    if (path != null) waitingOpened += path
                    current.get()?.flushDocuments()
                }
            }
        }
    }

    // A tree URI is not a filesystem path. Rust needs a writable directory it can reopen.
    // Keep directory navigation inside HOME and use Android's picker for individual files.
    private fun showFolder(dir: File, id: Long?) {
        if (id != null && picking?.id == id) picking?.folder = dir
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
                else if (id != null) finishPick(id, emptyArray())
            }
        }
    }

    private fun folderDialog(dir: File, id: Long?, names: Array<String>) {
        fun cancel() { if (id != null) finishPick(id, emptyArray()) }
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
            dialog.setPositiveButton(android.R.string.ok) { _, _ -> finishPick(id, arrayOf(dir.path)) }
        }
        folderDialog?.dismiss()
        folderDialog = dialog.show()
    }

    fun reveal(path: String) = runOnUiThread {
        val file = document { privateFile(path) } ?: return@runOnUiThread
        if (file.isDirectory) {
            showFolder(file, null)
        } else if (file.isFile && exporting == null) {
            val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = "application/octet-stream"
                putExtra(Intent.EXTRA_TITLE, file.name)
            }
            exporting = file
            if (!request(intent, EXPORT)) exporting = null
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
                val pick = picking ?: return
                picking = null
                val clip = answer?.clipData
                val uris = if (clip == null) listOfNotNull(answer?.data) else
                    (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
                val chosen = uris.distinct().let { if (pick.several) it else it.take(1) }
                val context = applicationContext
                documents.execute {
                    val paths = chosen.mapNotNull { uri ->
                        try { importFile(context, uri) } catch (_: Exception) {
                            documentError(context)
                            null
                        }
                    }
                    main.post { finishPick(pick.id, paths.toTypedArray()) }
                }
            }
            EXPORT -> {
                val file = exporting ?: return
                exporting = null
                val uri = answer?.data ?: return
                val context = applicationContext
                documents.execute {
                    try {
                        require(uri.scheme == "content" && privateFile(file.path) == file)
                        Files.newInputStream(file.toPath(), LinkOption.NOFOLLOW_LINKS).use { source ->
                            checkNotNull(context.contentResolver.openOutputStream(uri, "wt")).use {
                                source.copyTo(it)
                            }
                        }
                    } catch (_: Exception) {
                        documentError(context)
                    }
                }
            }
        }
    }

    private fun privateFile(path: String): File {
        val file = File(path).canonicalFile
        require(file.toPath().startsWith(filesDir.canonicalFile.toPath()))
        return file
    }

    private fun importFile(context: Context, uri: Uri): String {
        require(uri.scheme == "content" && !DocumentsContract.isTreeUri(uri))
        val resolver = context.contentResolver
        require(resolver.getType(uri) != DocumentsContract.Document.MIME_TYPE_DIR)
        val columns = arrayOf(OpenableColumns.DISPLAY_NAME)
        val displayName = try {
            resolver.query(uri, columns, null, null, null)?.use { cursor ->
                val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (index >= 0 && cursor.moveToFirst()) cursor.getString(index) else null
            }
        } catch (_: Exception) { null }
        val name = importName(displayName ?: uri.lastPathSegment ?: "document")
        // Isolate each import, including files with identical provider-supplied names.
        // Native jobs may outlive the activity, so Android must not evict a cache file.
        val imports = Files.createDirectories(File(context.filesDir, "imports").toPath())
        val dir = Files.createTempDirectory(imports, "import-")
        val file = dir.resolve(name)
        try {
            checkNotNull(resolver.openInputStream(uri)).use { Files.copy(it, file) }
            return file.toString()
        } catch (error: Exception) {
            Files.deleteIfExists(file)
            Files.deleteIfExists(dir)
            throw error
        }
    }

    private fun importName(displayName: String): String {
        val name = displayName.map { char ->
            if (char == '/' || char == '\\' || char.isISOControl()) '_' else char
        }.joinToString("").trim().takeUnless { it.isEmpty() || it == "." || it == ".." }
            ?: return "document"
        if (name.toByteArray(Charsets.UTF_8).size <= 240) return name
        // Keep the extension used by the native import classifier, within NAME_MAX.
        val dot = name.lastIndexOf('.')
        val extension = if (dot > 0 && name.length - dot <= 25) name.substring(dot) else ""
        val budget = 240 - extension.toByteArray(Charsets.UTF_8).size
        var end = 0
        var bytes = 0
        val base = name.removeSuffix(extension)
        while (end < base.length) {
            val next = end + Character.charCount(base.codePointAt(end))
            val size = base.substring(end, next).toByteArray(Charsets.UTF_8).size
            if (bytes + size > budget) break
            bytes += size
            end = next
        }
        return base.substring(0, end) + extension
    }

    private fun <T> document(action: () -> T): T? = try {
        action()
    } catch (_: Exception) {
        documentError()
        null
    }

    private fun documentError(context: Context = applicationContext) = main.post {
        Toast.makeText(context, R.string.document_error, Toast.LENGTH_SHORT).show()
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

    // Android 11 and newer retain app-owned process exit records. Match both PID and
    // launch time so a crash from an earlier game cannot be attached to this session.
    fun crash(): ByteArray? {
        if (Build.VERSION.SDK_INT < 30) return null
        return try {
            val started = File(filesDir, "play/started")
            val pid = started.readText().trim().toIntOrNull() ?: return null
            val manager = getSystemService(ActivityManager::class.java) ?: return null
            val record = manager.getHistoricalProcessExitReasons(packageName, pid, 8).firstOrNull {
                it.processName == "$packageName:game" && it.pid == pid &&
                    it.timestamp >= started.lastModified() &&
                    it.reason in listOf(ApplicationExitInfo.REASON_CRASH,
                        ApplicationExitInfo.REASON_CRASH_NATIVE, ApplicationExitInfo.REASON_ANR,
                        ApplicationExitInfo.REASON_SIGNALED, ApplicationExitInfo.REASON_LOW_MEMORY,
                        ApplicationExitInfo.REASON_INITIALIZATION_FAILURE)
            } ?: return null
            val out = java.io.ByteArrayOutputStream()
            out.write(("Android game process ${record.pid} exited with reason ${record.reason}, " +
                "status ${record.status}. ${record.description.orEmpty()}\n").toByteArray(Charsets.UTF_8))
            // Native crash records can contain a tombstone. Bound their size before
            // sending them across JNI and tolerate devices that do not expose traces.
            try {
                record.traceInputStream?.use { input ->
                    val buffer = ByteArray(16 * 1024)
                    var remaining = 1024 * 1024
                    while (remaining > 0) {
                        val count = input.read(buffer, 0, minOf(buffer.size, remaining))
                        if (count <= 0) break
                        out.write(buffer, 0, count)
                        remaining -= count
                    }
                }
            } catch (_: java.io.IOException) {
                // The reason and status still explain a process without a readable trace.
            }
            out.toByteArray()
        } catch (_: Exception) {
            null
        }
    }
}
