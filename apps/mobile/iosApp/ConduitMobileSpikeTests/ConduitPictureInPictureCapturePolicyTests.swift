import Metal
import XCTest
@testable import conduit

final class ConduitPictureInPictureCapturePolicyTests: XCTestCase {
    func testCaptureIsDisarmedDuringOrdinaryInlinePlayback() {
        XCTAssertFalse(
            ConduitPictureInPictureCapturePolicy.isArmed(
                isPriming: false,
                isActive: false,
                burstFramesRemaining: 0
            )
        )
    }

    func testCaptureIsArmedWhilePrimingPiP() {
        XCTAssertTrue(
            ConduitPictureInPictureCapturePolicy.isArmed(
                isPriming: true,
                isActive: false,
                burstFramesRemaining: 0
            )
        )
    }

    func testCaptureIsArmedWhilePiPIsActive() {
        XCTAssertTrue(
            ConduitPictureInPictureCapturePolicy.isArmed(
                isPriming: false,
                isActive: true,
                burstFramesRemaining: 0
            )
        )
    }

    func testCaptureIsArmedForARequestedRefreshBurst() {
        XCTAssertTrue(
            ConduitPictureInPictureCapturePolicy.isArmed(
                isPriming: false,
                isActive: false,
                burstFramesRemaining: 1
            )
        )
    }

    func testTenBitFramesAreConvertedOnlyWhereTheyAreMisread() {
        XCTAssertEqual(
            ConduitPictureInPictureCapturePolicy.capturedFormat(for: .bgr10a2Unorm, misreadsTenBit: true),
            .bgra8Unorm
        )
        XCTAssertEqual(
            ConduitPictureInPictureCapturePolicy.capturedFormat(for: .bgr10a2Unorm, misreadsTenBit: false),
            .bgr10a2Unorm
        )
        XCTAssertEqual(
            ConduitPictureInPictureCapturePolicy.capturedFormat(for: .bgra8Unorm, misreadsTenBit: true),
            .bgra8Unorm
        )
    }
}
