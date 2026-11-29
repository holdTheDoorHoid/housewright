package app.housewright.reminders

import java.io.File
import java.net.URI
import java.net.URISyntaxException

// Checks the native side applies to what the WebView asks for (security
// review 2026-11-29). Plain JVM code, no Android classes, so it can be
// unit tested on a computer (src/test). The rules themselves come from the
// Rust shell (app/src-tauri/src/guards.rs) and the interface's safeHref;
// these only refuse what those would never send.

/**
 * Files handed to the phone's viewer or share sheet (SH-2, SH-4, SH-5).
 * Only files in the cache's `shared` folder, by NAME, and only a few types.
 */
object SharedFiles {
    /** Types `share_file` accepts. */
    val SHARE_TYPES = setOf(
        "application/pdf", "image/jpeg", "image/png", "image/webp",
        "text/csv", "application/zip", "text/plain", "application/octet-stream",
        "text/calendar",
    )

    /**
     * Types `view_file` accepts, with the extensions each must carry. A
     * calendar file is one the app wrote itself, never an attachment.
     */
    private val VIEW_TYPES = mapOf(
        "application/pdf" to listOf("pdf"),
        "image/jpeg" to listOf("jpg", "jpeg"),
        "image/png" to listOf("png"),
        "image/webp" to listOf("webp"),
        "text/calendar" to listOf("ics"),
    )

    private val NAME = Regex("[A-Za-z0-9_-][A-Za-z0-9._-]{0,119}")

    fun folder(cacheDir: File): File = File(cacheDir, "shared")

    /**
     * The file called [name] directly inside [folder], or null: a name with
     * anything but letters, digits, `.`, `-`, `_`, or starting with a dot, a
     * file that does not exist, or one that (through a link) is really
     * somewhere else, is refused.
     */
    fun resolve(folder: File, name: String): File? {
        if (!NAME.matches(name)) return null
        return try {
            val dir = folder.canonicalFile
            val f = File(dir, name).canonicalFile
            if (f.parentFile == dir && f.isFile) f else null
        } catch (e: java.io.IOException) {
            null
        }
    }

    fun shareable(mime: String): Boolean = mime in SHARE_TYPES

    /** An openable type, and a name that ends with that type's extension. */
    fun viewable(name: String, mime: String): Boolean {
        val exts = VIEW_TYPES[mime] ?: return false
        val lower = name.lowercase()
        return exts.any { lower.endsWith(".$it") }
    }

    /**
     * Delete what was shared before: files last written at least [graceMs]
     * before [nowMs] (0 deletes everything). The grace lets an app the file
     * was just handed to finish reading it.
     */
    fun sweep(folder: File, nowMs: Long, graceMs: Long): Int {
        var n = 0
        folder.listFiles()?.forEach { f ->
            if (graceMs == 0L || nowMs - f.lastModified() >= graceMs) {
                if (f.deleteRecursively()) n++
            }
        }
        return n
    }
}

/**
 * Links handed to the phone (SH-6): the same rule as the interface's
 * safeHref. https, mailto and tel; plain http only to this phone itself;
 * never a user name or password in the link.
 */
object ExternalLinks {
    private val LOOPBACK = setOf("localhost", "127.0.0.1", "[::1]")

    fun allowed(url: String): Boolean {
        val u = try {
            URI(url)
        } catch (e: URISyntaxException) {
            return false
        }
        return when (u.scheme?.lowercase()) {
            "tel", "mailto" -> u.isOpaque && !u.schemeSpecificPart.isNullOrEmpty()
            "https" -> !u.isOpaque && !u.host.isNullOrEmpty() && u.rawUserInfo == null
            "http" -> !u.isOpaque && u.rawUserInfo == null && (u.host ?: "").lowercase() in LOOPBACK
            else -> false
        }
    }
}
