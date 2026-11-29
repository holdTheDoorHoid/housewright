// swift-tools-version:5.5
// Housewright's reminder rules for iOS that need no system framework: which
// reminders to hand to iOS, what a tapped button means, which links may
// leave the app. Foundation only, so `swift test` runs on a Mac (or a macOS
// CI runner) without a simulator. The plugin in ../Sources uses it.

import PackageDescription

let package = Package(
    name: "RemindersCore",
    platforms: [
        .macOS(.v10_15),
        .iOS(.v15),
    ],
    products: [
        .library(name: "RemindersCore", targets: ["RemindersCore"])
    ],
    targets: [
        .target(name: "RemindersCore"),
        .testTarget(name: "RemindersCoreTests", dependencies: ["RemindersCore"]),
    ]
)
