import XCTest

@testable import RemindersCore

final class DeviceKeyRuleTests: XCTestCase {
    func testOnlyACertainNoMakesANewKey() {
        let k = Data(repeating: 7, count: 32)
        XCTAssertEqual(DeviceKeyRule.action(.found(k)), .use(k))
        XCTAssertEqual(DeviceKeyRule.action(.notFound), .create)
        XCTAssertEqual(DeviceKeyRule.action(.unavailable), .notNow)
        // A damaged item is left alone, never replaced.
        XCTAssertEqual(DeviceKeyRule.action(.found(Data(repeating: 7, count: 31))), .notNow)
        XCTAssertEqual(DeviceKeyRule.action(.found(Data())), .notNow)
    }

    func testTheCoreArguments() {
        let k = Data(repeating: 1, count: 32)
        XCTAssertEqual(DeviceKeyRule.args(k)["key"] as? String, k.base64EncodedString())
        XCTAssertTrue(DeviceKeyRule.args(nil)["key"] is NSNull)
        XCTAssertTrue(DeviceKeyRule.args(Data(count: 3))["key"] is NSNull)
        // JSONSerialization accepts both forms.
        XCTAssertTrue(JSONSerialization.isValidJSONObject(DeviceKeyRule.args(nil)))
        XCTAssertTrue(JSONSerialization.isValidJSONObject(DeviceKeyRule.args(k)))
    }
}
