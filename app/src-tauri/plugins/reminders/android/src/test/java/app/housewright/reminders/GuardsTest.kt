package app.housewright.reminders

import java.io.File
import java.nio.file.Files
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class GuardsTest {
    private lateinit var cache: File
    private lateinit var shared: File

    @Before
    fun setUp() {
        cache = Files.createTempDirectory("hw-cache").toFile()
        shared = SharedFiles.folder(cache)
        shared.mkdirs()
        File(shared, "house-binder.pdf").writeText("pdf")
        File(cache, "secret.txt").writeText("secret")
        File(cache.parentFile, "hw-outside-${cache.name}.db").writeText("db")
    }

    @After
    fun tearDown() {
        File(cache.parentFile, "hw-outside-${cache.name}.db").delete()
        cache.deleteRecursively()
    }

    @Test
    fun onlyFilesInTheSharedFolder() {
        assertNotNull(SharedFiles.resolve(shared, "house-binder.pdf"))
        for (bad in listOf(
            "../secret.txt", "..", ".", "", "/etc/passwd", "shared/house-binder.pdf",
            "missing.pdf", ".hidden", "a/../house-binder.pdf", "house-binder.pdf\u0000",
            "x".repeat(121),
        )) {
            assertNull(bad, SharedFiles.resolve(shared, bad))
        }
    }

    @Test
    fun aLinkOutOfTheFolderIsRefused() {
        val link = File(shared, "link.pdf").toPath()
        Files.createSymbolicLink(link, File(cache, "secret.txt").toPath())
        assertNull(SharedFiles.resolve(shared, "link.pdf"))
        val dirLink = File(shared, "sub").toPath()
        Files.createSymbolicLink(dirLink, cache.toPath())
        assertNull(SharedFiles.resolve(shared, "sub"))
    }

    @Test
    fun onlyListedTypes() {
        assertTrue(SharedFiles.shareable("application/zip"))
        assertTrue(SharedFiles.shareable("application/octet-stream"))
        for (bad in listOf("application/vnd.android.package-archive", "text/html", "image/svg+xml", "TEXT/CSV", "text/csv; x=y", "")) {
            assertFalse(bad, SharedFiles.shareable(bad))
        }
        assertTrue(SharedFiles.viewable("house-binder.pdf", "application/pdf"))
        assertTrue(SharedFiles.viewable("PHOTO.JPEG", "image/jpeg"))
        assertFalse(SharedFiles.viewable("page.html", "image/png"))
        assertFalse(SharedFiles.viewable("backup.zip", "application/zip"))
        assertFalse(SharedFiles.viewable("x.pdf", "text/html"))
        // A calendar file the app wrote: handed to the calendar app, and
        // only under its own extension.
        assertTrue(SharedFiles.shareable("text/calendar"))
        assertTrue(SharedFiles.viewable("Flush-heater.ics", "text/calendar"))
        assertFalse(SharedFiles.viewable("page.html", "text/calendar"))
    }

    @Test
    fun sweepingClearsOldFilesAndKeepsNewOnes() {
        val old = File(shared, "old.pdf").apply { writeText("x"); setLastModified(1_000L) }
        val now = File(shared, "new.pdf").apply { writeText("x") }
        val t = now.lastModified() + 10
        assertEquals(1, SharedFiles.sweep(shared, t, 60_000L))
        assertFalse(old.exists())
        assertTrue(now.exists())
        SharedFiles.sweep(shared, t, 0L)
        assertEquals(0, shared.listFiles()!!.size)
        assertTrue(File(cache, "secret.txt").exists())
    }

    @Test
    fun linksFollowSafeHref() {
        for (ok in listOf(
            "tel:+12155550101", "mailto:ana@example.com", "https://www.cpsc.gov/Recalls",
            "HTTPS://example.com/", "http://localhost:8787/", "http://127.0.0.1/", "http://[::1]:8080/",
        )) {
            assertTrue(ok, ExternalLinks.allowed(ok))
        }
        for (bad in listOf(
            "http://example.com/", "http://192.168.1.1/", "https://user:pw@example.com/",
            "https://user@example.com/", "http://user@localhost/", "javascript:alert(1)",
            "data:text/html,hi", "file:///etc/passwd", "intent://x#Intent;end", "sms:123",
            "housewright://item/x", "https:example.com", "https://exa mple.com/", "", "tel:",
        )) {
            assertFalse(bad, ExternalLinks.allowed(bad))
        }
    }

    @Test
    fun launchTokens() {
        assertTrue(LaunchToken.same("abc", "abc"))
        assertFalse(LaunchToken.same("abc", "abd"))
        assertFalse(LaunchToken.same("abc", null))
        assertFalse(LaunchToken.same("abc", ""))
    }
}
