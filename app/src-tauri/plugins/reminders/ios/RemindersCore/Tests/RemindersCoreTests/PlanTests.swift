import XCTest

@testable import RemindersCore

final class PlanTests: XCTestCase {
    let now = Date(timeIntervalSince1970: 1_800_000_000)
    var nowMs: Int64 { 1_800_000_000_000 }

    func r(_ id: String, _ inMinutes: Int64, kind: String = "due", open: String? = nil)
        -> PlannedReminder
    {
        PlannedReminder(
            taskId: id, kind: kind, atMs: nowMs + inMinutes * 60_000, title: "Test the CO alarm",
            body: "Hallway.", open: open)
    }

    func testReadsTheCoresJson() throws {
        let json = """
            [{"task_id":"t1","kind":"due","at_ms":1800000060000,"title":"Clean the dryer vent","body":"Laundry room."},
             {"task_id":"w1","kind":"notice","at_ms":1800000120000,"title":"Warranty ends","body":"","open":"item/abc"},
             {"kind":"due","at_ms":1},
             "nonsense"]
            """
        let array = try JSONSerialization.jsonObject(with: Data(json.utf8)) as! [Any]
        let plan = Plan.parse(array)
        XCTAssertEqual(plan.count, 2)
        XCTAssertEqual(plan[0].taskId, "t1")
        XCTAssertEqual(plan[0].atMs, 1_800_000_060_000)
        XCTAssertFalse(plan[0].isNotice)
        XCTAssertTrue(plan[1].isNotice)
        XCTAssertEqual(Plan.category(for: plan[0]), Plan.taskCategory)
        XCTAssertEqual(Plan.category(for: plan[1]), Plan.noticeCategory)
    }

    /// "Hide reminder details on the lock screen": the core sends the plain
    /// line; iOS shows only that, everywhere. Without it nothing changes.
    func testHiddenDetailsShowOnlyThePlainLine() throws {
        let json = """
            [{"task_id":"t1","kind":"due","at_ms":1800000060000,"title":"Clean the dryer vent","body":"Laundry room.",
              "public":{"title":"Housewright","body":"A reminder is due. Open Housewright to see it."}},
             {"task_id":"t2","kind":"due","at_ms":1800000060000,"title":"Clean the dryer vent","body":"Laundry room."}]
            """
        let array = try JSONSerialization.jsonObject(with: Data(json.utf8)) as! [Any]
        let plan = Plan.parse(array)
        XCTAssertTrue(plan[0].hidesDetails)
        XCTAssertEqual(plan[0].displayTitle, "Housewright")
        XCTAssertEqual(plan[0].displayBody, "A reminder is due. Open Housewright to see it.")
        // The buttons still know the task.
        XCTAssertEqual(plan[0].userInfo["taskId"] as? String, "t1")
        XCTAssertEqual(Plan.category(for: plan[0]), Plan.taskCategory)
        XCTAssertFalse(plan[1].hidesDetails)
        XCTAssertEqual(plan[1].displayTitle, "Clean the dryer vent")
        XCTAssertEqual(plan[1].displayBody, "Laundry room.")
        var t = plan[0]
        t.test = true
        XCTAssertEqual(t.displayTitle, "Test: Housewright")
    }

    func testANoticeWithoutALinkIsATask() {
        XCTAssertFalse(r("w", 5, kind: "notice", open: nil).isNotice)
        XCTAssertFalse(r("w", 5, kind: "notice", open: "").isNotice)
    }

    /// iOS keeps at most 64 pending notifications: hand it the nearest ones
    /// and keep room for a test reminder.
    func testKeepsTheNearestWithinIosLimit() {
        let plan = (0..<100).reversed().map { r("t\($0)", Int64($0) + 1) }
        let chosen = Plan.nearest(plan, now: now)
        XCTAssertEqual(chosen.count, 62)
        XCTAssertEqual(Plan.capacity + Plan.reserved, 64)
        XCTAssertEqual(chosen.first?.taskId, "t0")
        XCTAssertEqual(chosen.last?.taskId, "t61")
        XCTAssertEqual(chosen.map(\.atMs), chosen.map(\.atMs).sorted())
    }

    func testDropsWhatIsAlreadyPast() {
        let plan = [r("past", -5), r("now", 0), r("soon", 1)]
        XCTAssertEqual(Plan.nearest(plan, now: now).map(\.taskId), ["soon"])
    }

    func testEqualTimesKeepTheCoresOrder() {
        let plan = [r("b", 5), r("a", 5), r("c", 1)]
        XCTAssertEqual(Plan.nearest(plan, now: now).map(\.taskId), ["c", "b", "a"])
        XCTAssertEqual(Plan.nearest(plan, now: now, limit: 0), [])
    }

    func testIdentifiersSeparatePlanFromTest() {
        var t = r("t1", 1)
        XCTAssertTrue(Plan.isPlan(Plan.identifier(t)))
        XCTAssertNotEqual(Plan.identifier(t), Plan.identifier(r("t1", 2)))
        t.test = true
        XCTAssertFalse(Plan.isPlan(Plan.identifier(t)))
        XCTAssertEqual(t.displayTitle, "Test: Test the CO alarm")
        XCTAssertEqual(PlannedReminder(taskId: "x", kind: "due", atMs: 1, title: "", body: "").displayTitle, "Home maintenance")
    }

    /// A test reminder's Done must never log a completion.
    func testTheButtonsMeanWhatTheyDoOnAndroid() {
        var t = r("t1", 1)
        XCTAssertEqual(outcome(.done, userInfo: t.userInfo), .recordDone(taskId: "t1"))
        XCTAssertEqual(outcome(.reschedule, userInfo: t.userInfo), .openApp(action: "reschedule", id: "t1"))
        XCTAssertEqual(outcome(.tap, userInfo: t.userInfo), .openApp(action: "open", id: "t1"))
        XCTAssertEqual(outcome(.dismiss, userInfo: t.userInfo), .nothing)
        t.test = true
        XCTAssertEqual(outcome(.done, userInfo: t.userInfo), .testDone(taskId: "t1"))
        let n = r("warranty:abc", 1, kind: "notice", open: "item/abc")
        XCTAssertEqual(outcome(.tap, userInfo: n.userInfo), .openApp(action: "open_notice", id: "item/abc"))
        XCTAssertEqual(outcome(.done, userInfo: [:]), .nothing)
    }

    /// D-323: the core chooses the buttons; moves are recorded like Done.
    func testButtonSetsAndOneTapMoves() throws {
        let flex = try XCTUnwrap(PlannedReminder(json: ["task_id": "t1", "at_ms": 1, "kind": "due", "buttons": "flexible"]))
        let safety = try XCTUnwrap(PlannedReminder(json: ["task_id": "t2", "at_ms": 1, "kind": "due", "buttons": "life_safety"]))
        let older = try XCTUnwrap(PlannedReminder(json: ["task_id": "t3", "at_ms": 1, "kind": "due"]))
        XCTAssertEqual(Plan.category(for: flex), Plan.flexibleCategory)
        XCTAssertEqual(Plan.category(for: safety), Plan.taskCategory)
        XCTAssertEqual(Plan.category(for: older), Plan.taskCategory, "no one-tap skip unless the core says so")
        XCTAssertEqual(ActionId.move(ActionId.skip), "skip")
        XCTAssertEqual(ActionId.move(ActionId.done), nil)
        XCTAssertEqual(outcome(.move("saturday"), userInfo: flex.userInfo), .recordMove(taskId: "t1", how: "saturday"))
        var test = flex
        test.test = true
        XCTAssertEqual(outcome(.move("skip"), userInfo: test.userInfo), .testDone(taskId: "t1"))
    }

    func testStickerLinks() {
        let id = "01a21fbc-5607-72ea-b419-dc88b45dcfbf"
        XCTAssertEqual(Links.itemId(fromSticker: URL(string: "housewright://item/\(id)")!), id)
        XCTAssertEqual(Links.itemId(fromSticker: URL(string: "HOUSEWRIGHT://ITEM/\(id)")!), id)
        XCTAssertNil(Links.itemId(fromSticker: URL(string: "housewright://item/nonsense")!))
        XCTAssertNil(Links.itemId(fromSticker: URL(string: "housewright://task/\(id)")!))
        XCTAssertNil(Links.itemId(fromSticker: URL(string: "https://item/\(id)")!))
        XCTAssertNil(Links.itemId(fromSticker: URL(string: "housewright://item/")!))
    }

    func testOnlyThreeKindsOfLinkLeaveTheApp() {
        for ok in ["tel:+12155550101", "mailto:ana@example.com", "https://www.cpsc.gov/Recalls", "http://localhost:8787/"] {
            XCTAssertTrue(Links.isAllowedExternal(URL(string: ok)!), ok)
        }
        for bad in [
            "javascript:alert(1)", "data:text/html,hi", "file:///etc/passwd", "sms:123", "housewright://item/x",
            // The interface's safeHref rule (SH-6).
            "http://example.com/", "http://192.168.1.1/", "https://user:pw@example.com/",
            "https://user@example.com/", "http://user@localhost/", "https:example.com",
        ] {
            XCTAssertFalse(Links.isAllowedExternal(URL(string: bad)!), bad)
        }
        for ok in ["http://127.0.0.1/", "http://[::1]:8080/", "HTTPS://example.com/"] {
            XCTAssertTrue(Links.isAllowedExternal(URL(string: ok)!), ok)
        }
    }

    // MARK: Shared files (SH-2, SH-4)

    private func sharedFixture() throws -> (cache: URL, shared: URL) {
        let fm = FileManager.default
        let cache = fm.temporaryDirectory.appendingPathComponent("hw-\(UUID().uuidString)", isDirectory: true)
        let shared = SharedFiles.folder(caches: cache, bundleId: "app.housewright")
        try fm.createDirectory(at: shared, withIntermediateDirectories: true)
        try Data("pdf".utf8).write(to: shared.appendingPathComponent("house-binder.pdf"))
        try Data("db".utf8).write(to: cache.appendingPathComponent("app.housewright/housewright.db"))
        addTeardownBlock { try? fm.removeItem(at: cache) }
        return (cache, shared)
    }

    func testOnlyFilesInTheSharedFolder() throws {
        let (_, shared) = try sharedFixture()
        XCTAssertNotNil(SharedFiles.resolve(name: "house-binder.pdf", in: shared))
        for bad in [
            "../housewright.db", "..", ".", "", "/etc/passwd", "shared/house-binder.pdf", "missing.pdf",
            ".hidden", "a/../house-binder.pdf", String(repeating: "x", count: 121), "h\u{00e9}.pdf",
        ] {
            XCTAssertNil(SharedFiles.resolve(name: bad, in: shared), bad)
        }
    }

    func testALinkOutOfTheFolderIsRefused() throws {
        let (cache, shared) = try sharedFixture()
        let fm = FileManager.default
        try fm.createSymbolicLink(
            at: shared.appendingPathComponent("link.pdf"),
            withDestinationURL: cache.appendingPathComponent("app.housewright/housewright.db"))
        XCTAssertNil(SharedFiles.resolve(name: "link.pdf", in: shared))
        try fm.createSymbolicLink(at: shared.appendingPathComponent("sub"), withDestinationURL: cache)
        XCTAssertNil(SharedFiles.resolve(name: "sub", in: shared))
    }

    func testOnlyListedTypes() {
        XCTAssertTrue(SharedFiles.shareable("application/zip"))
        XCTAssertTrue(SharedFiles.shareable("application/octet-stream"))
        for bad in ["application/vnd.android.package-archive", "text/html", "image/svg+xml", "TEXT/CSV", ""] {
            XCTAssertFalse(SharedFiles.shareable(bad), bad)
        }
        XCTAssertTrue(SharedFiles.viewable(name: "house-binder.pdf", mime: "application/pdf"))
        XCTAssertTrue(SharedFiles.viewable(name: "PHOTO.JPEG", mime: "image/jpeg"))
        XCTAssertFalse(SharedFiles.viewable(name: "page.html", mime: "image/png"))
        XCTAssertFalse(SharedFiles.viewable(name: "backup.zip", mime: "application/zip"))
        // A calendar file the app wrote: handed on, only under its own extension.
        XCTAssertTrue(SharedFiles.shareable("text/calendar"))
        XCTAssertTrue(SharedFiles.viewable(name: "Flush-heater.ics", mime: "text/calendar"))
        XCTAssertFalse(SharedFiles.viewable(name: "page.html", mime: "text/calendar"))
    }

    func testClearingEmptiesOnlyTheSharedFolder() throws {
        let (cache, shared) = try sharedFixture()
        XCTAssertEqual(SharedFiles.clear(shared), 1)
        XCTAssertNil(SharedFiles.resolve(name: "house-binder.pdf", in: shared))
        XCTAssertTrue(FileManager.default.fileExists(atPath: cache.appendingPathComponent("app.housewright/housewright.db").path))
    }

    func testCoreAnswers() throws {
        XCTAssertEqual(try CoreResult.parse(#"{"ok":true}"#) as? Bool, true)
        XCTAssertNil(try CoreResult.parse(#"{"ok":null}"#))
        XCTAssertEqual((try CoreResult.parse(#"{"ok":[1,2]}"#) as? [Any])?.count, 2)
        XCTAssertThrowsError(try CoreResult.parse(#"{"error":{"code":"invalid","message":"switch on a task first"}}"#)) {
            XCTAssertEqual($0 as? CoreError, CoreError(message: "switch on a task first"))
        }
        XCTAssertThrowsError(try CoreResult.parse(""))
    }
}
