import XCTest

final class InputTests: XCTestCase {
    private func launch(pasteProbe: Bool = false) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-AppleLanguages", "(en)",
                               "-AppleLocale", "en_US"]
        if pasteProbe {
            app.launchArguments += ["-imPasteProbe", "YES"]
        }
        XCUIDevice.shared.orientation = .portrait
        app.launch()
        return app
    }

    private func status(_ app: XCUIApplication, _ expected: String) {
        XCTAssertTrue(app.staticTexts["Status"].label.contains(expected),
                      app.staticTexts["Status"].label)
    }

    func testPasswordScreenWithoutTyping() {
        let app = launch()
        app.buttons["Password screen"].tap()
        status(app, "secure=1 responder=0 edits=0 replacements=1")
        XCTAssertEqual(app.state, .runningForeground)
        XCTAssertFalse(app.keyboards.firstMatch.exists)
    }

    func testInactiveSceneDeclinesBiometricRead() {
        let app = launch()
        app.buttons["Read while inactive"].tap()
        XCTAssertTrue(app.staticTexts["biometry=2 bytes=0"]
            .waitForExistence(timeout: 5))
    }

    func testRejectedBiometricsMakeOneAttemptAndReturnNoPassword() {
        let app = launch()
        app.buttons["Reject biometrics"].tap()
        XCTAssertTrue(app.staticTexts["biometry=2 bytes=0 attempts=1"]
            .waitForExistence(timeout: 5))
    }

    func testActiveCallbackCannotReopenTheLockTransition() {
        let app = launch()
        app.buttons["Lock transition"].tap()
        status(app, "activation=1,0,0,1")
    }

    func testMessageOnly() {
        let app = launch()
        app.buttons["Message"].tap()
        XCTAssertTrue(
            app.keyboards.firstMatch.waitForExistence(timeout: 5))
        app.typeText("hello")
        status(app, "secure=0 responder=1 edits=5 replacements=0")
        XCTAssertFalse(app.buttons["Passwords"].exists)
    }

    func testCaretTapOpensSystemPaste() {
        let app = launch(pasteProbe: true)
        let field = app.buttons["Paste field"]
        let paste = app.descendants(matching: .any)["Paste"].firstMatch

        field.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        XCTAssertFalse(paste.exists)

        field.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.5))
            .tap()
        XCTAssertFalse(paste.exists)

        field.tap()
        XCTAssertTrue(paste.waitForExistence(timeout: 5))
        XCTAssertFalse(app.staticTexts["Status"].label
            .contains("sample clipboard text"))
        paste.tap()
        status(app, "pasted=sample clipboard text")
    }

    func testPasswordThenMessageAndBack() {
        let app = launch()
        app.buttons["Password"].tap()
        XCTAssertTrue(
            app.keyboards.firstMatch.waitForExistence(timeout: 5))
        app.typeText("sample-only")
        status(app, "secure=1 responder=1 edits=11 replacements=1")
        XCTAssertTrue(app.buttons["Passwords"].exists)

        app.buttons["Message"].tap()
        app.typeText("hello")
        status(app, "secure=0 responder=1 edits=16 replacements=2")
        XCTAssertFalse(app.buttons["Passwords"].exists)
        app.typeText(" again")
        status(app, "edits=22 replacements=2")
        XCTAssertFalse(app.buttons["Passwords"].exists)

        app.buttons["Password"].tap()
        app.typeText("test")
        status(app, "secure=1 responder=1 edits=26 replacements=3")
        XCTAssertTrue(app.buttons["Passwords"].exists)
    }
}
