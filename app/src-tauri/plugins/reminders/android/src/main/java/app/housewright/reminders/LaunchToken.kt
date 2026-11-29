package app.housewright.reminders

import android.content.Context
import java.security.MessageDigest
import java.security.SecureRandom

/**
 * A random value made once per install (SH-9). The app's own notifications
 * put it into the intent that opens the app; the plugin honours the
 * intent's action and task only when it carries this value, so another app
 * starting Housewright cannot steer it to a screen.
 */
object LaunchToken {
    private const val PREFS = "housewright_launch"
    private const val KEY = "token"

    @Synchronized
    fun get(ctx: Context): String {
        val prefs = ctx.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        prefs.getString(KEY, null)?.let { return it }
        val bytes = ByteArray(32)
        SecureRandom().nextBytes(bytes)
        val token = bytes.joinToString("") { "%02x".format(it) }
        prefs.edit().putString(KEY, token).commit()
        return token
    }

    fun matches(ctx: Context, given: String?): Boolean = same(get(ctx), given)

    /** Constant-time comparison; null or empty never matches. */
    fun same(expected: String, given: String?): Boolean =
        !given.isNullOrEmpty() && MessageDigest.isEqual(expected.toByteArray(), given.toByteArray())
}
