import XCTest

final class KeyboardTests: XCTestCase {
    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-AppleLanguages", "(en)",
                               "-AppleLocale", "en_US"]
        XCUIDevice.shared.orientation = .portrait
        app.launch()
        XCTAssertTrue(
            app.buttons["Focus GPUI"].waitForExistence(timeout: 10))
        return app
    }

    private func focus(_ app: XCUIApplication) {
        app.buttons["Focus GPUI"].tap()
        XCTAssertTrue(
            app.keyboards.firstMatch.waitForExistence(timeout: 5))
    }

    private func typeDashes(_ app: XCUIApplication) {
        if app.keys["numbers"].exists { app.keys["numbers"].tap() }
        else if app.keys["123"].exists { app.keys["123"].tap() }
        app.keys["-"].tap()
        app.keys["-"].tap()
        app.keys["space"].tap()
    }

    private func value(_ app: XCUIApplication, _ expected: String) {
        for id in ["GPUI value", "Native value"] {
            let label = app.staticTexts[id]
            let correct = NSPredicate(format: "label == %@", expected)
            expectation(for: correct, evaluatedWith: label)
        }
        waitForExpectations(timeout: 5)
        XCTAssertEqual(app.staticTexts["GPUI value"].label, expected)
        XCTAssertEqual(app.staticTexts["Native value"].label, expected)
    }

    func testPreparedReplacementSelection() {
        let app = launch()
        focus(app)
        app.buttons["Prepared replacement"].tap()
        value(app, "—")
    }

    func testGpuiCaretStillProjectsBeforeTheNextNativeEdit() {
        let app = launch()
        focus(app)
        app.typeText("ab")
        value(app, "ab")
        app.buttons["GPUI left"].tap()
        app.typeText("X")
        value(app, "aXb")
    }

    func testGpuiCaretChangesBeforeAnImmediateNativeInsert() {
        let app = launch()
        focus(app)
        app.typeText("ab")
        value(app, "ab")
        app.buttons["Left and type"].tap()
        value(app, "aXb")
    }

    func testNativeCompositionKeepsCommittedText() {
        let app = launch()
        focus(app)
        app.buttons["Compose locally"].tap()
        value(app, "你")
    }

    func testSoftwareKeyboardSmartDash() {
        let app = launch()
        let reference = app.textViews["Native reference"]
        reference.tap()
        typeDashes(app)
        XCTAssertEqual(reference.value as? String, "— ")
        focus(app)
        typeDashes(app)
        value(app, "— ")
    }
}
