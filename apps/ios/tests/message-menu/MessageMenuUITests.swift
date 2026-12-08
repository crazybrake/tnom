import XCTest

final class MessageMenuUITests: XCTestCase {
    func testLongPressShowsNativeActionsAndCopyDismisses() {
        let app = XCUIApplication()
        app.launch()
        let message = app.staticTexts["fixture-message-0"]
        XCTAssertTrue(message.waitForExistence(timeout: 5))
        message.press(forDuration: 1)
        let copy = app.buttons["Copy"].firstMatch
        XCTAssertTrue(copy.waitForExistence(timeout: 3))
        copy.tap()
        XCTAssertFalse(copy.waitForExistence(timeout: 1))
        XCTAssertEqual(message.value as? String, "chosen 1")
    }

    func testBottomAndLongMessageKeepNativeActionsReachable() {
        let app = XCUIApplication()
        app.launch()
        for index in [1, 2] {
            let message = app.staticTexts["fixture-message-\(index)"]
            message.press(forDuration: 1)
            let copy = app.buttons["Copy"].firstMatch
            XCTAssertTrue(copy.waitForExistence(timeout: 3))
            XCTAssertTrue(copy.isHittable)
            let delete = app.buttons["Delete for all"].firstMatch
            XCTAssertTrue(delete.isHittable)
            copy.tap()
        }
    }
}
