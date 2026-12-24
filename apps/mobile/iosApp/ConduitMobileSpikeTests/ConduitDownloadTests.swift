import ComposeApp
import Network
import XCTest

/// Runs the app's own downloads against a server on this machine. The simulator uses an ordinary session, so this
/// doesn't cover background transfers.
final class ConduitDownloadTests: XCTestCase {
    private let downloads = IosDownloads.shared.downloads
    private var server: FileServer!

    override func setUp() async throws {
        server = try await FileServer.start()
    }

    override func tearDown() async throws {
        downloads.removeAccount(account: "test")
        server.stop()
    }

    func testPausedDownloadContinuesWhereItStopped() async throws {
        let id = add(path: "video.mp4")
        try await wait("the first bytes", id) { _ in self.savedBytes(id) > 2_000_000 }

        downloads.pause(id: id)
        try await wait("the partial file", id) { $0.resumeData != nil }
        XCTAssertEqual(download(id)?.state, .paused)
        XCTAssertGreaterThan(savedBytes(id), 2_000_000)

        downloads.resume(id: id)
        try await wait("the complete file", id) { $0.state == .done }

        XCTAssertGreaterThan(server.offsets.last ?? 0, 0, "The last request asks only for the rest")
        XCTAssertEqual(server.withoutHeader, 0, "Every request carries the stream's headers")
        XCTAssertEqual(try Data(contentsOf: folder(id).appendingPathComponent("video")), FileServer.video)

        let subtitle = try XCTUnwrap(download(id)?.savedSubtitles.first)
        XCTAssertEqual(try Data(contentsOf: folder(id).appendingPathComponent(subtitle.url)), FileServer.subtitle)
        let root = folder(id).deletingLastPathComponent()
        XCTAssertEqual(try root.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)

        downloads.remove(id: id)
        try await wait("the files to go") { !FileManager.default.fileExists(atPath: self.folder(id).path) }
    }

    func testExpiredLinkAsksForAnotherSource() async throws {
        let id = add(path: "expired")
        try await wait("the failure", id) { $0.state == .failed }
        XCTAssertEqual(download(id)?.error, "This link has expired. Choose a source again to continue.")
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder(id).appendingPathComponent("video").path))
    }

    func testWebPageIsNotSavedAsVideo() async throws {
        let id = add(path: "page")
        try await wait("the failure", id) { $0.state == .failed }
        XCTAssertEqual(download(id)?.error, "This source can't be saved as a file. Choose another source.")
    }

    func testShorterFileThanAnnouncedIsNotSaved() async throws {
        let id = add(path: "short.mp4")
        try await wait("the failure", id) { $0.state == .failed }
        XCTAssertEqual(download(id)?.error, "The source stopped responding. Try again, or choose another source.")
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder(id).appendingPathComponent("video").path))
    }

    func testRemovingAPausedDownloadFreesItsSpace() async throws {
        let before = try partialFiles()
        let id = add(path: "video.mp4")
        try await wait("the first bytes", id) { _ in self.savedBytes(id) > 2_000_000 }
        downloads.pause(id: id)
        try await wait("the partial file", id) { $0.resumeData != nil }
        XCTAssertFalse(try partialFiles().subtracting(before).isEmpty, "The partial file is in the temporary folder")

        downloads.remove(id: id)
        try await wait("the partial file to go") { (try? self.partialFiles().subtracting(before).isEmpty) ?? false }
    }

    private func partialFiles() throws -> Set<String> {
        Set(try FileManager.default.contentsOfDirectory(atPath: NSTemporaryDirectory()).filter { $0.hasPrefix("CFNetworkDownload") })
    }

    private func add(path: String) -> String {
        let id = UUID().uuidString
        let base = "http://localhost:\(server.port)"
        downloads.add(download: Download(
            id: id, account: "test", profileId: "test", mediaType: "movie", mediaId: id, videoId: id, name: "Test",
            source: PlaybackSource(
                addonId: "test", sourceKey: "test", kind: "direct", infoHash: nil, fileIdx: nil,
                name: nil, title: nil, filename: nil, bingeGroup: nil
            ),
            url: "\(base)/\(path)", headers: [FileServer.header: "test"],
            videoTitle: nil, season: nil, episode: nil, aliases: [], poster: nil, artwork: nil, logo: nil,
            subtitles: [SubtitleItem(id: "en", url: "\(base)/subtitle.srt", lang: "eng", addonName: nil)],
            savedSubtitles: [], posterSaved: false, rating: nil, state: .queued, totalBytes: nil, etag: nil, canResume: true,
            error: nil, resumeData: nil, receivedBytes: 0, attempts: 0, furthestBytes: 0
        ))
        return id
    }

    private func download(_ id: String) -> Download? { downloads.find(id: id) }

    private func savedBytes(_ id: String) -> Int64 {
        (downloads.savedBytes.value as? [String: NSNumber])?[id]?.int64Value ?? 0
    }

    private func folder(_ id: String) -> URL {
        URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/downloads/\(id)")
    }

    private func wait(_ what: String, _ id: String, until done: @escaping (Download) -> Bool) async throws {
        try await wait(what, describe: {
            let download = self.download(id)
            return "\(String(describing: download?.state)), \(download?.error ?? "no error"), \(self.savedBytes(id)) bytes"
        }) { self.download(id).map(done) ?? false }
    }

    private func wait(
        _ what: String, describe: () -> String = { "" }, until done: () -> Bool
    ) async throws {
        let deadline = Date().addingTimeInterval(60)
        while !done() {
            guard Date() < deadline else {
                XCTFail("Still waiting for \(what): \(describe()); requests: \(server.requests)")
                throw CancellationError()
            }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
    }
}

/// Serves one video slowly enough to pause it, and the rest of it when asked for a range.
private final class FileServer: @unchecked Sendable {
    static let header = "X-Stream-Token"
    static let subtitle = Data("1\n00:00:01,000 --> 00:00:02,000\nHello\n".utf8)
    private static let chunk = 128 * 1024

    /// 12 MB in which every part differs.
    static let video = [UInt32](0..<(3 * 1024 * 1024)).withUnsafeBytes { Data($0) }

    private var video: Data { Self.video }
    private let listener: NWListener
    private let queue = DispatchQueue(label: "download-test-server")
    private var _requests: [String] = []
    private var _offsets: [Int] = []
    private var _withoutHeader = 0

    var port: UInt16 { listener.port?.rawValue ?? 0 }
    var requests: [String] { queue.sync { _requests } }
    /// Where each request for the video started.
    var offsets: [Int] { queue.sync { _offsets } }
    var withoutHeader: Int { queue.sync { _withoutHeader } }

    static func start() async throws -> FileServer {
        let server = try FileServer()
        try await withCheckedThrowingContinuation { (started: CheckedContinuation<Void, Error>) in
            server.listener.stateUpdateHandler = { state in
                switch state {
                case .ready:
                    server.listener.stateUpdateHandler = nil
                    started.resume()
                case .failed(let error):
                    server.listener.stateUpdateHandler = nil
                    started.resume(throwing: error)
                default: break
                }
            }
            server.listener.newConnectionHandler = { [weak server] connection in
                guard let server else { return }
                connection.start(queue: server.queue)
                server.receive(connection, Data())
            }
            server.listener.start(queue: server.queue)
        }
        return server
    }

    private init() throws {
        let parameters = NWParameters.tcp
        parameters.requiredInterfaceType = .loopback
        listener = try NWListener(using: parameters, on: .any)
    }

    func stop() { listener.cancel() }

    private func receive(_ connection: NWConnection, _ received: Data) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 64 * 1024) { [weak self] data, _, ended, error in
            guard let self else { return connection.cancel() }
            let request = received + (data ?? Data())
            if let end = request.range(of: Data("\r\n\r\n".utf8)) {
                self.answer(connection, String(decoding: request[..<end.lowerBound], as: UTF8.self))
            } else if ended || error != nil {
                connection.cancel()
            } else {
                self.receive(connection, request)
            }
        }
    }

    private func answer(_ connection: NWConnection, _ request: String) {
        let lines = request.components(separatedBy: "\r\n")
        var headers: [String: String] = [:]
        for line in lines.dropFirst() {
            guard let colon = line.firstIndex(of: ":") else { continue }
            headers[line[..<colon].lowercased()] = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
        }
        let path = lines[0].split(separator: " ").dropFirst().first.map(String.init) ?? ""
        _requests.append("\(path) \(headers["range"] ?? "")")
        if headers[Self.header.lowercased()] != "test" { _withoutHeader += 1 }
        if lines[0].hasPrefix("HEAD") {
            return connection.send(content: Data("HTTP/1.1 200 OK\r\nContent-Length: \(video.count)\r\nConnection: close\r\n\r\n".utf8),
                                   contentContext: .finalMessage, isComplete: true, completion: .contentProcessed { _ in connection.cancel() })
        }
        switch path {
        case "/video.mp4":
            let offset = headers["range"].flatMap { range in
                range.replacingOccurrences(of: "bytes=", with: "").split(separator: "-").first.flatMap { Int($0) }
            } ?? 0
            _offsets.append(offset)
            let status = headers["range"] == nil ? "200 OK" : "206 Partial Content"
            let range = headers["range"] == nil ? "" : "Content-Range: bytes \(offset)-\(video.count - 1)/\(video.count)\r\n"
            send(connection, status, "video/mp4", video.subdata(in: offset..<video.count),
                 extra: "Accept-Ranges: bytes\r\nETag: \"one\"\r\n\(range)")
        case "/short.mp4": send(
            connection, "206 Partial Content", "video/mp4", video.prefix(1_000_000),
            extra: "Content-Range: bytes 0-999999/\(video.count)\r\n")
        case "/subtitle.srt": send(connection, "200 OK", "application/x-subrip", Self.subtitle)
        case "/page": send(connection, "200 OK", "text/html", Data("<html></html>".utf8))
        default: send(connection, "403 Forbidden", "text/plain", Data("expired".utf8))
        }
    }

    private func send(_ connection: NWConnection, _ status: String, _ type: String, _ body: Data, extra: String = "") {
        let head = "HTTP/1.1 \(status)\r\nContent-Type: \(type)\r\nContent-Length: \(body.count)\r\n\(extra)Connection: close\r\n\r\n"
        connection.send(content: Data(head.utf8), completion: .contentProcessed { [weak self] error in
            if error == nil { self?.sendBody(connection, body, 0) } else { connection.cancel() }
        })
    }

    private func sendBody(_ connection: NWConnection, _ body: Data, _ from: Int) {
        guard from < body.count else {
            connection.send(content: nil, contentContext: .finalMessage, isComplete: true,
                            completion: .contentProcessed { _ in connection.cancel() })
            return
        }
        let end = min(from + Self.chunk, body.count)
        connection.send(content: body.subdata(in: from..<end), completion: .contentProcessed { [weak self] error in
            guard let self, error == nil else { return connection.cancel() }
            // About 4 MB a second.
            self.queue.asyncAfter(deadline: .now() + .milliseconds(30)) { self.sendBody(connection, body, end) }
        })
    }
}
