// swift-tools-version:5.5
// The iOS half of Housewright's reminders plugin (D-234). Built by the
// plugin's build.rs (through Tauri and swift-rs) when the app is built for
// iOS; `.tauri/tauri-api` is copied in by that build.

import PackageDescription

let package = Package(
    name: "tauri-plugin-reminders",
    platforms: [
        .macOS(.v10_15),
        .iOS(.v15),
    ],
    products: [
        .library(
            name: "tauri-plugin-reminders",
            type: .static,
            targets: ["tauri-plugin-reminders"])
    ],
    dependencies: [
        .package(name: "Tauri", path: "../.tauri/tauri-api"),
        .package(path: "RemindersCore"),
    ],
    targets: [
        .target(
            name: "tauri-plugin-reminders",
            dependencies: [
                .byName(name: "Tauri"),
                .product(name: "RemindersCore", package: "RemindersCore"),
            ],
            path: "Sources")
    ]
)
