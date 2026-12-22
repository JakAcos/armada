import XCTest

/// Taps through the app against a real T3 Code server: pair, send, stop, approve, deny, sign out.
/// Opt in with a throwaway server that offers the free Replay (dev) provider:
///
///     TEST_RUNNER_ARMADA_LIVE_HOST=http://127.0.0.1:3791 TEST_RUNNER_ARMADA_LIVE_CODE=<pairing code> \
///       xcodebuild test -project native/ios/Armada.xcodeproj -scheme Armada -destination 'id=<simulator>'
///
/// The server needs a bot named Atlas whose chat uses a replay model, with a work thread named
/// "Update the copy on the pricing page" on the replay "approval" model. Use fresh data: replies
/// left by an earlier run would satisfy the same checks.
final class LiveServerTests: XCTestCase {
    private let app = XCUIApplication()

    @MainActor
    func testEveryButtonAgainstALiveServer() throws {
        let environment = ProcessInfo.processInfo.environment
        guard let host = environment["ARMADA_LIVE_HOST"], let code = environment["ARMADA_LIVE_CODE"] else {
            throw XCTSkip("Set ARMADA_LIVE_HOST and ARMADA_LIVE_CODE to run against a server.")
        }
        continueAfterFailure = false
        app.launch()
        if app.buttons["Server"].waitForExistence(timeout: 3) { signOut() }

        tap(app.buttons["Type the address and code instead"])
        type(host, into: app.textFields["Address, such as 100.64.0.1:3773"])
        type(code, into: app.textFields["Pairing code"])
        shot("1 pair")
        tap(app.buttons["Connect"])

        let bot = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Atlas, bot.'")).firstMatch
        see(bot)
        shot("2 home")
        tap(bot)

        // A draft survives leaving the chat.
        let composer = app.textFields["Message Atlas"]
        type("Add a clamp helper", into: composer)
        tap(app.navigationBars.buttons.element(boundBy: 0))
        tap(bot)
        see(composer)
        XCTAssertEqual(composer.value as? String, "Add a clamp helper")

        tap(app.buttons["Send"])
        see(app.descendants(matching: .any)["You: Add a clamp helper"].firstMatch)
        see(app.buttons["Stop"])
        shot("3 streaming")
        let replies = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'the tests pass'"))
        see(app.buttons["Send"], timeout: 60)
        see(replies.firstMatch)
        shot("4 answered")

        type("Do it again", into: composer)
        tap(app.buttons["Send"])
        tap(app.buttons["Stop"])
        see(app.staticTexts["Stopped by user"].firstMatch)
        see(app.buttons["Send"])
        shot("5 stopped")

        tap(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Work, '")).firstMatch)
        tap(app.buttons.matching(NSPredicate(format: "label CONTAINS 'Update the copy on the pricing page'")).firstMatch)
        for (answer, result) in [("Approve", "Approved"), ("Deny", "Denied")] {
            let button = app.buttons[answer]
            if !button.waitForExistence(timeout: 3) {
                type("Tighten the headline", into: app.textFields["Message"])
                tap(app.buttons["Send"])
            }
            see(button)
            shot("6 before \(answer)")
            let before = app.staticTexts.matching(identifier: result).count
            tap(button)
            wait(until: "\(result) shows once more") { self.app.staticTexts.matching(identifier: result).count > before || !button.exists }
            see(app.staticTexts[result].firstMatch)
            see(app.buttons["Send"], timeout: 30)
            shot("7 \(result)")
        }

        tap(app.navigationBars.buttons.element(boundBy: 0))
        tap(app.navigationBars.buttons.element(boundBy: 0))
        tap(app.navigationBars.buttons.element(boundBy: 0))

        // A hosted link names the server it leads to, and never replaces the pairing by itself.
        for answer in ["Cancel", "Switch"] {
            app.open(URL(string: "armada://pair?pairingUrl=https://app.t3.codes/pair?host%3D127.0.0.1:1%23token%3DNOPE")!)
            let question = app.alerts["Switch servers?"]
            see(question.staticTexts.matching(NSPredicate(format: "label CONTAINS 'connect this phone to 127.0.0.1.'")).firstMatch)
            shot("8 switch \(answer)")
            tap(question.buttons[answer])
        }
        let failure = app.alerts["Could not switch servers"]
        see(failure, timeout: 30)
        shot("9 switch failed")
        tap(failure.buttons["OK"])
        see(bot)

        signOut()
        see(app.buttons["Connect"])
    }

    private func signOut() {
        tap(app.buttons["Server"])
        tap(app.buttons["Sign Out"])
        // The menu closes before the confirmation opens; both name the same button.
        see(app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Sign out of '")).firstMatch)
        tap(app.buttons["Sign Out"].firstMatch)
    }

    private func type(_ text: String, into field: XCUIElement) {
        tap(field)
        field.typeText(text)
    }

    private func tap(_ element: XCUIElement, line: UInt = #line) {
        see(element, line: line)
        element.tap()
    }

    private func see(_ element: XCUIElement, timeout: TimeInterval = 15, line: UInt = #line) {
        XCTAssertTrue(element.waitForExistence(timeout: timeout), "\(element) did not appear", line: line)
    }

    private func wait(until what: String, _ done: @escaping () -> Bool) {
        let expectation = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in done() }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [expectation], timeout: 20), .completed, what)
    }

    private func shot(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
