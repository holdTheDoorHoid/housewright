package app.housewright.reminders

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.WindowManager
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.FileProvider
import java.io.File
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONObject
import kotlin.concurrent.thread

@InvokeArg
class TestArgs {
    var inSeconds: Int = 30
}

@InvokeArg
class LinkArgs {
    lateinit var url: String
}

@InvokeArg
class FileArgs {
    /** A file NAME in the cache's `shared` folder (from `save_for_viewer`), never a path. */
    lateinit var name: String
    var mime: String = "application/octet-stream"
    var title: String = ""
}

@InvokeArg
class SecureArgs {
    var on: Boolean = false
}

/**
 * The commands the interface calls: `plugin:reminders|sync`, `|test`,
 * `|pending`, and (Phase 4) `|view_file` and `|share_file`, which hand a
 * file in the app's cache to the phone's own viewer or share sheet. The
 * plugin also notices `housewright://item/<id>` links from a QR sticker
 * (D-30) and reports them through `pending` like a notification tap.
 */
@TauriPlugin(
    permissions = [
        Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = "notifications")
    ]
)
class RemindersPlugin(private val activity: Activity) : Plugin(activity) {
    private var pendingAction: String? = null
    private var pendingTask: String? = null

    init {
        // Tell the core where the database is before the interface asks for
        // anything, so Tauri commands and the receivers open the same file.
        NativeCore.setDbPath(NativeCore.dbPath(activity))
        // The key that seals the sync secrets (SH-1), before the interface
        // asks for anything. Off the main thread: the key store can be slow.
        thread(name = "housewright-device-key") { DeviceKey.ensure(activity) }
        Scheduler.ensureChannel(activity)
        capture(activity.intent)
        // Nothing shared in an earlier run stays behind (SH-4).
        sweepShared(0L)
    }

    /** Touches are ignored while another app draws over the WebView (SH-10, tapjacking). */
    override fun load(webView: WebView) {
        webView.filterTouchesWhenObscured = true
    }

    /**
     * Back in the app: what was shown or shared is cleared (SH-4). An app
     * the file was just handed to may still be reading it, so a file is
     * kept for a short grace after it was written, and swept again once
     * that has passed.
     */
    override fun onResume(activity: AppCompatActivity) {
        // Not available at start (rare): try again now (SH-1).
        thread(name = "housewright-device-key") { DeviceKey.ensure(activity) }
        sweepShared(SHARE_GRACE_MS)
        Handler(Looper.getMainLooper()).postDelayed({ sweepShared(SHARE_GRACE_MS) }, SHARE_GRACE_MS + 1000L)
    }

    private fun sharedFolder() = SharedFiles.folder(activity.cacheDir)

    private fun sweepShared(graceMs: Long) {
        val folder = sharedFolder()
        thread(name = "housewright-sweep") {
            val n = SharedFiles.sweep(folder, System.currentTimeMillis(), graceMs)
            if (n > 0) Log.i(Scheduler.TAG, "cleared $n shared file(s)")
        }
    }

    override fun onNewIntent(intent: Intent) {
        capture(intent)
    }

    private fun capture(intent: Intent?) {
        val data = intent?.data
        if (data != null && data.scheme == "housewright" && data.host == "item") {
            val id = data.pathSegments.firstOrNull()
            if (id != null && id.matches(Regex("[0-9a-fA-F-]{36}"))) {
                pendingAction = "open_item"
                pendingTask = id
                Log.i(Scheduler.TAG, "sticker link for item $id")
            }
            intent.data = null
            return
        }
        val action = intent?.getStringExtra(EXTRA_ACTION) ?: return
        val task = intent.getStringExtra(EXTRA_TASK)
        val token = intent.getStringExtra(EXTRA_TOKEN)
        intent.removeExtra(EXTRA_ACTION)
        intent.removeExtra(EXTRA_TASK)
        intent.removeExtra(EXTRA_TOKEN)
        // Only the app's own notifications carry this install's token
        // (SH-9); another app starting Housewright cannot pick the screen.
        if (!LaunchToken.matches(activity, token)) {
            Log.w(Scheduler.TAG, "launch extras without the app's token ignored")
            return
        }
        pendingAction = action
        pendingTask = task
        Log.i(Scheduler.TAG, "notification action $action for $pendingTask")
    }

    @Command
    fun sync(invoke: Invoke) {
        thread(name = "housewright-sync") {
            val n = Scheduler.syncFromCore(activity.applicationContext)
            invoke.resolve(JSObject().put("scheduled", n))
        }
    }

    @Command
    fun test(invoke: Invoke) {
        val args = invoke.parseArgs(TestArgs::class.java)
        thread(name = "housewright-test") {
            try {
                val ctx = activity.applicationContext
                val r = NativeCore.run(ctx, "test_reminder", JSONObject().put("in_seconds", args.inSeconds)) as JSONObject
                r.put("test", true) // Done on a test reminder must never log a real completion
                Scheduler.ensureChannel(ctx)
                Scheduler.schedule(ctx, r, Scheduler.TEST_CODE)
                invoke.resolve(JSObject(r.toString()))
            } catch (e: Exception) {
                invoke.reject(e.message ?: "could not schedule a test reminder")
            }
        }
    }

    @Command
    fun pending(invoke: Invoke) {
        val out = JSObject()
        pendingAction?.let { out.put("action", it) }
        pendingTask?.let { out.put("taskId", it) }
        pendingAction = null
        pendingTask = null
        invoke.resolve(out)
    }

    /**
     * The shared file called [name], or null (SH-2, SH-5): only a file
     * directly in the cache's `shared` folder, found by name, is ever
     * handed to another app.
     */
    private fun sharedFile(name: String): File? = SharedFiles.resolve(sharedFolder(), name)

    private fun fileUri(file: File) = FileProvider.getUriForFile(
        activity, activity.packageName + ".fileprovider", file
    )

    @Command
    fun viewFile(invoke: Invoke) {
        val args = invoke.parseArgs(FileArgs::class.java)
        val file = sharedFile(args.name)
        if (file == null || !SharedFiles.viewable(file.name, args.mime)) {
            invoke.reject("That file cannot be opened.")
            return
        }
        try {
            val intent = Intent(Intent.ACTION_VIEW)
                .setDataAndType(fileUri(file), args.mime)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            activity.startActivity(Intent.createChooser(intent, args.title.ifEmpty { null }))
            invoke.resolve()
        } catch (e: ActivityNotFoundException) {
            invoke.reject("No app on this phone can open this kind of file.")
        } catch (e: Exception) {
            invoke.reject(e.message ?: "could not open the file")
        }
    }

    @Command
    fun shareFile(invoke: Invoke) {
        val args = invoke.parseArgs(FileArgs::class.java)
        val file = sharedFile(args.name)
        if (file == null || !SharedFiles.shareable(args.mime)) {
            invoke.reject("That file cannot be shared.")
            return
        }
        try {
            val intent = Intent(Intent.ACTION_SEND)
                .setType(args.mime)
                .putExtra(Intent.EXTRA_STREAM, fileUri(file))
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            activity.startActivity(Intent.createChooser(intent, args.title.ifEmpty { null }))
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "could not share the file")
        }
    }

    /**
     * Phase 9: hand a link to the phone. Only three kinds are accepted: a
     * phone number (opens the dialer with it filled in; nothing is dialled),
     * an email address (opens the mail app), and an https page (plain http
     * only to this phone itself), never with a user name or password in it:
     * the interface's safeHref rule, checked again here (SH-6).
     */
    @Command
    fun openLink(invoke: Invoke) {
        val args = invoke.parseArgs(LinkArgs::class.java)
        if (!ExternalLinks.allowed(args.url)) {
            invoke.reject("That kind of link cannot be opened.")
            return
        }
        val uri = android.net.Uri.parse(args.url)
        val intent = when (uri.scheme?.lowercase()) {
            "tel" -> Intent(Intent.ACTION_DIAL, uri)
            "mailto" -> Intent(Intent.ACTION_SENDTO, uri)
            "https", "http" -> Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE)
            else -> {
                invoke.reject("That kind of link cannot be opened.")
                return
            }
        }
        try {
            activity.startActivity(intent)
            invoke.resolve()
        } catch (e: ActivityNotFoundException) {
            invoke.reject("No app on this phone can open that.")
        }
    }

    /**
     * Keep the screen out of screenshots, screen recordings and the recent
     * apps view while it shows a secret (SH-8): the recovery key, a pairing
     * code, a revealed sensitive value. The interface switches it on only
     * on those screens and off again when they close.
     */
    @Command
    fun secureScreen(invoke: Invoke) {
        val args = invoke.parseArgs(SecureArgs::class.java)
        activity.runOnUiThread {
            if (args.on) {
                activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
            } else {
                activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
            }
            invoke.resolve()
        }
    }

    companion object {
        const val EXTRA_ACTION = "housewright_action"
        const val EXTRA_TASK = "housewright_task"
        const val EXTRA_TOKEN = "housewright_token"

        /** How long a shared file is left for the app it was handed to. */
        const val SHARE_GRACE_MS = 120_000L
    }
}
