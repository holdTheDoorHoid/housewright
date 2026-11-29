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
        for bad in ["javascript:alert(1)", "data:text/html,hi", "file:///etc/passwd", "sms:123", "housewright://item/x"] {
            XCTAssertFalse(Links.isAllowedExternal(URL(string: bad)!), bad)
        }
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
