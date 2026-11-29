// The bridge into the Rust core (app/src-tauri/src/ios.rs), the iOS twin of
// Android's NativeCore.kt. The app hands over three C functions before
// Tauri starts, so this package never links against the app itself.

import Foundation
import RemindersCore
import Security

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
        protectDataFolder()
        dbPath.withCString { f?($0) }
    }

    /// The data folder's protection class, set explicitly (SH-1): readable
    /// once the phone has been unlocked after it started, so "Done" on a
    /// reminder and background refreshes still work while it is locked
    /// ("complete" protection would break them). New files in the folder
    /// take its class; the database files already there are set too.
    static func protectDataFolder() {
        let fm = FileManager.default
        let dir = URL(fileURLWithPath: dbPath).deletingLastPathComponent()
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        let attrs: [FileAttributeKey: Any] = [
            .protectionKey: FileProtectionType.completeUntilFirstUserAuthentication
        ]
        try? fm.setAttributes(attrs, ofItemAtPath: dir.path)
        for suffix in ["", "-wal", "-shm"] where fm.fileExists(atPath: dbPath + suffix) {
            try? fm.setAttributes(attrs, ofItemAtPath: dbPath + suffix)
        }
    }

    /// Run one core command: the value, or a thrown `CoreError` with the
    /// core's message. The device-local key is handed over first (SH-1):
    /// a notification action may be the first thing to open the core.
    static func run(_ cmd: String, _ args: [String: Any] = [:]) throws -> Any? {
        DeviceKeyStore.ensure()
        return try send(cmd, args)
    }

    /// One core command, without the key check (`DeviceKeyStore` uses it).
    static func send(_ cmd: String, _ args: [String: Any]) throws -> Any? {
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

/// The device-local key that seals this device's sync secrets in the
/// database (SH-1): 32 random bytes in a Keychain item that is readable
/// after the first unlock and never leaves this phone
/// (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`: not synced to
/// iCloud Keychain, not restored onto another phone). The Rust core decides
/// what a missing or different key means; `DeviceKeyRule` makes sure a new
/// key is made only when the Keychain says for certain there is none.
enum DeviceKeyStore {
    private static let service = "app.housewright.device-key"
    private static let account = "sync-secrets"
    private static let lock = NSLock()
    /// The core has the key in this process.
    private static var handed = false

    /// Hand the key to the core, once per process. While it could not be
    /// given (a launch in the background before the first unlock), every
    /// call tries again.
    static func ensure() {
        lock.lock()
        defer { lock.unlock() }
        if handed { return }
        var key: Data?
        switch DeviceKeyRule.action(lookup()) {
        case .use(let d): key = d
        case .create: key = create()
        case .notNow: key = nil
        }
        if key == nil { hwLog.info("device key not available now") }
        do {
            _ = try NativeCore.send("native_device_key", DeviceKeyRule.args(key))
            if key != nil { handed = true }
        } catch {
            hwLog.error("could not hand the device key to the core")
        }
    }

    private static func baseQuery() -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }

    private static func lookup() -> DeviceKeyRule.Lookup {
        var q = baseQuery()
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        let status = SecItemCopyMatching(q as CFDictionary, &out)
        switch status {
        case errSecSuccess:
            if let d = out as? Data { return .found(d) }
            return .unavailable
        case errSecItemNotFound:
            return .notFound
        default:
            return .unavailable
        }
    }

    private static func create() -> Data? {
        let n = DeviceKeyRule.keyLength
        var bytes = [UInt8](repeating: 0, count: n)
        guard SecRandomCopyBytes(kSecRandomDefault, n, &bytes) == errSecSuccess else {
            return nil
        }
        let key = Data(bytes)
        for i in bytes.indices { bytes[i] = 0 }
        var add = baseQuery()
        add[kSecValueData as String] = key
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(add as CFDictionary, nil)
        if status == errSecSuccess { return key }
        // Made meanwhile: use that one, if it reads back whole.
        if status == errSecDuplicateItem, case .use(let d) = DeviceKeyRule.action(lookup()) {
            return d
        }
        return nil
    }
}
