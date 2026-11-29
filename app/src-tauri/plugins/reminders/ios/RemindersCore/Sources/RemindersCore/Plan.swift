// The iOS glue for Housewright's reminders (D-234). Swift is used only in
// the plugin's ios/ folder, because Tauri's iOS plugins and the
// notification APIs require it; every decision about what to remind, when,
// and recording Done is made by the Rust core. This file only adapts the
// core's plan to iOS's limits, and is the part that can be unit tested.

import Foundation

/// One reminder from the core (`reminder_plan` or `test_reminder`).
public struct PlannedReminder: Equatable {
    public let taskId: String
    /// "due", "follow_up", "notice", ... as the core names them.
    public let kind: String
    public let atMs: Int64
    public let title: String
    public let body: String
    /// For a notice: what tapping it opens (`item/<id>`, `contractor/<id>`).
    public let open: String?
    /// A test reminder: its Done must never record a completion.
    public var test: Bool

    public init(
        taskId: String, kind: String, atMs: Int64, title: String, body: String,
        open: String? = nil, test: Bool = false
    ) {
        self.taskId = taskId
        self.kind = kind
        self.atMs = atMs
        self.title = title
        self.body = body
        self.open = open
        self.test = test
    }

    /// From the core's JSON object; nil when the task or the time is missing.
    public init?(json: [String: Any]) {
        guard let id = json["task_id"] as? String, !id.isEmpty,
            let at = json["at_ms"] as? NSNumber
        else { return nil }
        let open = json["open"] as? String
        self.init(
            taskId: id,
            kind: json["kind"] as? String ?? "",
            atMs: at.int64Value,
            title: json["title"] as? String ?? "",
            body: json["body"] as? String ?? "",
            open: (open?.isEmpty ?? true) ? nil : open,
            test: json["test"] as? Bool ?? false
        )
    }

    public var date: Date { Date(timeIntervalSince1970: Double(atMs) / 1000) }

    /// A notice (a warranty ending, a licence lapsing) is not a task: no
    /// Done or Reschedule; tapping it opens what it is about.
    public var isNotice: Bool { kind == "notice" && !(open ?? "").isEmpty }

    /// What the notification says at the top, as on Android.
    public var displayTitle: String {
        (test ? "Test: " : "") + (title.isEmpty ? "Home maintenance" : title)
    }

    /// Carried in the notification, so a tap or a button knows what it is about.
    public var userInfo: [String: Any] {
        var u: [String: Any] = ["taskId": taskId, "kind": kind, "test": test, "atMs": atMs]
        if let open = open { u["open"] = open }
        return u
    }
}

/// Fitting the core's plan into iOS.
public enum Plan {
    /// iOS keeps at most 64 pending local notifications per app and quietly
    /// drops the rest.
    public static let systemLimit = 64
    /// Kept free: one for a test reminder, one spare.
    public static let reserved = 2
    public static var capacity: Int { systemLimit - reserved }

    public static let planPrefix = "plan."
    public static let testPrefix = "test."
    public static let taskCategory = "hw.task"
    public static let noticeCategory = "hw.notice"

    /// The core's plan from its JSON array; entries it cannot read are skipped.
    public static func parse(_ array: [Any]) -> [PlannedReminder] {
        array.compactMap { ($0 as? [String: Any]).flatMap(PlannedReminder.init(json:)) }
    }

    /// The reminders to hand to iOS now: only future ones, nearest first,
    /// at most `limit`. The rest wait for the next refill (on every app
    /// start, return to the app, Done, and background refresh).
    public static func nearest(
        _ plan: [PlannedReminder], now: Date, limit: Int = capacity
    ) -> [PlannedReminder] {
        let nowMs = Int64((now.timeIntervalSince1970 * 1000).rounded(.down))
        let future = plan.filter { $0.atMs > nowMs }
        // Stable for equal times: the core's order breaks ties.
        let sorted = future.enumerated().sorted {
            $0.element.atMs != $1.element.atMs
                ? $0.element.atMs < $1.element.atMs : $0.offset < $1.offset
        }.map(\.element)
        return Array(sorted.prefix(max(0, limit)))
    }

    /// One identifier per reminder; a follow-up for the same task differs by time.
    public static func identifier(_ r: PlannedReminder) -> String {
        (r.test ? testPrefix : planPrefix) + r.taskId + "." + String(r.atMs)
    }

    /// Whether a pending notification belongs to the plan (and is replaced
    /// at the next refill). Test reminders are left alone.
    public static func isPlan(_ identifier: String) -> Bool {
        identifier.hasPrefix(planPrefix)
    }

    public static func category(for r: PlannedReminder) -> String {
        r.isNotice ? noticeCategory : taskCategory
    }
}

/// What the person did with a notification, in Housewright's terms.
public enum NotificationAction: Equatable {
    case tap, done, reschedule, dismiss, other
}

public enum Outcome: Equatable {
    /// Record the completion through the core, without opening the app (P1).
    case recordDone(taskId: String)
    /// Done on a test reminder: only checks that the buttons work.
    case testDone(taskId: String)
    /// Open the app at something (`action` as `pending` reports it).
    case openApp(action: String, id: String)
    case nothing
}

public enum ActionId {
    public static let done = "hw.done"
    public static let reschedule = "hw.reschedule"
}

/// The same choices as Android's AlarmReceiver and ActionReceiver.
public func outcome(_ action: NotificationAction, userInfo: [AnyHashable: Any]) -> Outcome {
    guard let id = userInfo["taskId"] as? String, !id.isEmpty else { return .nothing }
    let test = userInfo["test"] as? Bool ?? false
    let kind = userInfo["kind"] as? String ?? ""
    let open = userInfo["open"] as? String ?? ""
    switch action {
    case .done:
        return test ? .testDone(taskId: id) : .recordDone(taskId: id)
    case .reschedule:
        // P6 and P7 want a choice of moment, so this opens the app.
        return .openApp(action: "reschedule", id: id)
    case .tap:
        if kind == "notice" && !open.isEmpty { return .openApp(action: "open_notice", id: open) }
        return .openApp(action: "open", id: id)
    case .dismiss, .other:
        return .nothing
    }
}

public enum Links {
    /// The item in a sticker's link, `housewright://item/<id>` (D-30), or nil.
    public static func itemId(fromSticker url: URL) -> String? {
        guard url.scheme?.lowercased() == "housewright", url.host?.lowercased() == "item" else {
            return nil
        }
        guard let id = url.pathComponents.first(where: { $0 != "/" }) else { return nil }
        let ok = id.count == 36 && id.allSatisfy { $0.isHexDigit || $0 == "-" }
        return ok ? id : nil
    }

    /// Only three kinds of link may leave the app, as on Android: a phone
    /// number (iOS asks before calling), an e-mail address, and a web page.
    /// The interface has already applied the safe-link rules (safeHref).
    public static func isAllowedExternal(_ url: URL) -> Bool {
        guard let s = url.scheme?.lowercased() else { return false }
        return ["tel", "mailto", "https", "http"].contains(s)
    }
}

public struct CoreError: Error, Equatable {
    public let message: String
    public init(message: String) { self.message = message }
}

public enum CoreResult {
    /// The core's answer, `{"ok": ...}` or `{"error": {"message": ...}}`:
    /// the value, or a thrown `CoreError` with the core's message.
    public static func parse(_ text: String) throws -> Any? {
        guard let data = text.data(using: .utf8),
            let obj = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
                as? [String: Any]
        else { throw CoreError(message: "the core gave no answer") }
        if let err = obj["error"] {
            let message = (err as? [String: Any])?["message"] as? String ?? "core error"
            throw CoreError(message: message)
        }
        let ok = obj["ok"]
        return ok is NSNull ? nil : ok
    }
}
