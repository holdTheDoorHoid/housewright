package app.housewright.reminders

import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject

/**
 * Turns the core's reminder plan into AlarmManager alarms. Alarms are inexact
 * (setAndAllowWhileIdle): no exact-alarm permission is needed, and Android may
 * deliver a few minutes late in Doze, which is fine for home maintenance.
 */
object Scheduler {
    const val TAG = "housewright"
    const val CHANNEL = "reminders"
    const val ACTION_FIRE = "app.housewright.reminders.FIRE"
    private const val PREFS = "housewright_reminders"
    private const val PLAN_BASE = 1000
    const val TEST_CODE = 7
    const val ACTION_RECALLS = "app.housewright.reminders.RECALLS"
    private const val RECALL_CODE = 9
    const val ACTION_SYNC = "app.housewright.reminders.SYNC"
    private const val SYNC_CODE = 10

    fun ensureChannel(ctx: Context) {
        val nm = ctx.getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CHANNEL) == null) {
            val ch = NotificationChannel(CHANNEL, "Reminders", NotificationManager.IMPORTANCE_DEFAULT)
            ch.description = "Home maintenance that is due"
            nm.createNotificationChannel(ch)
        }
    }

    private fun intentFor(ctx: Context, r: JSONObject): Intent =
        Intent(ctx, AlarmReceiver::class.java)
            .setAction(ACTION_FIRE)
            .putExtra("taskId", r.getString("task_id"))
            .putExtra("title", r.optString("title"))
            .putExtra("body", r.optString("body"))
            .putExtra("kind", r.optString("kind"))
            .putExtra("test", r.optBoolean("test", false))
            .putExtra("open", r.optString("open", ""))
            // Which buttons: the core decides (D-323).
            .putExtra("buttons", r.optString("buttons", "life_safety"))
            // Set when this device hides reminder details on the lock
            // screen (the core decides; absent means show in full).
            .putExtra("publicTitle", r.optJSONObject("public")?.optString("title").orEmpty())
            .putExtra("publicBody", r.optJSONObject("public")?.optString("body").orEmpty())

    fun schedule(ctx: Context, r: JSONObject, code: Int) {
        val pi = PendingIntent.getBroadcast(
            ctx, code, intentFor(ctx, r),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val am = ctx.getSystemService(AlarmManager::class.java)
        am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, r.getLong("at_ms"), pi)
    }

    private fun cancel(ctx: Context, code: Int) {
        val pi = PendingIntent.getBroadcast(
            ctx, code, Intent(ctx, AlarmReceiver::class.java).setAction(ACTION_FIRE),
            PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE
        ) ?: return
        ctx.getSystemService(AlarmManager::class.java).cancel(pi)
        pi.cancel()
    }

    /** Replace every planned alarm with the given plan. */
    @Synchronized
    fun scheduleAll(ctx: Context, plan: JSONArray): Int {
        val prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val before = prefs.getInt("count", 0)
        for (i in 0 until before) cancel(ctx, PLAN_BASE + i)
        for (i in 0 until plan.length()) schedule(ctx, plan.getJSONObject(i), PLAN_BASE + i)
        prefs.edit()
            .putInt("count", plan.length())
            .putLong("synced_at", System.currentTimeMillis())
            .apply()
        Log.i(TAG, "scheduled ${plan.length()} reminders (replaced $before)")
        return plan.length()
    }

    /** Ask the core for the plan and schedule it. Safe to call from any thread. */
    fun syncFromCore(ctx: Context): Int {
        ensureChannel(ctx)
        ensureRecallCheck(ctx)
        ensureBackgroundSync(ctx)
        return try {
            val plan = NativeCore.run(ctx, "reminder_plan") as? JSONArray ?: JSONArray()
            scheduleAll(ctx, plan)
        } catch (e: Exception) {
            Log.w(TAG, "could not plan reminders: ${e.message}")
            0
        }
    }

    /**
     * A daily, inexact alarm for recall checks while they are switched on
     * (D-154); cancelled when they are off. An alarm that is already set is
     * left alone, so opening the app often does not keep pushing it back.
     */
    fun ensureRecallCheck(ctx: Context) {
        val on = try {
            NativeCore.run(ctx, "recalls_enabled") as? Boolean ?: false
        } catch (e: Exception) {
            false
        }
        val am = ctx.getSystemService(AlarmManager::class.java)
        val intent = Intent(ctx, RecallReceiver::class.java).setAction(ACTION_RECALLS)
        val existing = PendingIntent.getBroadcast(
            ctx, RECALL_CODE, intent, PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE
        )
        if (on && existing == null) {
            val pi = PendingIntent.getBroadcast(
                ctx, RECALL_CODE, intent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            am.setInexactRepeating(
                AlarmManager.RTC,
                System.currentTimeMillis() + AlarmManager.INTERVAL_HOUR,
                AlarmManager.INTERVAL_DAY,
                pi
            )
            Log.i(TAG, "daily recall check scheduled")
        } else if (!on && existing != null) {
            am.cancel(existing)
            existing.cancel()
            Log.i(TAG, "daily recall check cancelled")
        }
    }

    /**
     * Background sync (D-316): an inexact hourly alarm while sync is on and
     * this device is still in the household; cancelled otherwise. Not a
     * wake-up alarm: it waits until the phone is awake anyway, so it costs
     * no extra battery. Like the recall check, an alarm already set is left
     * alone.
     */
    fun ensureBackgroundSync(ctx: Context) {
        val on = try {
            val st = NativeCore.run(ctx, "sync_status") as? JSONObject
            st != null && st.optBoolean("enabled") && !st.optBoolean("removed")
        } catch (e: Exception) {
            false
        }
        val am = ctx.getSystemService(AlarmManager::class.java)
        val intent = Intent(ctx, SyncReceiver::class.java).setAction(ACTION_SYNC)
        val existing = PendingIntent.getBroadcast(
            ctx, SYNC_CODE, intent, PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE
        )
        if (on && existing == null) {
            val pi = PendingIntent.getBroadcast(
                ctx, SYNC_CODE, intent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            am.setInexactRepeating(
                AlarmManager.RTC,
                System.currentTimeMillis() + AlarmManager.INTERVAL_FIFTEEN_MINUTES,
                AlarmManager.INTERVAL_HOUR,
                pi
            )
            Log.i(TAG, "hourly background sync scheduled")
        } else if (!on && existing != null) {
            am.cancel(existing)
            existing.cancel()
            Log.i(TAG, "background sync cancelled")
        }
    }
}
