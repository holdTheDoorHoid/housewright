// Turns the core's reminder plan into iOS local notifications (D-234), the
// iOS twin of Android's Scheduler.kt.
//
// iOS keeps at most 64 pending notifications per app, so only the nearest
// ones are handed over and the rest are topped up later. iOS has no boot
// receiver and needs none: pending notifications survive a restart. The
// plan is refilled whenever the app runs (start, return to the app, a
// Done, a time or time zone change) and from a background refresh that iOS
// runs when it sees fit, which also checks recalls while they are on
// (D-154), as Android's daily alarm does.

import BackgroundTasks
import Foundation
import RemindersCore
import UserNotifications
import os

let hwLog = os.Logger(subsystem: "app.housewright", category: "reminders")

enum Scheduler {
    static let queue = DispatchQueue(label: "app.housewright.reminders")
    static var center: UNUserNotificationCenter { UNUserNotificationCenter.current() }
    static let refreshTask = "app.housewright.refresh"

    /// Done records the completion in the background, without opening the
    /// app (P1); so do the one-tap moves (D-323). Reschedule… opens the app
    /// at the choices (P6, P7).
    static func registerCategories() {
        let done = UNNotificationAction(identifier: ActionId.done, title: "Done", options: [])
        let reschedule = UNNotificationAction(
            identifier: ActionId.reschedule, title: "Reschedule…", options: [.foreground])
        // One-tap moves (D-323), recorded in the background like Done.
        let tomorrow = UNNotificationAction(identifier: ActionId.tomorrow, title: "Tomorrow", options: [])
        let saturday = UNNotificationAction(identifier: ActionId.saturday, title: "Saturday", options: [])
        let skip = UNNotificationAction(identifier: ActionId.skip, title: "Skip this time", options: [])
        // Life safety: no one-tap skip.
        let task = UNNotificationCategory(
            identifier: Plan.taskCategory, actions: [done, tomorrow, reschedule],
            intentIdentifiers: [], options: [])
        let flexible = UNNotificationCategory(
            identifier: Plan.flexibleCategory, actions: [done, saturday, skip],
            intentIdentifiers: [], options: [])
        let notice = UNNotificationCategory(
            identifier: Plan.noticeCategory, actions: [], intentIdentifiers: [], options: [])
        center.setNotificationCategories([task, flexible, notice])
    }

    static func allowed(_ s: UNAuthorizationStatus) -> Bool {
        switch s {
        case .authorized, .provisional, .ephemeral: return true
        case .denied, .notDetermined: return false
        @unknown default: return false
        }
    }

    static func content(_ r: PlannedReminder) -> UNMutableNotificationContent {
        let c = UNMutableNotificationContent()
        c.title = r.displayTitle
        c.body = r.displayBody
        c.sound = .default
        c.categoryIdentifier = Plan.category(for: r)
        c.threadIdentifier = r.taskId
        c.userInfo = r.userInfo
        c.interruptionLevel = .active
        return c
    }

    static func request(_ r: PlannedReminder, now: Date) -> UNNotificationRequest {
        let secs = r.date.timeIntervalSince(now)
        let trigger: UNNotificationTrigger
        if r.test || secs < 120 {
            trigger = UNTimeIntervalNotificationTrigger(timeInterval: max(1, secs), repeats: false)
        } else {
            // A wall-clock moment, so a changed clock still fires it on
            // time; a time zone change refills the plan anyway.
            let comps = Calendar.current.dateComponents(
                [.year, .month, .day, .hour, .minute, .second], from: r.date)
            trigger = UNCalendarNotificationTrigger(dateMatching: comps, repeats: false)
        }
        return UNNotificationRequest(
            identifier: Plan.identifier(r), content: content(r), trigger: trigger)
    }

    /// Add one reminder (a test reminder) without touching the plan.
    static func add(_ r: PlannedReminder, completion: @escaping (Error?) -> Void) {
        center.add(request(r, now: Date()), withCompletionHandler: completion)
    }

    /// Replace every planned notification with the nearest ones of `plan`.
    /// Reports how many iOS now holds, read back from the notification
    /// centre itself.
    static func scheduleAll(_ plan: [PlannedReminder], completion: @escaping (Int) -> Void) {
        let now = Date()
        let chosen = Plan.nearest(plan, now: now)
        center.getPendingNotificationRequests { pending in
            let old = pending.map(\.identifier).filter(Plan.isPlan)
            center.removePendingNotificationRequests(withIdentifiers: old)
            let group = DispatchGroup()
            for r in chosen {
                group.enter()
                center.add(request(r, now: now)) { err in
                    if let err = err {
                        hwLog.error("could not schedule \(r.taskId, privacy: .public): \(err.localizedDescription, privacy: .public)")
                    }
                    group.leave()
                }
            }
            group.notify(queue: queue) {
                center.getPendingNotificationRequests { after in
                    let n = after.filter { Plan.isPlan($0.identifier) }.count
                    hwLog.info(
                        "scheduled \(n, privacy: .public) of \(plan.count, privacy: .public) planned reminders (replaced \(old.count, privacy: .public))"
                    )
                    completion(n)
                }
            }
        }
    }

    /// Ask the core for the plan and schedule it. Never asks for permission:
    /// the app asks only when reminders are being set up (D-62).
    static func syncFromCore(_ completion: @escaping (Int) -> Void = { _ in }) {
        center.getNotificationSettings { s in
            guard allowed(s.authorizationStatus) else {
                hwLog.info("notifications not allowed yet: nothing scheduled")
                completion(0)
                return
            }
            queue.async {
                do {
                    let plan = Plan.parse(try NativeCore.run("reminder_plan") as? [Any] ?? [])
                    scheduleAll(plan, completion: completion)
                } catch {
                    hwLog.warning("could not plan reminders: \(String(describing: error), privacy: .public)")
                    completion(0)
                }
            }
        }
        scheduleRefresh()
    }

    // MARK: Background refresh

    static func registerRefresh() {
        let ok = BGTaskScheduler.shared.register(forTaskWithIdentifier: refreshTask, using: nil) {
            task in
            guard let task = task as? BGAppRefreshTask else {
                task.setTaskCompleted(success: false)
                return
            }
            handleRefresh(task)
        }
        if !ok { hwLog.warning("background refresh could not be registered") }
    }

    /// About twice a day at most; iOS decides when, from how the phone is used.
    static func scheduleRefresh() {
        let req = BGAppRefreshTaskRequest(identifier: refreshTask)
        req.earliestBeginDate = Date(timeIntervalSinceNow: 12 * 3600)
        do {
            try BGTaskScheduler.shared.submit(req)
        } catch {
            // Normal in the simulator, and when Background App Refresh is off.
            hwLog.info("background refresh not scheduled: \(String(describing: error), privacy: .public)")
        }
    }

    static func handleRefresh(_ task: BGAppRefreshTask) {
        scheduleRefresh()
        task.expirationHandler = { hwLog.info("background refresh ran out of time") }
        queue.async {
            // The core decides everything; this only gives it a moment to run.
            let on = (try? NativeCore.run("recalls_enabled")) as? Bool ?? false
            if on {
                do {
                    _ = try NativeCore.run("recall_check_background", ["budget_ms": 20000])
                    hwLog.info("recall check done")
                } catch {
                    hwLog.warning("recall check failed: \(String(describing: error), privacy: .public)")
                }
            }
            syncFromCore { _ in task.setTaskCompleted(success: true) }
        }
    }
}
