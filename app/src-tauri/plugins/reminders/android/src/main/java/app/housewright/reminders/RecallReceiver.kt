package app.housewright.reminders

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import org.json.JSONObject
import kotlin.concurrent.thread

/**
 * About once a day, while recall checks are switched on (D-154): ask the
 * core to check for new recalls (the sync server's feed, or the CPSC
 * directly when there is no feed), then re-plan reminders, which places
 * the one notification for a recall that names one of the household's
 * models in the person's maintenance window. The core decides everything;
 * this only gives it a moment to run.
 */
class RecallReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        val result = goAsync()
        val app = ctx.applicationContext
        thread(name = "housewright-recalls") {
            try {
                // A broadcast receiver has well under a minute; the core stops
                // starting new downloads after this long and resumes next time.
                NativeCore.run(app, "recall_check_background", JSONObject().put("budget_ms", 25000))
                Log.i(Scheduler.TAG, "recall check done")
            } catch (e: Exception) {
                Log.w(Scheduler.TAG, "recall check failed: ${e.message}")
            } finally {
                Scheduler.syncFromCore(app)
                result.finish()
            }
        }
    }
}
