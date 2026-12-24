import XCTest

final class ComposerUITests: XCTestCase {
    func app() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["UI_TEST"] = "1"
        app.launch()
        return app
    }

    func testNativeTypingMultilineAndSendKeepKeyboard() {
        let app = app()
        let input = app.textViews["native-message-input"]
        XCTAssertTrue(input.waitForExistence(timeout: 5))
        input.tap()
        input.typeText("hello\nworld")
        XCTAssertEqual(input.value as? String, "hello\nworld")
        app.buttons["native-message-send"].tap()
        XCTAssertEqual(app.staticTexts["sent-message"].label,
            "hello\nworld")
        XCTAssertTrue(app.keyboards.firstMatch.exists)
        input.typeText("!")
        XCTAssertEqual(input.value as? String, "hello\nworld!")
    }

    func testNativeInputRetainsKeyboardAndSelectionAcrossMessageMenu() {
        let app = app()
        let input = app.textViews["native-message-input"]
        XCTAssertTrue(input.waitForExistence(timeout: 5))
        input.tap()
        input.typeText("keep draft")
        app.staticTexts["fixture-message"].press(forDuration: 1)
        let copy = app.buttons["Copy"].firstMatch
        XCTAssertTrue(copy.waitForExistence(timeout: 3))
        copy.tap()
        XCTAssertTrue(app.keyboards.firstMatch.exists)
        input.typeText("!")
        XCTAssertEqual(input.value as? String, "keep draft!")
    }
}
