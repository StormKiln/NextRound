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

    func testOpensTheFilePicker() {
        press("Import workout")
        press("Choose")
        let cancel = app.buttons["Cancel"].firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 20), "The document picker did not open")
        capture("file-picker")
        cancel.tap()
    }
}
