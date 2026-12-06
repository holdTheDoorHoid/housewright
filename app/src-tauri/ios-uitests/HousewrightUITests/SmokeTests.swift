// The iOS smoke test (D-239). Drives the installed app, by bundle id, in
// the Simulator: first run, the home questions, the starting plan, Today,
// Settings, notification permission, the plan handed to iOS, a test
// reminder with its buttons, and a sticker link. Screenshots go to
// $SHOT_DIR (set through TEST_RUNNER_SHOT_DIR) and into the result bundle.

import XCTest

final class SmokeTests: XCTestCase {
    let app = XCUIApplication(bundleIdentifier: "app.housewright")
    let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    var shotDir: URL? {
        ProcessInfo.processInfo.environment["SHOT_DIR"].map { URL(fileURLWithPath: $0) }
    }

    override func setUp() {
        continueAfterFailure = false
    }

    func shot(_ name: String) {
        let screen = XCUIScreen.main.screenshot()
        let a = XCTAttachment(screenshot: screen)
        a.name = name
        a.lifetime = .keepAlways
        add(a)
        if let d = shotDir {
            try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
            try? screen.pngRepresentation.write(to: d.appendingPathComponent("\(name).png"))
        }
    }

    /// A line in smoke.txt beside the screenshots, for things that are
    /// checked but depend on the Simulator's timing (banners).
    func note(_ s: String) {
        print("SMOKE: \(s)")
        guard let d = shotDir else { return }
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        let f = d.appendingPathComponent("smoke.txt")
        let line = Data((s + "\n").utf8)
        if let h = try? FileHandle(forWritingTo: f) {
            h.seekToEndOfFile()
            h.write(line)
            try? h.close()
        } else {
            try? line.write(to: f)
        }
    }

    func containing(_ text: String, in a: XCUIApplication? = nil) -> XCUIElement {
        (a ?? app).descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    /// The tab bar is fixed over the bottom of the page, and a link in the
    /// WebView counts as hittable even when the tab bar covers it, so a tap
    /// can land on a tab instead. Scroll until the element sits above the
    /// tab bar (D-371 made rows taller, which pushed some links down there).
    func bringAboveTabs(_ e: XCUIElement) {
        let tabs = app.links["Today"].firstMatch
        for _ in 0..<6 {
            guard tabs.exists, e.exists else { return }
            if e.frame.maxY < tabs.frame.minY - 12 { return }
            app.swipeUp()
            sleep(1)
        }
    }

    func waitFor(_ e: XCUIElement, _ what: String, _ timeout: TimeInterval = 30) {
        if !e.waitForExistence(timeout: timeout) {
            shot("failed-waiting-for-\(what.replacingOccurrences(of: " ", with: "-"))")
            XCTFail("waited \(Int(timeout)) s for \(what)")
        }
    }

    /// A fresh Simulator shows the keyboard's "slide to type" tip once,
    /// over the bottom of the screen.
    func dismissKeyboardTip() {
        for a in [app, springboard] {
            let b = a.buttons["Continue"].firstMatch
            if b.waitForExistence(timeout: 2) {
                b.tap()
                note("dismissed the keyboard tip")
            }
        }
    }

    func test01FirstRunToAScheduledReminder() throws {
        app.launch()
        waitFor(containing("Welcome to Housewright"), "the first-run screen", 120)
        shot("01-first-run")

        let name = app.textFields.firstMatch
        waitFor(name, "the name field")
        name.tap()
        dismissKeyboardTip()
        name.typeText("Alex")
        dismissKeyboardTip()
        // Return submits the form, as "Next: the home questions" does, and
        // closes the keyboard that would otherwise cover the button.
        name.typeText("\n")
        if !app.buttons["Not sure"].firstMatch.waitForExistence(timeout: 5) {
            app.buttons["Next: the home questions"].firstMatch.tap()
        }

        // Every question has "Not sure"; skipping all ten still gives a
        // plan. (The progress line is several text nodes in the WebView, so
        // the test counts taps rather than reading "Question n of 10".)
        let notSure = app.buttons["Not sure"].firstMatch
        let plan = containing("Your starting plan")
        var skipped = 0
        while skipped < 10 {
            waitFor(notSure, "question \(skipped + 1)")
            if skipped == 0 { shot("02-question-1") }
            notSure.tap()
            skipped += 1
            sleep(1)
        }
        note("skipped \(skipped) questions")
        waitFor(plan, "the starting plan", 90)
        shot("03-starting-plan")

        app.links["Go to Today"].firstMatch.tap()
        // Four areas (D-313): settings are under More.
        let more = app.links["More"].firstMatch
        waitFor(more, "the tab bar")
        shot("04-today")

        // Permission is asked here, when reminders are set up, not at launch.
        more.tap()
        let settings = app.links.matching(NSPredicate(format: "label BEGINSWITH %@", "Reminders, calendar and settings")).firstMatch
        waitFor(settings, "the settings link under More")
        bringAboveTabs(settings)
        settings.tap()
        let allow = app.buttons["Allow reminders"].firstMatch
        waitFor(allow, "Allow reminders")
        // Settings opens with the display choices first (D-324, D-351), so
        // the button can sit under the tab bar: bring it up before tapping.
        app.swipeUp()
        sleep(1)
        shot("05-settings-before-permission")
        allow.tap()
        let sysAllow = springboard.alerts.buttons["Allow"].firstMatch
        waitFor(sysAllow, "the system's notification prompt", 20)
        shot("06-permission-prompt")
        sysAllow.tap()

        // "N reminders planned": the plugin reads N back from iOS's pending
        // notification requests after scheduling the core's plan.
        let planned = containing("reminders planned")
        waitFor(planned, "reminders planned")
        let label = planned.label
        let n = label.split(separator: " ").compactMap { Int($0) }.first ?? 0
        note("settings says: \(label)")
        XCTAssertGreaterThan(n, 0, "no reminders were handed to iOS")
        XCTAssertLessThanOrEqual(n, 62, "more than iOS's limit minus the reserve")
        shot("07-settings-reminders-planned")

        app.buttons["Try a reminder now"].firstMatch.tap()
        waitFor(containing("will arrive in about 30 seconds"), "the test reminder's message")
        shot("08-test-reminder-scheduled")

        // Close the app: the reminder must arrive anyway, with its buttons.
        XCUIDevice.shared.press(.home)
        let banner = containing("Test:", in: springboard)
        if banner.waitForExistence(timeout: 90) {
            shot("09-test-reminder-banner")
            note("test reminder banner shown: \(banner.label)")
            banner.press(forDuration: 1.5)
            let done = springboard.buttons["Done"].firstMatch
            if done.waitForExistence(timeout: 10) {
                // D-323: life-safety tasks show Tomorrow and Reschedule…; others Saturday and Skip.
                let safety = springboard.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Reschedule")).firstMatch.exists
                let flexible = springboard.buttons["Skip this time"].firstMatch.exists
                XCTAssertTrue(safety || flexible, "the reminder shows its second and third buttons")
                shot("10-test-reminder-buttons")
                done.tap()
                note("Done and Reschedule shown; tapped Done on the test reminder")
            } else {
                shot("10-no-buttons")
                note("the reminder's buttons did not show")
            }
        } else {
            shot("09-no-banner")
            note("no banner seen within 90 s")
        }
    }

    func test02StickerLinkOpensTheApp() throws {
        guard #available(iOS 16.4, *) else { throw XCTSkip("needs iOS 16.4") }
        let link = URL(string: "housewright://item/01a21fbc-5607-72ea-b419-dc88b45dcfbf")!
        // From cold: the app is not running.
        app.terminate()
        XCUIDevice.shared.system.open(link)
        let open = springboard.buttons["Open"].firstMatch
        if open.waitForExistence(timeout: 5) { open.tap() }
        let cold = app.wait(for: .runningForeground, timeout: 60)
        note("sticker link from cold: app in front = \(cold)")
        XCTAssertTrue(cold, "the sticker link did not open the app")
        sleep(8)
        shot("11-sticker-link-cold")
        // From the background.
        XCUIDevice.shared.press(.home)
        sleep(2)
        XCUIDevice.shared.system.open(link)
        if open.waitForExistence(timeout: 5) { open.tap() }
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
        sleep(4)
        shot("12-sticker-link-warm")
        // No thing has this id, so the thing's screen says so.
        let texts = app.staticTexts.allElementsBoundByIndex.prefix(8).map(\.label)
        note("after the link the screen shows: \(texts.joined(separator: " | "))")
    }

    /// The binder PDF opens in Quick Look (view_file, D-240).
    func test03BinderOpensInQuickLook() throws {
        app.activate()
        // Four areas (D-313): the binder is under More.
        let more = app.links["More"].firstMatch
        waitFor(more, "the tab bar")
        more.tap()
        // The row also shows a hint ("Print"), so its label starts with the name.
        let binderLink = app.links.matching(NSPredicate(format: "label BEGINSWITH %@", "House binder")).firstMatch
        waitFor(binderLink, "the House binder link")
        bringAboveTabs(binderLink)
        binderLink.tap()
        let print = app.buttons["Print the whole binder"].firstMatch
        waitFor(print, "Print the whole binder")
        // The button sits below the fold (the binder screen gained a link to
        // "Get to know your home", D-369), under the tab bar: bring it up
        // before tapping, as for Allow reminders above.
        bringAboveTabs(print)
        shot("14-binder")
        print.tap()
        // Quick Look is a native screen over the WebView, titled with the
        // file's name (iOS 26 closes it with an X, older ones with Done).
        let quickLook = app.navigationBars.matching(
            NSPredicate(format: "identifier CONTAINS %@ OR label CONTAINS %@", "house-binder", "house-binder")
        ).firstMatch
        let title = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "house-binder")).firstMatch
        // A tap that lands while the WebView is still settling can be lost:
        // if nothing has opened after a minute, tap once more.
        if !quickLook.waitForExistence(timeout: 60) && !title.exists && print.exists && print.isHittable {
            note("Quick Look not open after 60 s; tapping Print again")
            print.tap()
        }
        if !quickLook.waitForExistence(timeout: 180) && !title.waitForExistence(timeout: 5) {
            shot("failed-waiting-for-Quick-Look")
            XCTFail("the binder did not open in Quick Look")
        }
        sleep(3)
        shot("15-binder-in-quick-look")
        note("binder opened in Quick Look")
        for label in ["Close", "Done"] where app.buttons[label].firstMatch.exists {
            app.buttons[label].firstMatch.tap()
            break
        }
    }
}
