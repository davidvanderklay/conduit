import Metal
import UIKit

/// A small CAMetalLayer adapter for MPVKit's iOS MoltenVK video output.
///
/// MPV can touch the layer from its video-output thread, while UIKit expects
/// EDR configuration on the main thread. Keeping that detail here avoids
/// leaking rendering concerns into the Compose player contract.
///
/// The layer also owns the two PiP capture hooks:
///
/// - Foreground capture registers a presented handler so the blit reads a
///   drawable only after Core Animation has shown it.
/// - Background capture (`capturesWithoutPresentation`) hands the previous
///   drawable to the capture synchronously at acquire time, because Core
///   Animation stops firing presented handlers once the app backgrounds.
final class ConduitMetalLayer: CAMetalLayer {
    private static let failureThresholdBeforeSuspension = 2
    private static let suspendedRetryInterval: CFTimeInterval = 1.0
    private static let suspendedIdleSleep: TimeInterval = 0.03

    private let captureLock = NSLock()
    private let heartbeatLock = NSLock()
    private let resizeLock = NSLock()
    private let colorspaceLock = NSLock()
    private var pendingColorspace: (generation: UInt64, value: CGColorSpace?)?
    private var colorspaceGeneration: UInt64 = 0

    private var drawableHeartbeat: UInt64 = 0
    private var lastDrawableUptime: TimeInterval = 0
    private var liveResize = false

    private var drawableCaptureArmed = false
    private var captureWithoutPresentation = false
    private var presentationID: UInt64 = 0
    private var presentedDrawableID: UInt64 = 0
    private var latestDrawableTexture: (texture: MTLTexture, presentationID: UInt64)?
    private var pendingDrawable: (drawable: CAMetalDrawable, presentationID: UInt64)?

    private var renderingSuspended = false
    private var consecutiveAcquisitionFailures = 0
    private var lastSuspendedProbeTime: CFTimeInterval = 0

    var onDrawablePresented: ((MTLTexture, UInt64) -> Void)? {
        get {
            captureLock.lock()
            defer { captureLock.unlock() }
            return drawablePresentationHandler
        }
        set {
            captureLock.lock()
            drawablePresentationHandler = newValue
            captureLock.unlock()
        }
    }

    var onRenderingSuspensionChanged: ((Bool) -> Void)?

    private var drawablePresentationHandler: ((MTLTexture, UInt64) -> Void)?

    @objc dynamic var isDrawableCaptureArmed: Bool {
        get {
            captureLock.lock()
            defer { captureLock.unlock() }
            return drawableCaptureArmed
        }
        set {
            captureLock.lock()
            drawableCaptureArmed = newValue
            captureLock.unlock()
        }
    }

    /// When true, capture consumes drawables at acquire time instead of
    /// waiting for a presented handler that never fires while backgrounded.
    /// This is read by this class's own nextDrawable override; MPVKit does
    /// not need to know about it.
    @objc dynamic var capturesWithoutPresentation: Bool {
        get {
            captureLock.lock()
            defer { captureLock.unlock() }
            return captureWithoutPresentation
        }
        set {
            captureLock.lock()
            captureWithoutPresentation = newValue
            captureLock.unlock()
        }
    }

    /// MPVKit's MoltenVK bridge checks this selector before rebuilding its
    /// swapchain. Keep it thread-safe because MPV reads it off the main queue.
    @objc dynamic var isNuvioLiveResize: Bool {
        get {
            resizeLock.lock()
            defer { resizeLock.unlock() }
            return liveResize
        }
        set {
            resizeLock.lock()
            liveResize = newValue
            resizeLock.unlock()
        }
    }

    var isSuspended: Bool {
        captureLock.lock()
        defer { captureLock.unlock() }
        return renderingSuspended
    }

    override var drawableSize: CGSize {
        get { super.drawableSize }
        set {
            guard newValue.width > 1, newValue.height > 1 else { return }
            super.drawableSize = newValue
        }
    }

    /// Stops handing drawables to MoltenVK's swapchain loop when acquisition
    /// keeps failing (for example while backgrounded without PiP). While
    /// suspended, nextDrawable sleeps briefly and returns nil, probing the
    /// real swapchain once per second until an acquire succeeds again.
    func setRenderingSuspended(_ suspended: Bool, reason: String) {
        captureLock.lock()
        let changed = renderingSuspended != suspended
        renderingSuspended = suspended
        consecutiveAcquisitionFailures = 0
        lastSuspendedProbeTime = suspended ? CACurrentMediaTime() : 0
        let stale = pendingDrawable
        pendingDrawable = nil
        captureLock.unlock()

        withExtendedLifetime(stale) {}
        if changed {
            #if DEBUG
            print("[Conduit PiP] rendering suspension \(suspended ? "on" : "off") reason=\(reason)")
            #endif
            onRenderingSuspensionChanged?(suspended)
        }
    }

    func releasePendingDrawable() {
        captureLock.lock()
        let stale = pendingDrawable
        pendingDrawable = nil
        captureLock.unlock()
        withExtendedLifetime(stale) {}
    }

    override func nextDrawable() -> CAMetalDrawable? {
        captureLock.lock()
        if renderingSuspended {
            let now = CACurrentMediaTime()
            let shouldProbe = now - lastSuspendedProbeTime >= Self.suspendedRetryInterval
            if shouldProbe { lastSuspendedProbeTime = now }
            let stale = pendingDrawable
            pendingDrawable = nil
            captureLock.unlock()
            withExtendedLifetime(stale) {}
            guard shouldProbe else {
                Thread.sleep(forTimeInterval: Self.suspendedIdleSleep)
                return nil
            }
        } else {
            captureLock.unlock()
        }

        let drawable = super.nextDrawable()
        if drawable != nil {
            heartbeatLock.lock()
            drawableHeartbeat &+= 1
            lastDrawableUptime = ProcessInfo.processInfo.systemUptime
            heartbeatLock.unlock()
        }

        captureLock.lock()
        var didSuspend = false
        if let drawable {
            consecutiveAcquisitionFailures = 0
            presentationID &+= 1
            latestDrawableTexture = (drawable.texture, presentationID)
        } else {
            consecutiveAcquisitionFailures += 1
            if !renderingSuspended,
               captureWithoutPresentation && !drawableCaptureArmed,
               consecutiveAcquisitionFailures >= Self.failureThresholdBeforeSuspension {
                renderingSuspended = true
                lastSuspendedProbeTime = CACurrentMediaTime()
                didSuspend = true
            }
        }

        let suspendedNow = renderingSuspended
        let armed = drawableCaptureArmed
        let handler = drawablePresentationHandler
        let deferred = captureWithoutPresentation && !suspendedNow
        let previous = pendingDrawable
        if let drawable {
            pendingDrawable = deferred ? (drawable, presentationID) : nil
        } else if !deferred {
            pendingDrawable = nil
        }
        let currentPresentationID = presentationID
        captureLock.unlock()

        if didSuspend { onRenderingSuspensionChanged?(true) }

        guard !suspendedNow, let drawable else { return drawable }
        // Playback readiness observes presentation independently of PiP capture.
        // Snapshot the acquisition ID so an old in-flight drawable cannot count
        // as the first frame of a later file.
        let markPresented = { [weak self] in
            guard let self else { return }
            self.captureLock.lock()
            self.presentedDrawableID = max(self.presentedDrawableID, currentPresentationID)
            self.captureLock.unlock()
        }
        let capture = armed ? handler : nil
        let registered = ConduitAddMetalDrawablePresentedHandler(drawable) { texture in
            markPresented()
            if !deferred { capture?(texture, currentPresentationID) }
        }
        if !registered {
            // The simulator SDK omits presented handlers. Match the existing
            // capture fallback there; device Metal observes actual presentation.
            markPresented()
            if !deferred { capture?(drawable.texture, currentPresentationID) }
        }
        if deferred, let previous {
            // Background capture consumes the previous drawable at acquire
            // time because Core Animation no longer fires presented handlers.
            capture?(previous.drawable.texture, previous.presentationID)
        }
        return drawable
    }

    /// PiP priming can begin between two MPV presents (for example while
    /// paused). Keep one acquired texture around until the capture
    /// coordinator has had a chance to consume it. Retaining the texture does
    /// not hold a CAMetalDrawable in the swapchain, so normal playback can
    /// continue without extra backpressure.
    func latestDrawableTextureSnapshot() -> (texture: MTLTexture, presentationID: UInt64)? {
        captureLock.lock()
        defer { captureLock.unlock() }
        return latestDrawableTexture
    }

    func currentDrawableID() -> UInt64 {
        captureLock.lock()
        defer { captureLock.unlock() }
        return presentationID
    }

    func hasPresentedDrawable(after baseline: UInt64) -> Bool {
        captureLock.lock()
        defer { captureLock.unlock() }
        return presentedDrawableID > baseline
    }

    /// Returns the last successful drawable acquisition without exposing the
    /// drawable itself to the player watchdog.
    func drawableHeartbeatSnapshot() -> (count: UInt64, uptime: TimeInterval) {
        heartbeatLock.lock()
        defer { heartbeatLock.unlock() }
        return (drawableHeartbeat, lastDrawableUptime)
    }

    override var colorspace: CGColorSpace? {
        get {
            colorspaceLock.lock()
            defer { colorspaceLock.unlock() }
            if let pendingColorspace { return pendingColorspace.value }
            return super.colorspace
        }
        set {
            colorspaceLock.lock()
            colorspaceGeneration &+= 1
            let generation = colorspaceGeneration
            pendingColorspace = (generation, newValue)
            colorspaceLock.unlock()
            updatePresentation {
                self.colorspaceLock.lock()
                let isCurrent = self.pendingColorspace?.generation == generation
                self.colorspaceLock.unlock()
                guard isCurrent else { return }
                super.colorspace = newValue
                self.colorspaceLock.lock()
                if self.pendingColorspace?.generation == generation {
                    self.pendingColorspace = nil
                }
                self.colorspaceLock.unlock()
            }
        }
    }

    override var isOpaque: Bool {
        get { super.isOpaque }
        set { updatePresentation { super.isOpaque = newValue } }
    }

    override var contentsGravity: CALayerContentsGravity {
        get { super.contentsGravity }
        set { updatePresentation { super.contentsGravity = newValue } }
    }

    override var minificationFilter: CALayerContentsFilter {
        get { super.minificationFilter }
        set { updatePresentation { super.minificationFilter = newValue } }
    }

    override var magnificationFilter: CALayerContentsFilter {
        get { super.magnificationFilter }
        set { updatePresentation { super.magnificationFilter = newValue } }
    }

    override func setNeedsDisplay() {
        updatePresentation { super.setNeedsDisplay() }
    }

    override func setNeedsDisplay(_ rect: CGRect) {
        updatePresentation { super.setNeedsDisplay(rect) }
    }

    /// CAMetalLayer gained this property in iOS 16. `@available` only limits Swift
    /// callers: the override still exists on iOS 15, so mpv's `respondsToSelector:`
    /// check passes there and calling `super` would crash.
    private static let supportsExtendedDynamicRange = CAMetalLayer.instancesRespond(
        to: NSSelectorFromString("setWantsExtendedDynamicRangeContent:")
    )

    @available(iOS 16.0, *)
    override var wantsExtendedDynamicRangeContent: Bool {
        get { Self.supportsExtendedDynamicRange && super.wantsExtendedDynamicRangeContent }
        set {
            guard Self.supportsExtendedDynamicRange else { return }
            updatePresentation { super.wantsExtendedDynamicRangeContent = newValue }
        }
    }

    private func updatePresentation(_ update: @escaping () -> Void) {
        if Thread.isMainThread {
            update()
        } else {
            DispatchQueue.main.async(execute: update)
        }
    }
}
