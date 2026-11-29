// The one rule the iPhone's Keychain code follows for the device-local key
// that seals the sync secrets (security review SH-1). The Rust core decides
// what a missing or different key means; this only makes sure the phone
// never hands over a NEW key unless the Keychain said for certain that it
// has none. Anything else (the phone not unlocked since it started, a
// Keychain error, a damaged item) is "not now", which changes nothing.

import Foundation

public enum DeviceKeyRule {
    /// What the Keychain answered.
    public enum Lookup: Equatable {
        case found(Data)
        /// `errSecItemNotFound`: this phone has no key (first start, or a
        /// copy restored from a backup or another phone).
        case notFound
        /// Any other answer, such as `errSecInteractionNotAllowed` before
        /// the first unlock.
        case unavailable
    }

    public enum Action: Equatable {
        case use(Data)
        case create
        case notNow
    }

    public static let keyLength = 32

    public static func action(_ lookup: Lookup) -> Action {
        switch lookup {
        case .found(let d):
            // A damaged item is never replaced: "not now" keeps the data.
            return d.count == keyLength ? .use(d) : .notNow
        case .notFound:
            return .create
        case .unavailable:
            return .notNow
        }
    }

    /// The arguments of the core's `native_device_key` command.
    public static func args(_ key: Data?) -> [String: Any] {
        if let k = key, k.count == keyLength {
            return ["key": k.base64EncodedString()]
        }
        return ["key": NSNull()]
    }
}
