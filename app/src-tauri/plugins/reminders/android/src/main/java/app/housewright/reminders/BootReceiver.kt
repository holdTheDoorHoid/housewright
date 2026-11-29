package app.housewright.reminders

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import kotlin.concurrent.thread

/**
 * Android clears alarms on reboot (and they may be stale after an app update
 * or a time zone change), so re-plan everything from the core.
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        // Exported for the system's broadcasts; any other app could send
        // it something else (SH-9). Only the four in the manifest count.
        // (All four are protected broadcasts only the system can send.)
        val action = intent.action ?: return
        if (action !in ACTIONS) return
        Log.i(Scheduler.TAG, "rescheduling after ${intent.action}")
        val result = goAsync()
        val app = ctx.applicationContext
        thread(name = "housewright-boot") {
            try {
                Scheduler.syncFromCore(app)
            } finally {
                result.finish()
            }
        }
    }

    companion object {
        private val ACTIONS = setOf(
            Intent.ACTION_BOOT_COMPLETED,
            Intent.ACTION_MY_PACKAGE_REPLACED,
            Intent.ACTION_TIMEZONE_CHANGED,
            Intent.ACTION_TIME_CHANGED,
        )
    }
}
