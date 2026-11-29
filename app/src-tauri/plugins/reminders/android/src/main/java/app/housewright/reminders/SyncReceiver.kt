package app.housewright.reminders

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.SystemClock
import android.util.Log
import org.json.JSONObject
import kotlin.concurrent.thread

/**
 * Background sync (D-316): about once an hour while sync is switched on,
 * give the core a short moment to sync, then re-plan reminders, so a task
 * someone else moved or finished on another phone stops (or starts)
 * reminding here without this app being opened. The core decides
 * everything; `sync_step` stops at a clean point and the rest waits for the
 * next time, so the budget below can never leave a half-done sync. Each
 * step is a background step (review B1): the core ends it within the time
 * it is given, even against a server that never answers, and leaves the
 * work after a sync (tenants' reports, hosting) for when the app is open.
 */
class SyncReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        val result = goAsync()
        val app = ctx.applicationContext
        thread(name = "housewright-sync") {
            var steps = 0
            try {
                // A broadcast receiver has well under a minute.
                val deadline = SystemClock.elapsedRealtime() + BUDGET_MS
                while (steps < MAX_STEPS) {
                    val left = deadline - SystemClock.elapsedRealtime()
                    if (left < MIN_STEP_MS) break
                    val args = JSONObject()
                        .put("background", true)
                        .put("allowance_ms", minOf(STEP_MS, left))
                    val out = NativeCore.run(app, "sync_step", args) as? JSONObject ?: break
                    steps += 1
                    if (out.optBoolean("done", true)) break
                }
                Log.i(Scheduler.TAG, "background sync: $steps step(s)")
            } catch (e: Exception) {
                // Offline, the server unreachable, sync switched off: try next time.
                Log.w(Scheduler.TAG, "background sync stopped after $steps step(s): ${e.message}")
            } finally {
                Scheduler.syncFromCore(app)
                result.finish()
            }
        }
    }

    companion object {
        const val BUDGET_MS = 25_000L
        const val MAX_STEPS = 20
        /** The most one step is given; the core ends the step within it. */
        const val STEP_MS = 5_000L
        /** Less than this left: stop (the core refuses under 1 second). */
        const val MIN_STEP_MS = 1_500L
    }
}
