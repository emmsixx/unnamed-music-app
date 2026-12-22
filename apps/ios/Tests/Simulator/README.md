# Unnamed Music iPhone checks

This project runs the actual SwiftUI screens with an in-memory music library. It never contacts a server, reads saved credentials or changes real playlists. It requires only Xcode and an iPhone simulator.

1. Finish first-launch setup in the current stable Xcode. In **Settings → Components**, install the current stable iOS Simulator runtime. Skip betas, previews and release candidates.
2. From the unpacked folder open `Tests/Simulator/MusicChecks.xcodeproj`. Choose the **MusicChecks** scheme and an iPhone running that stable runtime.
3. Choose **Product → Test**. Open the report navigator to view the screenshots attached to the test results.

The checks exercise both sign-in methods, sign-out, saved account recovery, Settings, diagnostics, search, discovery, requests, playlists, Now Playing, speed controls, seeking and queue selection. They cover swipes over text and controls, short and diagonal movements, taps, scrolling, tab changes, large text and landscape.

The test app switches only its own windows between dark and light appearances. The tests sample the rendered background of forms and lists to verify the expected appearance. Screenshots stay in the local test report.

The repository's Swift host tests exercise the Rust session, source clock and audio render interface separately. Test Bluetooth, lock-screen controls and Feather signing on an actual iPhone.
