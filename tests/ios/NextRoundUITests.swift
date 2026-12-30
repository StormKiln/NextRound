import XCTest

@MainActor
final class NextRoundUITests: XCTestCase {
    private let app = XCUIApplication(bundleIdentifier: "com.stormkiln.nextround")

    override func setUp() async throws {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        app.launch()
        XCTAssertTrue(button("Set a countdown").waitForExistence(timeout: 60), "Home did not appear")
    }

    private func button(_ label: String) -> XCUIElement {
        // iOS reports a web button that has a pressed state as a toggle or switch, not as a button.
        let kinds: [XCUIElement.ElementType] = [.button, .toggle, .switch, .checkBox]
        return app.descendants(matching: .any).matching(
            NSPredicate(format: "label BEGINSWITH %@ AND elementType IN %@", label, kinds.map(\.rawValue))
        ).firstMatch
    }
    private func text(_ content: String) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", content)).firstMatch
    }
    private func press(_ label: String) {
        let target = button(label)
        XCTAssertTrue(target.waitForExistence(timeout: 10), "\(label) is missing from:\n\(app.debugDescription)")
        for _ in 0..<12 where !target.isHittable { app.swipeUp(velocity: .slow) }
        target.tap()
    }
    private func capture(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    func testRunsAndStopsAWorkout() {
        capture("home")
        press("Set a countdown")
        press("Start countdown")
        XCTAssertTrue(button("Pause workout").waitForExistence(timeout: 10))
        capture("runner-portrait")
        XCUIDevice.shared.orientation = .landscapeLeft
        sleep(2)
        capture("runner-landscape")
        XCUIDevice.shared.orientation = .portrait
        sleep(2)
        press("Pause workout")
        XCTAssertTrue(button("Resume workout").waitForExistence(timeout: 10))
        press("Stop workout")
        press("End workout")
        XCTAssertTrue(button("Start countdown").waitForExistence(timeout: 10))
    }

    func testSettingsMatchTheDevice() {
        press("Settings")
        XCTAssertTrue(text("The screen stays on").waitForExistence(timeout: 10))
        XCTAssertFalse(text("Dock").exists)
        XCTAssertFalse(button("Updates").exists)
        press("About")
        XCTAssertTrue(text("Made for iPhone and iPad").waitForExistence(timeout: 10))
        capture("settings")
    }

    func testKeepsTimeAndAlertsInTheBackground() {
        press("Settings")
        // The switch is disabled until iOS reports the current permission, and ignores taps until then.
        let ready = expectation(for: NSPredicate(format: "isEnabled == true"),
                                evaluatedWith: button("Notify me of round changes"))
        wait(for: [ready], timeout: 30)
        press("Notify me of round changes")
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let allow = springboard.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Allow")).firstMatch
        XCTAssertTrue(allow.waitForExistence(timeout: 20),
                      "iOS did not ask for permission.\n\(app.debugDescription)\n\(springboard.debugDescription)")
        capture("alert-permission")
        allow.tap()
        press("Close Settings")

        press("Set a countdown")
        press("Start countdown")
        XCTAssertTrue(button("Pause workout").waitForExistence(timeout: 10))
        XCUIDevice.shared.press(.home)
        // The lead-in ends while the app is suspended, so its cue arrives as a notification.
        let alert = springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS %@", "Your workout has started")).firstMatch
        XCTAssertTrue(alert.waitForExistence(timeout: 40),
                      "No notification for the first round.\n\(springboard.debugDescription)")
        capture("alert")
        sleep(5)
        app.activate()
        XCTAssertTrue(text("The timer kept running").waitForExistence(timeout: 10),
                      "No message after returning.\n\(app.debugDescription)")
        XCTAssertTrue(button("Pause workout").exists, "Returning paused the workout")
        capture("returned")
    }

    func testOpensTheFilePicker() {
        press("Import workout")
        press("Choose")
        let cancel = app.buttons["Cancel"].firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 20), "The document picker did not open")
        capture("file-picker")
        cancel.tap()
    }
}
