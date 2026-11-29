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
 * next time, so the budget below can never leave a half-done sync.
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
                while (steps < MAX_STEPS && SystemClock.elapsedRealtime() < deadline) {
                    val out = NativeCore.run(app, "sync_step") as? JSONObject ?: break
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
    }
}
