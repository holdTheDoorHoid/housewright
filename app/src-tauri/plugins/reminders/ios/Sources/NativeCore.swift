// The bridge into the Rust core (app/src-tauri/src/ios.rs), the iOS twin of
// Android's NativeCore.kt. The app hands over three C functions before
// Tauri starts, so this package never links against the app itself.

import Foundation
import RemindersCore

public typealias SetDbPathFn = @convention(c) (UnsafePointer<CChar>?) -> Void
public typealias CoreCallFn =
    @convention(c) (UnsafePointer<CChar>?, UnsafePointer<CChar>?, UnsafePointer<CChar>?) ->
    UnsafeMutablePointer<CChar>?
public typealias CoreFreeFn = @convention(c) (UnsafeMutablePointer<CChar>?) -> Void

@_cdecl("housewright_reminders_set_core")
public func housewrightRemindersSetCore(
    _ setDbPath: SetDbPathFn?, _ call: CoreCallFn?, _ free: CoreFreeFn?
) {
    // Optional function types are escaping; Rust never passes null.
    NativeCore.connect(setDbPath: setDbPath, call: call, free: free)
}

enum NativeCore {
    private static var setDbPathFn: SetDbPathFn?
    private static var callFn: CoreCallFn?
    private static var freeFn: CoreFreeFn?
    private static let lock = NSLock()

    static func connect(setDbPath: SetDbPathFn?, call: CoreCallFn?, free: CoreFreeFn?) {
        lock.lock()
        defer { lock.unlock() }
        setDbPathFn = setDbPath
        callFn = call
        freeFn = free
    }

    /// In the app's sandbox: Application Support/<bundle id>/housewright.db,
    /// with photos and documents beside it (D-71). Kept with the phone's
    /// own backup (D-235).
    static var dbPath: String {
        let base =
            FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSTemporaryDirectory())
        let dir = base.appendingPathComponent(
            Bundle.main.bundleIdentifier ?? "app.housewright", isDirectory: true)
        return dir.appendingPathComponent("housewright.db").path
    }

    /// Tell the core where the database is before the interface asks for
    /// anything, so Tauri commands and the notification delegate open the
    /// same file.
    static func tellDbPath() {
        lock.lock()
        let f = setDbPathFn
        lock.unlock()
        dbPath.withCString { f?($0) }
    }

    /// Run one core command: the value, or a thrown `CoreError` with the
    /// core's message.
    static func run(_ cmd: String, _ args: [String: Any] = [:]) throws -> Any? {
        lock.lock()
        defer { lock.unlock() }
        guard let call = callFn, let free = freeFn else {
            throw CoreError(message: "the core is not connected")
        }
        let data = try JSONSerialization.data(withJSONObject: args)
        let argsText = String(decoding: data, as: UTF8.self)
        let out: String = dbPath.withCString { p in
            cmd.withCString { c in
                argsText.withCString { a in
                    guard let r = call(p, c, a) else { return "" }
                    defer { free(r) }
                    return String(cString: r)
                }
            }
        }
        return try CoreResult.parse(out)
    }
}
