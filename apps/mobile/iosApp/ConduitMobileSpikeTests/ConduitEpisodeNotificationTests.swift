import ComposeApp
import UserNotifications
import XCTest

/// Schedules through the real notification center of the simulator.
final class ConduitEpisodeNotificationTests: XCTestCase {
    private let center = UNUserNotificationCenter.current()

    override func setUp() async throws {
        // Provisional permission is granted without asking.
        let granted = try await center.requestAuthorization(options: [.alert, .provisional])
        XCTAssertTrue(granted)
    }

    override func tearDown() {
        IosEpisodeNotifications.shared.clear()
    }

    func testAppReceivesTaps() {
        XCTAssertNotNil(center.delegate)
    }

    func testSchedulingAgainReplacesAndClearingRemoves() async throws {
        IosEpisodeNotifications.shared.schedule(notifications: [notification("a", inDays: 1), notification("b", inDays: 2)])
        try await waitForPending(["a", "b"])

        IosEpisodeNotifications.shared.schedule(notifications: [notification("b", inDays: 3), notification("c", inDays: 4)])
        try await waitForPending(["b", "c"])

        let requests = await center.pendingNotificationRequests()
        let moved = try XCTUnwrap(requests.first { $0.identifier == "b" }?.trigger as? UNCalendarNotificationTrigger)
        let fires = try XCTUnwrap(moved.nextTriggerDate())
        XCTAssertEqual(fires.timeIntervalSinceNow, 3 * 86_400, accuracy: 3_700)

        IosEpisodeNotifications.shared.clear()
        try await waitForPending([])
    }

    func testSchedulesAsManyAsIosKeeps() async throws {
        let ids = (1...70).map { "n\($0)" }
        IosEpisodeNotifications.shared.schedule(notifications: ids.enumerated().map { notification($1, inDays: $0 + 1) })
        try await waitForPending(Set(ids.prefix(64)))
    }

    private func notification(_ id: String, inDays days: Int) -> EpisodeNotification {
        let date = Date().addingTimeInterval(TimeInterval(days * 86_400))
        let clock = date.timeIntervalSince1970 + TimeInterval(TimeZone.current.secondsFromGMT(for: date))
        return EpisodeNotification(
            id: id, at: Int64(clock * 1_000), title: "New episode of Show", text: "S1E1",
            tap: EpisodeNotificationTap(profileId: "p", mediaType: "series", mediaId: "tt1", videoId: "tt1:1:1")
        )
    }

    private func waitForPending(_ expected: Set<String>) async throws {
        var pending: Set<String> = []
        for _ in 0..<50 {
            pending = Set(await center.pendingNotificationRequests().map(\.identifier))
            if pending == expected { return }
            try await Task.sleep(nanoseconds: 100_000_000)
        }
        XCTAssertEqual(pending, expected)
    }
}
