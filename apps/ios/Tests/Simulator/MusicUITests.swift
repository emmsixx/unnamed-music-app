import UIKit
import XCTest

@MainActor
final class NativeMusicChecks: XCTestCase {
    private let app = XCUIApplication()

    private func launch(_ args: String...) {
        continueAfterFailure = false
        // XCTest can interrupt a failed assertion before a Swift defer runs.
        // Never inherit the last test's rotation.
        if XCUIDevice.shared.orientation != .portrait {
            XCUIDevice.shared.orientation = .portrait
        }
        app.launchArguments = args
        app.launch()
        if app.frame.width > app.frame.height {
            XCUIDevice.shared.orientation = .portrait
        }
        XCTAssertLessThan(app.frame.width, app.frame.height)
    }

    private func button(_ contains: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS[c] %@", contains)).firstMatch
    }

    private func ready(_ el: XCUIElement, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(el.waitForExistence(timeout: 7), app.debugDescription, file: file, line: line)
    }

    private func hittable(_ el: XCUIElement, file: StaticString = #filePath, line: UInt = #line) {
        ready(el, file: file, line: line)
        XCTAssertTrue(el.wait(for: \.isHittable, toEqual: true, timeout: 7),
                      app.debugDescription, file: file, line: line)
    }

    private func tap(_ el: XCUIElement, file: StaticString = #filePath, line: UInt = #line) {
        ready(el, file: file, line: line)
        el.tap()
    }

    private func dismissConfirmation() {
        // A native confirmation can be an action sheet or an anchored
        // popover. Its dimmed background is the cancel control on iPhone.
        let outside = app.otherElements["PopoverDismissRegion"]
        if outside.exists {
            outside.coordinate(withNormalizedOffset: CGVector(dx: 0.94, dy: 0.16)).tap()
            XCTAssertTrue(outside.waitForNonExistence(timeout: 7))
        } else {
            tap(app.buttons["Cancel"])
        }
    }

    private func shot(_ name: String, dark: Bool? = nil) {
        guard app.state == .runningForeground else {
            XCTFail("Missing test app")
            return
        }
        // Capture the actual presented screen. App-window captures omit
        // native popovers and can keep portrait crop bounds after rotation.
        let screenshot = XCUIScreen.main.screenshot()
        let item = XCTAttachment(screenshot: screenshot)
        item.name = name
        item.lifetime = .keepAlways
        add(item)
        if let dark { checkAppearance(screenshot, dark: dark) }
    }

    // Sample only screens dominated by a plain list or grouped form.
    // Read what was rendered, independently of the fixture's launch arguments.
    private func checkAppearance(_ screenshot: XCUIScreenshot, dark: Bool) {
        guard let image = screenshot.image.cgImage,
              let grid = CGContext(data: nil, width: 16, height: 16, bitsPerComponent: 8, bytesPerRow: 16,
                                   space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue),
              let data = grid.data else {
            XCTFail("Unable to read the screen appearance")
            return
        }
        grid.draw(image, in: CGRect(x: 0, y: 0, width: 16, height: 16))
        withExtendedLifetime(grid) {
            let samples = UnsafeBufferPointer(start: data.assumingMemoryBound(to: UInt8.self), count: 256)
            let dim = samples.filter { $0 < 128 }.count
            XCTAssertEqual(dim > samples.count / 2, dark, "Screen has \(dim) dark samples out of \(samples.count)")
        }
    }

    private func drag(_ item: XCUIElement, _ x: CGFloat, _ y: CGFloat = 0) {
        let start = item.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let end = start.withOffset(CGVector(dx: x, dy: y))
        start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
    }
    private func tab(_ label: String) { tap(app.tabBars.buttons[label]) }
    func testSignIn() {
        launch("-Login")
        ready(app.textFields.firstMatch)
        shot("login", dark: false)
        tap(app.segmentedControls.buttons["API Key"])
        ready(app.secureTextFields.firstMatch)
        XCTAssertEqual(app.textFields.count, 1)
        shot("key")
        tap(app.segmentedControls.buttons["Password"])
        XCTAssertEqual(app.textFields.count, 2)
        tap(button("Diagnostics"))
        ready(app.navigationBars["Diagnostics"])
        shot("diagnostics")
    }

    func testAPIKeySignInAndSignOut() {
        launch("-Login", "-Dark")
        tap(app.segmentedControls.buttons["API Key"])
        let server = app.textFields.firstMatch
        tap(server)
        server.typeText("https://music.invalid")
        let secret = app.secureTextFields.firstMatch
        tap(secret)
        secret.typeText("fixture\n")
        ready(app.navigationBars["Library"])
        tab("Settings")
        shot("settings-dark", dark: true)
        tap(button("Sign Out of Navidrome"))
        tap(app.buttons["Sign Out"])
        ready(app.segmentedControls.buttons["Password"])
        XCTAssertEqual(app.textFields.count, 2)
        XCTAssertFalse(app.tabBars.firstMatch.exists)
    }

    func testSettings() {
        launch("-NoLidarr")
        tab("Settings")
        shot("settings", dark: false)
        tap(button("Lidarr"))
        ready(app.navigationBars["Lidarr"])
        shot("lidarr")
        tab("Library")
        ready(app.navigationBars["Library"])
        tab("Settings")
        ready(app.navigationBars["Lidarr"])
        let server = app.textFields["Lidarr server address"]
        tap(server)
        server.typeText("https://lidarr.invalid")
        let secret = app.secureTextFields.firstMatch
        tap(secret)
        secret.typeText("fixture\n")
        ready(button("Disconnect Lidarr"))
        shot("lidarr-connected")
    }
    func testArtistAndRequest() {
        launch()
        tab("Discover")
        shot("discover")
        tap(button("Find more albums by Kites"))
        ready(button("Request Glass Hours"))
        shot("results")
        tap(button("Request Glass Hours"))
        ready(button("Send to Lidarr"))
        shot("confirm")
        dismissConfirmation()
        XCTAssertFalse(button("Send to Lidarr").exists)
        tab("Requests")
        shot("requests")
    }
    func testAlbumAndReturn() {
        launch()
        ready(button("Glass Hours"))
        shot("library")
        tap(button("Glass Hours"))
        ready(button("Play album"))
        shot("album")
        tab("Settings")
        tab("Library")
        ready(button("Play album"))
        tap(app.buttons["Kites"])
        ready(button("Request Glass Hours"))
        tab("Library")
        ready(button("Play album"))
        app.swipeRight()
    }
    func testPlaylistAndMenu() {
        launch()
        tab("Playlists")
        ready(button("Evening Rotation"))
        shot("playlists")
        tap(button("Evening Rotation"))
        let play = button("Play playlist")
        ready(play)
        XCTAssertEqual(play.frame.midX, app.frame.midX, accuracy: 3)
        shot("playlist")
        let more = button("Actions for song 1")
        if !more.exists { app.swipeUp() }
        tap(more)
        let remove = button("Remove")
        hittable(remove)
        shot("menu")
        remove.tap()
        ready(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "stays in your library")).firstMatch)
        shot("removal")
        dismissConfirmation()
        ready(more)
        tab("Library")
        tab("Playlists")
        ready(button("Play playlist"))
    }
    func testCreate() {
        launch()
        tab("Playlists")
        tap(button("New Playlist"))
        ready(app.textFields.firstMatch)
        shot("new")
        app.textFields.firstMatch.tap()
        app.textFields.firstMatch.typeText("A New Mix")
        tap(button("Create"))
        ready(button("A New Mix"))
    }
    func testPlayerAndQueue() {
        launch()
        tap(button("Signal"))
        ready(button("Playback speed"))
        shot("player")
        tap(button("Playback speed"))
        ready(button("Half Time"))
        shot("speed")
        tap(button("Half Time"))
        tap(app.navigationBars.buttons["Done"])
        tap(button("Queue"))
        ready(app.navigationBars["Queue"])
        shot("queue")
    }
    func testTitleSwipes() {
        launch()
        let title = button("Signal")
        ready(title)
        drag(title, -75)
        ready(button("Pacific"))
        drag(button("Pacific"), 75)
        ready(button("Signal"))
        XCTAssertTrue(app.buttons["Pause"].exists)
    }
    func testControlSwipes() {
        launch()
        let pause = app.buttons["Pause"]
        ready(pause)
        drag(pause, -76)
        ready(button("Pacific"))
        XCTAssertTrue(pause.exists)
        drag(pause, 50)
        ready(button("Signal"))
        drag(app.buttons["Next"], -74)
        ready(button("Pacific"))
    }
    func testOffAxisAndShortSwipes() {
        launch()
        let title = button("Signal")
        ready(title)
        drag(title, -16)
        drag(title, 0, -79)
        drag(title, -55, -77)
        drag(app.buttons["Pause"], -17)
        XCTAssertTrue(title.exists)
        XCTAssertTrue(app.buttons["Pause"].exists)
        XCTAssertFalse(app.navigationBars["Now Playing"].exists)
    }
    func testTaps() {
        launch()
        let title = button("Signal")
        for x in [0.5, 0.09] {
            ready(title)
            title.coordinate(withNormalizedOffset: CGVector(dx: x, dy: 0.5)).tap()
            tap(button("Close Player"))
        }
        tap(app.buttons["Pause"])
        tap(app.buttons["Play"])
        tap(app.buttons["Next"])
        ready(button("Pacific"))
    }

    func testMiniPlayerAfterScrolling() {
        launch()
        ready(button("Glass Hours"))
        app.swipeUp()
        hittable(app.buttons["Next"])
        shot("library-scrolled")
        tap(app.buttons["Next"])
        hittable(button("Pacific"))
        tap(button("Pacific"))
        ready(app.navigationBars["Now Playing"])
    }

    func testLargeText() {
        launch("-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL")
        ready(button("Signal"))
        shot("library-large")
        tab("Playlists")
        ready(button("Evening Rotation"))
        for el in [button("Signal"), app.buttons["Pause"], app.buttons["Next"]] {
            ready(el)
            XCTAssertTrue(el.isHittable)
            XCTAssertGreaterThanOrEqual(el.frame.height, 44)
            XCTAssertGreaterThanOrEqual(el.frame.width, 44)
        }
        tap(button("Evening Rotation"))
        ready(button("Play playlist"))
        shot("playlist-large")
    }
    func testStoppedPlayerPreservesDetail() {
        launch("-Stopped")
        tap(button("Glass Hours"))
        let play = button("Play album")
        ready(play)
        XCTAssertFalse(app.buttons["Pause"].exists)
        tap(play)
        ready(app.buttons["Pause"])
        XCTAssertTrue(play.exists)
        shot("album-started")
    }
    func testSearchSongsAndAdd() {
        launch()
        let search = app.searchFields.firstMatch
        tap(search)
        search.typeText("Kites\n")
        tap(
            app.segmentedControls.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Songs")).firstMatch
        )
        shot("songs")
        tap(button("Actions for"))
        tap(button("Add to Playlist"))
        ready(app.navigationBars["Add to Playlist"])
        shot("add")
        tap(button("New Playlist"))
        ready(app.navigationBars["New Playlist"])
    }
    func testLateQueueAndSeek() {
        launch("-LateTrack", "-Dark")
        tap(button("Track 25"))
        let slider = app.sliders["Playback position"]
        ready(slider)
        XCTAssertTrue(slider.isEnabled)
        slider.adjust(toNormalizedSliderPosition: 0.72)
        XCTAssertEqual(slider.normalizedSliderPosition, 0.72, accuracy: 0.1)
        tap(button("Queue"))
        ready(app.navigationBars["Queue"])
        let current = app.cells.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Track 25")).firstMatch
        shot("queue-late", dark: true)
        hittable(current)
        let next = app.cells.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Track 26")).firstMatch
        hittable(next)
        next.tap()
        XCTAssertTrue(next.wait(for: \.isSelected, toEqual: true, timeout: 7))
    }
    func testLandscape() {
        launch("-Dark")
        tap(button("Signal"))
        ready(button("Playback speed"))
        addTeardownBlock {
            await MainActor.run { XCUIDevice.shared.orientation = .portrait }
        }
        XCUIDevice.shared.orientation = .landscapeLeft
        ready(app.navigationBars["Now Playing"])
        shot("landscape-screen")
        XCTAssertGreaterThan(app.frame.width, app.frame.height)
        let transport = app.buttons["nowPlaying.playPause"]
        hittable(transport)
        XCTAssertTrue(app.frame.contains(transport.frame))
        XCTAssertEqual(transport.label, "Pause")
        transport.tap()
        XCTAssertTrue(transport.wait(for: \.label, toEqual: "Play", timeout: 7))
    }
    func testOfflineSetupReturnsToDiscover() {
        launch("-NoLidarr", "-Dark")
        tab("Discover")
        tap(button("Set Up Lidarr"))
        ready(app.navigationBars["Lidarr"])
        shot("lidarr-dark", dark: true)
        app.navigationBars.buttons.firstMatch.tap()
        ready(app.navigationBars["Discover"])
        tab("Requests")
        shot("requests-offline")
    }
    func testSavedConnection() {
        launch("-Saved", "-Login", "-Dark")
        ready(button("Retry Saved Sign-In"))
        shot("saved", dark: true)
        tap(button("Dismiss"))
        tap(button("Sign Out of Navidrome"))
        hittable(app.buttons["Sign Out"])
        shot("signout")
        dismissConfirmation()
        ready(button("Retry Saved Sign-In"))
    }
    func testEmptyPlaylists() {
        launch("-Empty", "-Dark")
        tab("Playlists")
        ready(button("New Playlist"))
        shot("empty-playlists", dark: true)
        tap(button("New Playlist"))
        ready(app.textFields.firstMatch)
    }
}
