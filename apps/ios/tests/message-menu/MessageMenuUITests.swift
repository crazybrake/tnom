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
    func testChatRowLongPressUsesNativeMenuAndRenameAction() {
        let app = XCUIApplication()
        app.launch()
        let row = app.staticTexts["fixture-message-3"]
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        row.press(forDuration: 1)
        let rename = app.buttons["Rename…"].firstMatch
        XCTAssertTrue(rename.waitForExistence(timeout: 3))
        XCTAssertTrue(app.buttons["Info"].firstMatch.isHittable)
        XCTAssertTrue(app.buttons["Delete chat"].firstMatch.isHittable)
        rename.tap()
        XCTAssertEqual(app.staticTexts["fixture-message-0"].value
            as? String, "chosen 4")
    }
}
