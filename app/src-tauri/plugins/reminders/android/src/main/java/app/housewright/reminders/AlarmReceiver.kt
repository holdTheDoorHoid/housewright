package app.housewright.reminders

import android.Manifest
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat

/** An alarm went off: post the reminder with Done and Reschedule buttons. */
class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        val taskId = intent.getStringExtra("taskId") ?: return
        val test = intent.getBooleanExtra("test", false)
        val title = (if (test) "Test: " else "") +
            (intent.getStringExtra("title") ?: "Home maintenance")
        val body = intent.getStringExtra("body") ?: ""
        Scheduler.ensureChannel(ctx)
        val nid = notificationId(taskId)
        val publicTitle = intent.getStringExtra("publicTitle").orEmpty()
        val publicBody = intent.getStringExtra("publicBody").orEmpty()
        // A notice (a warranty ending, a contractor's licence lapsing) is not
        // a task: no Done or Reschedule; tapping it opens what it is about.
        val openLink = intent.getStringExtra("open").orEmpty()
        if (intent.getStringExtra("kind") == "notice" && openLink.isNotEmpty()) {
            val tap = PendingIntent.getActivity(
                ctx, nid * 2, launch(ctx, "open_notice", openLink),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            val n = NotificationCompat.Builder(ctx, Scheduler.CHANNEL)
                .setSmallIcon(ctx.applicationInfo.icon)
                .setContentTitle(title)
                .setContentText(body)
                .setStyle(NotificationCompat.BigTextStyle().bigText(body))
                .setCategory(NotificationCompat.CATEGORY_REMINDER)
                .setContentIntent(tap)
                .setAutoCancel(true)
                .also { hideOnLockScreen(ctx, it, publicTitle, publicBody) }
                .build()
            if (allowed(ctx)) {
                NotificationManagerCompat.from(ctx).notify(nid, n)
                Log.i(Scheduler.TAG, "notice shown: $taskId")
            }
            return
        }

        val done = PendingIntent.getBroadcast(
            ctx, nid,
            Intent(ctx, ActionReceiver::class.java)
                .setAction(ActionReceiver.ACTION_DONE)
                .putExtra("taskId", taskId)
                .putExtra("test", test)
                .putExtra("notificationId", nid),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val reschedule = PendingIntent.getActivity(
            ctx, nid * 2 + 1, launch(ctx, "reschedule", taskId),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        // A one-tap move, recorded without opening the app (D-323).
        fun move(how: String, code: Int) = PendingIntent.getBroadcast(
            ctx, code,
            Intent(ctx, ActionReceiver::class.java)
                .setAction(ActionReceiver.ACTION_MOVE)
                .putExtra("taskId", taskId)
                .putExtra("how", how)
                .putExtra("test", test)
                .putExtra("notificationId", nid),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        // Life safety: Done · Tomorrow · Reschedule… (no one-tap skip).
        // Everything else: Done · Saturday · Skip this time.
        val safety = intent.getStringExtra("buttons") != "flexible"
        val open = PendingIntent.getActivity(
            ctx, nid * 2, launch(ctx, "open", taskId),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val n = NotificationCompat.Builder(ctx, Scheduler.CHANNEL)
            .setSmallIcon(ctx.applicationInfo.icon)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .setContentIntent(open)
            .setAutoCancel(true)
            .addAction(0, "Done", done)
            .also {
                if (safety) {
                    it.addAction(0, "Tomorrow", move("tomorrow", nid * 4 + 2))
                    it.addAction(0, "Reschedule…", reschedule)
                } else {
                    it.addAction(0, "Saturday", move("saturday", nid * 4 + 2))
                    it.addAction(0, "Skip this time", move("skip", nid * 4 + 3))
                }
            }
            .also { hideOnLockScreen(ctx, it, publicTitle, publicBody) }
            .build()

        if (!allowed(ctx)) {
            Log.w(Scheduler.TAG, "reminder for $taskId not shown: notifications not allowed")
            return
        }
        NotificationManagerCompat.from(ctx).notify(nid, n)
        Log.i(Scheduler.TAG, "reminder shown for $taskId")
    }

    /**
     * "Hide reminder details on the lock screen" (the core sends the plain
     * line only when it is on). VISIBILITY_SECRET keeps the reminder off the
     * secure lock screen whatever the phone's own "sensitive content"
     * setting is (VISIBILITY_PRIVATE, the default, only hides details when
     * the person has already told the phone to); it still sounds, and shows
     * in full with its buttons after unlocking. The plain public version is
     * what any system that does show it there may use. Off: nothing changes.
     */
    private fun hideOnLockScreen(
        ctx: Context, b: NotificationCompat.Builder, title: String, body: String
    ) {
        if (title.isEmpty() && body.isEmpty()) return
        val plain = NotificationCompat.Builder(ctx, Scheduler.CHANNEL)
            .setSmallIcon(ctx.applicationInfo.icon)
            .setContentTitle(title)
            .setContentText(body)
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .build()
        b.setVisibility(NotificationCompat.VISIBILITY_SECRET).setPublicVersion(plain)
    }

    private fun allowed(ctx: Context): Boolean = Build.VERSION.SDK_INT < 33 ||
        ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) ==
        PackageManager.PERMISSION_GRANTED

    companion object {
        fun notificationId(taskId: String): Int = (taskId.hashCode() and 0x3fffffff)

        fun launch(ctx: Context, action: String, taskId: String): Intent {
            val i = ctx.packageManager.getLaunchIntentForPackage(ctx.packageName)
                ?: Intent()
            return i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                .putExtra(RemindersPlugin.EXTRA_ACTION, action)
                .putExtra(RemindersPlugin.EXTRA_TASK, taskId)
                .putExtra(RemindersPlugin.EXTRA_TOKEN, LaunchToken.get(ctx))
        }
    }
}
