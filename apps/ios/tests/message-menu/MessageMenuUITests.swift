import XCTest

final class MessageMenuUITests: XCTestCase {
    func testBothHeaderButtonsKeepPixelsAfterMenuDismissal() {
        for flag in ["--header-list", "--header-chat"] {
            let app = XCUIApplication()
            app.launchArguments = [flag]
            app.launch()
            let trigger = app.buttons[flag == "--header-list"
                ? "header-menu-list" : "header-menu-chat"]
            XCTAssertTrue(trigger.waitForExistence(timeout: 5))
            let before = trigger.screenshot().pngRepresentation
            for _ in 0..<3 {
                trigger.tap()
                let action = app.buttons[flag == "--header-list"
                    ? "Settings" : "Info"].firstMatch
                XCTAssertTrue(action.waitForExistence(timeout: 3))
                app.coordinate(withNormalizedOffset:
                    CGVector(dx: 0.05, dy: 0.65)).tap()
                XCTAssertFalse(action.exists)
                XCTAssertEqual(trigger.screenshot().pngRepresentation,
                    before)
            }
        }
    }

    func testRevealedSearchWaitsForTapBeforeFocusing() {
        let app = XCUIApplication()
        app.launchArguments = ["--header-search-reveal"]
        app.launch()
        let reveal = app.buttons["reveal-chat-list-search"]
        XCTAssertTrue(reveal.waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["header-menu-list"].exists)
        XCTAssertFalse(app.searchFields.firstMatch.exists)
        XCTAssertFalse(app.keyboards.firstMatch.exists)
        let row = reveal.coordinate(withNormalizedOffset:
            CGVector(dx: 0.5, dy: 0.5))
        row.press(forDuration: 0.1, thenDragTo:
            row.withOffset(CGVector(dx: 0, dy: -18)))
        XCTAssertFalse(app.searchFields.firstMatch.exists)
        XCTAssertFalse(app.keyboards.firstMatch.exists)
        reveal.tap()
        let search = app.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 3))
        XCTAssertTrue(app.keyboards.firstMatch.exists)
        XCTAssertFalse(app.buttons["header-menu-list"].exists)
        search.typeText("Alpha")
        app.buttons["close-list-search"].tap()
        XCTAssertTrue(app.buttons["header-menu-list"].exists)
        XCTAssertFalse(reveal.exists)
    }

    func testSearchReplacesHeaderAndCloseRestoresMenu() {
        let app = XCUIApplication()
        app.launchArguments = ["--header-search"]
        app.launch()
        let search = app.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        search.tap()
        search.typeText("Alpha")
        XCTAssertFalse(app.buttons["header-menu-list"].exists)
        let close = app.buttons["close-list-search"]
        XCTAssertTrue(close.isHittable)
        close.tap()
        let menu = app.buttons["header-menu-list"]
        XCTAssertTrue(menu.waitForExistence(timeout: 3))
        menu.tap()
        let settings = app.buttons["Settings"].firstMatch
        XCTAssertTrue(settings.waitForExistence(timeout: 3))
        settings.tap()
        XCTAssertEqual(app.staticTexts["fixture-message-0"].value
            as? String, "header chosen 5")
    }

    func testHeaderListTapShowsNativeMenuAndRoutesSettings() {
        let app = XCUIApplication()
        app.launchArguments = ["--header-list"]
        app.launch()
        let trigger = app.buttons["header-menu-list"]
        XCTAssertTrue(trigger.waitForExistence(timeout: 5))
        trigger.tap()
        let settings = app.buttons["Settings"].firstMatch
        XCTAssertTrue(settings.waitForExistence(timeout: 3))
        XCTAssertTrue(settings.isHittable)
        settings.tap()
        XCTAssertEqual(app.staticTexts["fixture-message-0"].value
            as? String, "header chosen 5")
    }

    func testHeaderChatProgrammaticOpenUsesPermittedActions() {
        let app = XCUIApplication()
        app.launchArguments = ["--header-chat"]
        app.launch()
        app.buttons["Open header menu"].tap()
        let info = app.buttons["Info"].firstMatch
        XCTAssertTrue(info.waitForExistence(timeout: 3))
        XCTAssertFalse(app.buttons["Rename group"].exists)
        info.tap()
        XCTAssertEqual(app.staticTexts["fixture-message-0"].value
            as? String, "header chosen 1")
    }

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
    func testMessageMenuKeepsOpenKeyboardAndDraft() {
        let app = XCUIApplication()
        app.launch()
        let input = app.textFields["fixture-composer"]
        XCTAssertTrue(input.waitForExistence(timeout: 5))
        input.tap()
        input.typeText("keep draft")
        XCTAssertTrue(app.keyboards.firstMatch.exists)
        app.staticTexts["fixture-message-0"].press(forDuration: 1)
        let copy = app.buttons["Copy"].firstMatch
        XCTAssertTrue(copy.waitForExistence(timeout: 3))
        copy.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 3))
        XCTAssertEqual(input.value as? String, "keep draft")
        input.typeText("!")
        XCTAssertEqual(input.value as? String, "keep draft!")
        app.staticTexts["fixture-message-0"].press(forDuration: 1)
        XCTAssertTrue(copy.waitForExistence(timeout: 3))
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.1))
            .tap()
        XCTAssertFalse(copy.waitForExistence(timeout: 1))
        XCTAssertTrue(app.keyboards.firstMatch.exists)
        input.typeText("?")
        XCTAssertEqual(input.value as? String, "keep draft!?")
    }

    func testSenderTapShowsNativeParticipantMenu() {
        let app = XCUIApplication()
        app.launch()
        let sender = app.buttons["fixture-sender"]
        XCTAssertTrue(sender.waitForExistence(timeout: 5))
        sender.tap()
        let owner = app.buttons["Make Owner"].firstMatch
        XCTAssertTrue(owner.waitForExistence(timeout: 3))
        XCTAssertTrue(app.buttons["Verify"].firstMatch.isHittable)
        owner.tap()
        XCTAssertEqual(app.staticTexts["fixture-message-0"].value
            as? String, "chosen 4")
    }

    func testSenderTapKeepsKeyboardAndDraft() {
        let app = XCUIApplication()
        app.launch()
        let input = app.textFields["fixture-composer"]
        XCTAssertTrue(input.waitForExistence(timeout: 5))
        input.tap()
        input.typeText("keep draft")
        app.buttons["fixture-sender"].tap()
        let more = app.buttons["More…"].firstMatch
        XCTAssertTrue(more.waitForExistence(timeout: 3))
        more.tap()
        XCTAssertTrue(app.keyboards.firstMatch.exists)
        XCTAssertEqual(input.value as? String, "keep draft")
        input.typeText("!")
        XCTAssertEqual(input.value as? String, "keep draft!")
    }

    func testMemberHoldShowsNativeParticipantMenu() {
        let app = XCUIApplication()
        app.launch()
        let member = app.staticTexts["fixture-message-4"]
        XCTAssertTrue(member.waitForExistence(timeout: 5))
        member.press(forDuration: 1)
        XCTAssertTrue(app.buttons["Verify"].firstMatch
            .waitForExistence(timeout: 3))
        app.buttons["More…"].firstMatch.tap()
        XCTAssertEqual(app.staticTexts["fixture-message-0"].value
            as? String, "chosen 11")
    }

    private func avatarWidth(_ image: UIImage) -> Int {
        guard let cg = image.cgImage else { return 0 }
        let width = cg.width
        let height = cg.height
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        bytes.withUnsafeMutableBytes { buffer in
            let context = CGContext(data: buffer.baseAddress,
                width: width, height: height, bitsPerComponent: 8,
                bytesPerRow: width * 4,
                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo:
                    CGBitmapInfo.byteOrder32Big.rawValue |
                    CGImageAlphaInfo.premultipliedLast.rawValue)!
            context.draw(cg, in: CGRect(x: 0, y: 0,
                width: width, height: height))
        }
        var left = width
        var right = -1
        for y in 0..<height {
            for x in 0..<width {
                let at = (y * width + x) * 4
                if bytes[at] > 247 && bytes[at + 1] > 67
                    && bytes[at + 1] < 87 && bytes[at + 2] < 8 {
                    left = min(left, x)
                    right = max(right, x)
                }
            }
        }
        return max(0, right - left + 1)
    }

    func testLandscapeChatPreviewKeepsOriginalContentScale() {
        let app = XCUIApplication()
        app.launch()
        defer { XCUIDevice.shared.orientation = .portrait }
        XCUIDevice.shared.orientation = .landscapeLeft
        let landscape = NSPredicate { _, _ in
            app.frame.width > app.frame.height
        }
        expectation(for: landscape, evaluatedWith: app)
        waitForExpectations(timeout: 5)
        let row = app.staticTexts["fixture-message-3"]
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        let before = avatarWidth(app.screenshot().image)
        XCTAssertGreaterThan(before, 80)
        row.press(forDuration: 1)
        XCTAssertTrue(app.buttons["Info"].firstMatch
            .waitForExistence(timeout: 3))
        let shot = app.screenshot()
        let attachment = XCTAttachment(screenshot: shot)
        attachment.lifetime = .keepAlways
        add(attachment)
        let after = avatarWidth(shot.image)
        print("row preview avatar width: \(before) -> \(after) pixels")
        XCTAssertGreaterThanOrEqual(Double(after), Double(before) * 0.95,
            "native preview must not shrink the row content")
    }
}
