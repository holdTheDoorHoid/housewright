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
    /// Set by the core when this device hides reminder details on the lock
    /// screen: the only text the notification may show. iOS cannot hide
    /// text on the lock screen alone per app, so it is shown everywhere.
    public let publicTitle: String?
    public let publicBody: String?
    /// Which buttons (D-323), as the core decides: "flexible" or
    /// "life_safety". Absent (an older core): the life-safety set.
    public let buttons: String?

    public init(
        taskId: String, kind: String, atMs: Int64, title: String, body: String,
        open: String? = nil, test: Bool = false,
        publicTitle: String? = nil, publicBody: String? = nil, buttons: String? = nil
    ) {
        self.taskId = taskId
        self.kind = kind
        self.atMs = atMs
        self.title = title
        self.body = body
        self.open = open
        self.test = test
        self.publicTitle = publicTitle
        self.publicBody = publicBody
        self.buttons = buttons
    }

    /// From the core's JSON object; nil when the task or the time is missing.
    public init?(json: [String: Any]) {
        guard let id = json["task_id"] as? String, !id.isEmpty,
            let at = json["at_ms"] as? NSNumber
        else { return nil }
        let open = json["open"] as? String
        let plain = json["public"] as? [String: Any]
        self.init(
            taskId: id,
            kind: json["kind"] as? String ?? "",
            atMs: at.int64Value,
            title: json["title"] as? String ?? "",
            body: json["body"] as? String ?? "",
            open: (open?.isEmpty ?? true) ? nil : open,
            test: json["test"] as? Bool ?? false,
            publicTitle: plain?["title"] as? String,
            publicBody: plain?["body"] as? String,
            buttons: json["buttons"] as? String
        )
    }

    public var date: Date { Date(timeIntervalSince1970: Double(atMs) / 1000) }

    /// A notice (a warranty ending, a licence lapsing) is not a task: no
    /// Done or Reschedule; tapping it opens what it is about.
    public var isNotice: Bool { kind == "notice" && !(open ?? "").isEmpty }

    /// Whether the core asked for the details to stay off the lock screen.
    public var hidesDetails: Bool { publicTitle != nil || publicBody != nil }

    /// What the notification says at the top, as on Android (only the
    /// plain line when details are hidden).
    public var displayTitle: String {
        let shown = hidesDetails ? (publicTitle ?? "") : title
        return (test ? "Test: " : "") + (shown.isEmpty ? "Home maintenance" : shown)
    }

    /// The notification's text (only the plain line when details are hidden).
    public var displayBody: String {
        hidesDetails ? (publicBody ?? "") : body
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
    /// Life safety: Done · Tomorrow · Reschedule… (D-323).
    public static let taskCategory = "hw.task"
    /// Everything else: Done · Saturday · Skip this time.
    public static let flexibleCategory = "hw.task.flexible"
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
        if r.isNotice { return noticeCategory }
        return r.buttons == "flexible" ? flexibleCategory : taskCategory
    }
}

/// What the person did with a notification, in Housewright's terms.
public enum NotificationAction: Equatable {
    case tap, done, reschedule, dismiss, other
    /// A one-tap move (D-323): "tomorrow", "saturday" or "skip".
    case move(String)
}

public enum Outcome: Equatable {
    /// Record the completion through the core, without opening the app (P1).
    case recordDone(taskId: String)
    /// Done on a test reminder: only checks that the buttons work.
    case testDone(taskId: String)
    /// Record a one-tap move through the core, without opening the app.
    case recordMove(taskId: String, how: String)
    /// Open the app at something (`action` as `pending` reports it).
    case openApp(action: String, id: String)
    case nothing
}

public enum ActionId {
    public static let done = "hw.done"
    public static let reschedule = "hw.reschedule"
    public static let tomorrow = "hw.move.tomorrow"
    public static let saturday = "hw.move.saturday"
    public static let skip = "hw.move.skip"

    /// The move a button stands for, or nil.
    public static func move(_ identifier: String) -> String? {
        switch identifier {
        case tomorrow: return "tomorrow"
        case saturday: return "saturday"
        case skip: return "skip"
        default: return nil
        }
    }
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
    case .move(let how):
        // A test reminder records nothing, whichever button.
        return test ? .testDone(taskId: id) : .recordMove(taskId: id, how: how)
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
    /// The interface's safe-link rule (safeHref), checked again here
    /// (security review SH-6): https; plain http only to this phone itself;
    /// never a user name or password in the link.
    public static func isAllowedExternal(_ url: URL) -> Bool {
        guard let s = url.scheme?.lowercased(),
            let c = URLComponents(url: url, resolvingAgainstBaseURL: false),
            c.user == nil, c.password == nil
        else { return false }
        let host = (c.host ?? "").lowercased()
        switch s {
        case "tel", "mailto":
            return c.host == nil && !c.path.isEmpty
        case "https":
            return !host.isEmpty
        case "http":
            return ["localhost", "127.0.0.1", "::1", "[::1]"].contains(host)
        default:
            return false
        }
    }
}

/// Files handed to Quick Look or the share sheet (security review SH-2,
/// SH-4): only a file directly in the cache's `shared` folder, found by
/// the NAME `save_for_viewer` returned, and only a few types.
public enum SharedFiles {
    /// Types `share_file` accepts.
    public static let shareTypes: Set<String> = [
        "application/pdf", "image/jpeg", "image/png", "image/webp",
        "text/csv", "application/zip", "text/plain", "application/octet-stream",
        "text/calendar",
    ]

    /// Types `view_file` accepts, and the extensions each must carry
    /// (Quick Look goes by the file's name, not the type it was given).
    /// A calendar file is one the app wrote itself, never an attachment.
    static let viewTypes: [String: [String]] = [
        "application/pdf": ["pdf"],
        "image/jpeg": ["jpg", "jpeg"],
        "image/png": ["png"],
        "image/webp": ["webp"],
        "text/calendar": ["ics"],
    ]

    /// `<Caches>/<bundle id>/shared`, where the Rust shell writes the file
    /// (Tauri's app cache folder).
    public static func folder(caches: URL, bundleId: String) -> URL {
        caches.appendingPathComponent(bundleId, isDirectory: true)
            .appendingPathComponent("shared", isDirectory: true)
    }

    /// ASCII letters, digits, `.`, `-`, `_`; 1 to 120 characters; never
    /// starting with a dot (so never `.`, `..` or hidden).
    public static func isValidName(_ name: String) -> Bool {
        guard (1...120).contains(name.unicodeScalars.count), !name.hasPrefix(".") else { return false }
        return name.unicodeScalars.allSatisfy { u in
            switch u.value {
            case 0x30...0x39, 0x41...0x5A, 0x61...0x7A, 0x2E, 0x2D, 0x5F: return true
            default: return false
            }
        }
    }

    /// The file called `name` directly inside `folder`, or nil: a bad name,
    /// a file that does not exist or is a folder, or one that (through a
    /// link) is really somewhere else.
    public static func resolve(name: String, in folder: URL) -> URL? {
        guard isValidName(name) else { return nil }
        let dir = folder.standardizedFileURL.resolvingSymlinksInPath()
        let file = dir.appendingPathComponent(name).resolvingSymlinksInPath()
        var isDir: ObjCBool = false
        guard file.deletingLastPathComponent().standardizedFileURL.path == dir.path,
            FileManager.default.fileExists(atPath: file.path, isDirectory: &isDir),
            !isDir.boolValue
        else { return nil }
        return file
    }

    public static func shareable(_ mime: String) -> Bool { shareTypes.contains(mime) }

    /// An openable type, and a name ending with that type's extension.
    public static func viewable(name: String, mime: String) -> Bool {
        guard let exts = viewTypes[mime] else { return false }
        let lower = name.lowercased()
        return exts.contains { lower.hasSuffix(".\($0)") }
    }

    /// Delete everything in the folder; how many were removed.
    @discardableResult
    public static func clear(_ folder: URL) -> Int {
        let fm = FileManager.default
        guard let items = try? fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
        else { return 0 }
        var n = 0
        for item in items where (try? fm.removeItem(at: item)) != nil { n += 1 }
        return n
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
