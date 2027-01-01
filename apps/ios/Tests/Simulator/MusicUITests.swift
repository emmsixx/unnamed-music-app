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

    // Sample an empty, unfocused server field. Keep the native rendering
    // (including any system dimming), but leave out the row separators.
    private func checkPrompt(_ field: XCUIElement, file: StaticString = #filePath, line: UInt = #line) {
        hittable(field, file: file, line: line)
        let shot = field.screenshot().image
        let bounds = CGRect(origin: .zero, size: shot.size).insetBy(dx: 3, dy: 3)
            .applying(CGAffineTransform(scaleX: shot.scale, y: shot.scale))
        guard let image = shot.cgImage?.cropping(to: bounds),
              let rgb = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(data: nil, width: image.width, height: image.height,
                                      bitsPerComponent: 8, bytesPerRow: 4 * image.width, space: rgb,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
              let data = context.data else {
            XCTFail("Missing prompt pixels", file: file, line: line)
            return
        }
        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        let linear = (0...255).map { value -> Double in
            let v = Double(value) / 255
            return v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4)
        }
        let luminance = withExtendedLifetime(context) {
            let pixel = data.assumingMemoryBound(to: UInt8.self)
            return stride(from: 0, to: 4 * image.width * image.height, by: 4).map { i -> Double in
                let r = linear[Int(pixel[i])]
                let g = linear[Int(pixel[i + 1])]
                let b = linear[Int(pixel[i + 2])]
                return 0.2126 * r + 0.7152 * g + 0.0722 * b
            }.sorted()
        }
        // A few stray pixels shouldn't decide whether a prompt passes.
        let trim = luminance.count / 500
        let ratio = (luminance[luminance.count - 1 - trim] + 0.05) / (luminance[trim] + 0.05)
        XCTAssertGreaterThanOrEqual(ratio, 4.5, "Low contrast in \(field.label)", file: file, line: line)
    }

    private func drag(_ item: XCUIElement, _ x: CGFloat, _ y: CGFloat = 0) {
        let start = item.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let end = start.withOffset(CGVector(dx: x, dy: y))
        start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
    }
    private func tab(_ label: String) { tap(app.tabBars.buttons[label]) }

    func testRestoring() {
        launch("-Restoring")
        ready(app.descendants(matching: .any)["login.restoring"])
        XCTAssertEqual(app.textFields.count, 0)
        hittable(button("Diagnostics"))
        shot("restoring")
        hittable(button("Retry Saved Sign-In"))
        XCTAssertTrue(app.textFields["Server address"].exists)
        XCTAssertTrue(app.segmentedControls.buttons["API Key"].exists)
        shot("restore-failed")
    }

    func testSignIn() {
        launch("-Login")
        checkPrompt(app.textFields["Server address"])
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
        shot("login-url-dark")
        let secret = app.secureTextFields.firstMatch
        tap(secret)
        secret.typeText("fixture\n")
        ready(app.navigationBars["Library"])
        tab("Settings")
        shot("settings-dark", dark: true)
        // The form only creates its last rows near the viewport.
        app.swipeUp()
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
        checkPrompt(app.textFields["Lidarr server address"])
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

    func testSettingsChoices() {
        launch("-Stopped")
        tab("Settings")
        // The menu buttons carry both their label and their current value.
        func menu(_ name: String) -> XCUIElement {
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", name)).firstMatch
        }
        tap(menu("Streaming Quality"))
        tap(app.buttons["192 kbps"])
        ready(menu("Streaming Quality, 192 kbps"))
        tap(menu("Volume Leveling, Off"))
        tap(app.buttons["Album"])
        ready(menu("Volume Leveling, Album"))
        let plays = app.switches["Count Plays on Navidrome"]
        XCTAssertEqual(plays.value as? String, "0")
        plays.switches.firstMatch.tap()
        XCTAssertEqual(plays.value as? String, "1")
        tap(menu("Light or Dark"))
        tap(app.buttons["Dark"])
        ready(menu("Light or Dark, Dark"))
        shot("settings-choices-dark", dark: true)
        tap(menu("Light or Dark"))
        tap(app.buttons["System"])
        ready(menu("Light or Dark, System"))
        shot("settings-choices-system", dark: false)
        tap(menu("Navidrome"))
        ready(app.navigationBars["Navidrome"])
        XCTAssertTrue(app.staticTexts["Address, https://music.example.com"].exists)
        XCTAssertTrue(app.staticTexts["Username, Sam"].exists)
        shot("navidrome")
        tap(app.navigationBars.buttons.firstMatch)
        tap(menu("Saved Covers"))
        ready(button("Clear Saved Covers"))
        tap(button("512 MB"))
        XCTAssertTrue(button("512 MB").isSelected)
        shot("covers")
        tap(button("Clear Saved Covers"))
        XCTAssertFalse(button("Clear Saved Covers").isEnabled)
    }

    func testArtistAndRequest() {
        launch()
        tab("Discover")
        let note = app.staticTexts["discover.searchPrivacy"]
        let artist = button("Find more albums by Kites")
        ready(note)
        hittable(artist)
        XCTAssertTrue(note.label.contains("MusicBrainz") && note.label.contains("Lidarr"))
        XCTAssertLessThanOrEqual(note.frame.maxY, artist.frame.minY)
        shot("discover")
        artist.tap()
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
        let edge = app.coordinate(withNormalizedOffset: CGVector(dx: 0.003, dy: 0.38))
        let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0.38))
        edge.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
        hittable(button("Glass Hours"))
    }

    func testCollectionReturn() {
        launch("-Dark")
        tab("Playlists")
        tap(button("Evening Rotation"))
        hittable(button("Play playlist"))
        shot("playlist-dark")
        tap(app.navigationBars.buttons.firstMatch)
        hittable(button("Evening Rotation"))
        tab("Discover")
        tap(button("Find more albums by Kites"))
        tap(button("Open Northbound"))
        hittable(button("Play album"))
        tap(app.buttons["Past Midnight"])
        hittable(button("Request Glass Hours"))
        shot("discover-return")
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

    func testCachedPlaylistWhileRefreshing() {
        launch("-HoldPlaylists")
        tab("Playlists")
        ready(app.descendants(matching: .any)["playlist.progress"])
        let entry = button("Evening Rotation")
        hittable(entry)
        XCTAssertTrue(entry.isEnabled)
        XCTAssertTrue(app.descendants(matching: .any)["playlist.progress"].exists)
        entry.tap()
        hittable(button("Play playlist"))
    }

    func testPlaylistChooserRefresh() {
        launch("-SlowPlaylists")
        tap(button("Glass Hours"))
        tap(button("Actions for"))
        tap(button("Add to Playlist"))
        let entry = button("Evening Rotation")
        ready(entry)
        XCTAssertFalse(entry.isEnabled)
        let frame = entry.frame
        shot("picker-refreshing")
        XCTAssertTrue(entry.wait(for: \.isEnabled, toEqual: true, timeout: 7))
        XCTAssertEqual(entry.frame.midY, frame.midY, accuracy: 1)
        XCTAssertFalse(button("Field Tapes").isEnabled)
        shot("picker-refreshed")
        // Tap the original location close to the bottom of the row, where
        // an extra status row used to leave the neighbouring playlist.
        app.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: frame.midX, dy: frame.maxY - 12)).tap()
        hittable(button("Play album"))
        tab("Playlists")
        ready(entry)
        XCTAssertTrue(entry.label.contains("31 songs"), entry.label)
    }

    func testScrolledPlaylistError() {
        launch("-RemovalFails")
        tab("Playlists")
        tap(button("Evening Rotation"))
        hittable(button("Play playlist"))
        app.swipeUp()
        app.swipeUp()
        let actions = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Actions for song"))
        guard let more = actions.allElementsBoundByIndex.first(where: {
            $0.isHittable && $0.frame.midY > 150 && $0.frame.midY < app.frame.midY
        }) else { return XCTFail("No visible song actions") }
        more.tap()
        tap(button("Remove song"))
        tap(button("Confirm removal"))
        let error = app.staticTexts["playlist.error"]
        hittable(error)
        hittable(app.buttons["Refresh"])
        XCTAssertFalse(button("Play playlist").isHittable)
        shot("playlist-error-scrolled")
        tap(app.buttons["Refresh"])
        XCTAssertTrue(error.waitForNonExistence(timeout: 7))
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

    func testFavoriteSong() {
        launch("-FavoriteUnavailable")
        tap(button("Signal"))
        let heart = app.buttons["nowPlaying.favorite"]
        hittable(heart)
        XCTAssertEqual(heart.label, "Refresh favorite status")
        XCTAssertGreaterThanOrEqual(heart.frame.width, 44)
        XCTAssertGreaterThanOrEqual(heart.frame.height, 44)
        shot("favorite-unavailable")
        heart.tap()
        XCTAssertTrue(heart.wait(for: \.label, toEqual: "Remove from favorites", timeout: 7))
        XCTAssertTrue(heart.isSelected)
        shot("favorite-on")
        heart.tap()
        XCTAssertTrue(heart.wait(for: \.label, toEqual: "Add to favorites", timeout: 7))
        XCTAssertFalse(heart.isSelected)
        shot("favorite-off")
        heart.tap()
        XCTAssertTrue(heart.wait(for: \.isSelected, toEqual: true, timeout: 7))
        tap(app.buttons["nowPlaying.next"])
        XCTAssertTrue(heart.wait(for: \.label, toEqual: "Add to favorites", timeout: 7))
        XCTAssertEqual(app.buttons["nowPlaying.playPause"].label, "Pause")
    }

    func testSleepTimer() {
        launch()
        tap(button("Signal"))
        let timer = button("Sleep Timer")
        func says(_ value: String, line: UInt = #line) {
            let match = NSPredicate(format: "value BEGINSWITH %@", value)
            let wait = XCTNSPredicateExpectation(predicate: match, object: timer)
            XCTAssertEqual(XCTWaiter.wait(for: [wait], timeout: 7), .completed, line: line)
        }
        ready(timer)
        says("Off")
        tap(timer)
        ready(app.buttons["15 Minutes"])
        shot("sleep-off")
        tap(app.buttons["15 Minutes"])
        says("Pauses at")
        tap(timer)
        ready(app.buttons["Turn Off"])
        shot("sleep-on")
        tap(app.buttons["End of Album"])
        says("Pauses after this album")
        tap(timer)
        tap(app.buttons["Turn Off"])
        says("Off")
        shot("sleep-player")
    }

    func testReplacingAnEditedQueue() {
        launch("-EditedQueue")
        ready(button("Signal"))
        tap(button("Glass Hours"))
        let question = app.alerts["Replace Your Queue?"]
        // Far below the visible rows, so only the mini-player can show it.
        let started = button("Track 29")
        for answer in ["Cancel", "Replace"] {
            tap(button("Play album"))
            ready(question)
            if answer == "Cancel" { shot("replace-queue") }
            question.buttons[answer].tap()
            XCTAssertTrue(question.waitForNonExistence(timeout: 7))
            XCTAssertEqual(started.waitForExistence(timeout: 2), answer == "Replace")
        }
        tab("Settings")
        let ask = app.switches["Ask Before Replacing Queue"]
        ready(ask)
        XCTAssertEqual(ask.value as? String, "1")
        ask.switches.firstMatch.tap()
        XCTAssertEqual(ask.value as? String, "0")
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

    func testQueueBoundary() {
        launch("-LastTrack")
        let title = button("Track 30")
        hittable(title)
        XCTAssertFalse(app.buttons["Next"].isEnabled)
        drag(title, -65)
        hittable(title)
        shot("mini-last-track")
        tap(app.buttons["Pause"])
        hittable(app.buttons["Play"])
        XCTAssertFalse(app.buttons["Next"].isEnabled)
        tap(app.buttons["Play"])
        hittable(app.buttons["Pause"])
        title.tap()
        let next = app.buttons["nowPlaying.next"]
        ready(next)
        XCTAssertFalse(next.isEnabled)
        shot("player-last-track")
        let playPause = app.buttons["nowPlaying.playPause"]
        tap(playPause)
        XCTAssertTrue(playPause.wait(for: \.label, toEqual: "Play", timeout: 7))
        XCTAssertFalse(next.isEnabled)
        tap(playPause)
        XCTAssertTrue(playPause.wait(for: \.label, toEqual: "Pause", timeout: 7))
        tap(button("Close Player"))
        drag(title, 75)
        hittable(button("Track 29"))
        XCTAssertTrue(app.buttons["Next"].isEnabled)
        tap(app.buttons["Next"])
        hittable(title)
        XCTAssertFalse(app.buttons["Next"].isEnabled)
    }

    func testPlayerHeadingSizes() {
        launch("-WrappedHeading", "-LongArtist")
        tap(button("Take the long way"))
        let song = app.descendants(matching: .any)["nowPlaying.song"]
        let next = app.buttons["nowPlaying.next"]
        let seek = app.sliders["Playback position"]
        let speed = button("Playback speed")
        hittable(next)
        ready(song)
        XCTAssertTrue(song.label.contains("city lights disappear"), song.label)
        XCTAssertTrue(song.label.contains("Orchestra"), song.label)
        hittable(seek)
        hittable(speed)
        let controls = [next, seek, speed]
        let original = controls.map { $0.frame.midY }
        shot("player-wrapped-heading")
        next.tap()
        ready(song)
        XCTAssertTrue(song.label.contains("Pacific"), song.label)
        for (element, expected) in zip(controls, original) {
            XCTAssertEqual(element.frame.midY, expected, accuracy: 1, element.label)
        }
        shot("player-single-heading")
    }

    func testFastSwipes() {
        launch("-Dark")
        let first = button("Signal")
        hittable(first)
        let label = first.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0.65))
        label.press(forDuration: 0.02, thenDragTo: label.withOffset(CGVector(dx: -88, dy: 0)),
                    withVelocity: .fast, thenHoldForDuration: 0)
        let second = button("Pacific")
        hittable(second)
        let art = second.coordinate(withNormalizedOffset: CGVector(dx: 0.12, dy: 0.5))
        art.press(forDuration: 0.02, thenDragTo: art.withOffset(CGVector(dx: 88, dy: 0)),
                  withVelocity: .fast, thenHoldForDuration: 0)
        hittable(first)
        XCTAssertFalse(app.navigationBars["Now Playing"].exists)
        XCTAssertTrue(app.buttons["Pause"].isHittable)
    }

    func testShortCaptionSwipe() {
        launch("-ShortCaption", "-Dark")
        let first = app.buttons["I, X"]
        let second = button("Pacific")
        hittable(first)
        let frame = first.frame
        shot("mini-player-short-caption")
        // The held drag and the first frame of the return must retain the
        // two single letters, even though the rate occupies more space.
        drag(first, -96)
        hittable(second)
        drag(second, 96)
        hittable(first)
        XCTAssertEqual(first.frame, frame)
        XCTAssertTrue(app.buttons["Pause"].isHittable)
        XCTAssertFalse(app.navigationBars["Now Playing"].exists)
    }

    func testBufferingNotice() {
        launch("-SlowStream")
        tap(button("Signal"))
        let next = app.buttons["nowPlaying.next"]
        tap(next)
        let notice = app.staticTexts["Buffering…"]
        ready(notice)
        let song = app.descendants(matching: .any)["nowPlaying.song"]
        XCTAssertTrue(song.label.contains("Pacific"), song.label)
        XCTAssertTrue(song.label.contains("Early Shift"), song.label)
        shot("player-buffering")
        XCTAssertTrue(notice.waitForNonExistence(timeout: 7))
        XCTAssertTrue(next.isHittable)
    }

    func testPlayerTransitionAndReturn() {
        launch("-LongTitle", "-Dark")
        let title = button("Take the long way")
        let pause = app.buttons["Pause"]
        let next = app.buttons["Next"]
        hittable(title)
        for control in [title, pause, next] {
            hittable(control)
            XCTAssertGreaterThanOrEqual(control.frame.width, 44)
            XCTAssertGreaterThanOrEqual(control.frame.height, 44)
        }
        XCTAssertEqual(pause.frame.midY, title.frame.midY, accuracy: 1)
        XCTAssertEqual(next.frame.midX - pause.frame.midX, 44, accuracy: 1)
        XCTAssertFalse(title.frame.intersects(pause.frame))
        shot("mini-player-dark")

        // No previous occurrence. The caption should settle without
        // opening the player or hiding its title.
        drag(title, 70)
        hittable(title)
        XCTAssertFalse(app.navigationBars["Now Playing"].exists)
        shot("mini-player-boundary")
        title.tap()
        let bar = app.navigationBars["Now Playing"]
        hittable(bar)
        // XCTest can retain the zoom source in its tree behind the sheet.
        // Only the sheet's transport should accept input.
        let matches = app.buttons.matching(NSPredicate(format: "label == %@", "Next")).allElementsBoundByIndex
        let active = matches.filter(\.isHittable)
        XCTAssertEqual(active.map(\.identifier), ["nowPlaying.next"], app.debugDescription)
        shot("player-open-dark")
        let sheetNext = app.buttons["nowPlaying.next"]
        let transportY = sheetNext.frame.midY
        tap(sheetNext)
        let song = app.descendants(matching: .any)["nowPlaying.song"]
        ready(song)
        XCTAssertTrue(song.label.contains("Pacific"), song.label)
        XCTAssertEqual(sheetNext.frame.midY, transportY, accuracy: 1)
        shot("player-short-title")
        // Pull the sheet through most of the screen, starting on the art.
        // A swipe confined to the short navigation bar can snap back.
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.27))
        let finish = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.94))
        start.press(forDuration: 0.08, thenDragTo: finish, withVelocity: .fast, thenHoldForDuration: 0.05)
        XCTAssertTrue(bar.waitForNonExistence(timeout: 7))
        hittable(button("Pacific"))
        shot("mini-player-return")

        let cover = button("Pacific").coordinate(withNormalizedOffset: CGVector(dx: 0.12, dy: 0.5))
        cover.press(forDuration: 0.05, thenDragTo: cover.withOffset(CGVector(dx: 80, dy: 0)),
                    withVelocity: .slow, thenHoldForDuration: 0.25)
        hittable(title)
        drag(title, -75)
        hittable(button("Pacific"))
        XCTAssertTrue(pause.isHittable)
        shot("mini-player-swiped")
    }

    func testMiniPlayerRateAndMissingArtwork() {
        launch("-LongTitle", "-LongArtist")
        let title = button("Take the long way")
        let next = app.buttons["Next"]
        hittable(title)
        hittable(next)
        let originalWidth = title.frame.width
        let nextCenter = next.frame.midX
        let customRate = title.value as? String
        XCTAssertTrue(title.label.contains("Orchestra"))
        XCTAssertNotNil(customRate)
        shot("mini-player-long-artist")

        // Returning at normal speed should give the artist more room
        // without moving the title or either playback button.
        title.tap()
        tap(button("Playback speed"))
        let normal = button("Normal speed")
        tap(normal)
        XCTAssertTrue(normal.wait(for: \.isSelected, toEqual: true, timeout: 7))
        tap(app.navigationBars.buttons["Done"])
        tap(button("Close Player"))
        hittable(title)
        XCTAssertNotNil(title.value as? String)
        XCTAssertNotEqual(title.value as? String, customRate)
        XCTAssertEqual(title.frame.width, originalWidth, accuracy: 1)
        XCTAssertEqual(next.frame.midX, nextCenter, accuracy: 1)
        shot("mini-player-normal-speed")

        // A missing cover between two real ones must never preserve
        // the previous album, shift the caption or disable the controls.
        for name in ["Pacific", "Late Train", "On the other side", "Nights", "Radio"] {
            tap(next)
            let song = button(name)
            hittable(song)
            XCTAssertEqual(song.frame.width, originalWidth, accuracy: 1)
            XCTAssertEqual(next.frame.midX, nextCenter, accuracy: 1)
            if name == "Nights" { shot("mini-player-no-cover") }
        }
        shot("mini-player-cover-restored")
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
        let note = app.staticTexts["discover.searchPrivacy"]
        ready(note)
        XCTAssertTrue(note.label.contains("MusicBrainz"))
        XCTAssertFalse(note.label.contains("Lidarr"))
        tap(button("Set Up Lidarr"))
        ready(app.navigationBars["Lidarr"])
        checkPrompt(app.textFields["Lidarr server address"])
        shot("lidarr-dark", dark: true)
        app.navigationBars.buttons.firstMatch.tap()
        ready(app.navigationBars["Discover"])
        tab("Requests")
        shot("requests-offline")
    }
    func testSavedConnection() {
        launch("-Saved", "-Login", "-Dark")
        hittable(button("Retry Saved Sign-In"))
        hittable(button("Sign Out of Navidrome"))
        hittable(button("Diagnostics"))
        let connect = app.buttons["Connect"]
        ready(connect)
        XCTAssertFalse(connect.isEnabled)
        XCTAssertGreaterThanOrEqual(connect.frame.height, 44)
        XCTAssertTrue(app.frame.contains(connect.frame), "Connect is outside the form's initial viewport")
        checkPrompt(app.textFields["Server address"])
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
