import Foundation

/// A test signal the stream should be carrying (`--expect`).
public enum TestSignal: String, Sendable, CaseIterable, Identifiable {
    case tone, glits
    public var id: String { rawValue }

    public var name: String {
        switch self {
        case .tone: "1 kHz tone"
        case .glits: "GLITS"
        }
    }
}

/// What the user asked to check, and the streamprobe arguments for it.
public struct CheckRequest: Sendable, Equatable {
    public var url: String
    public var durationS: Int?
    public var insecure: Bool
    public var allowInternal: Bool
    public var expect: TestSignal?

    public init(url: String, durationS: Int? = nil, insecure: Bool = false, allowInternal: Bool = false,
                expect: TestSignal? = nil) {
        self.url = url
        self.durationS = durationS
        self.insecure = insecure
        self.allowInternal = allowInternal
        self.expect = expect
    }

    public var trimmedURL: String { url.trimmingCharacters(in: .whitespacesAndNewlines) }

    public var isValid: Bool { !trimmedURL.isEmpty }

    /// A URL without a scheme is passed on as typed: streamprobe adds `http://` itself.
    public var arguments: [String] {
        var a = [trimmedURL, "--live-json"]
        if let d = durationS { a += ["-t", String(d)] }
        if insecure { a.append("--insecure") }
        if allowInternal { a.append("--allow-internal") }
        if let expect { a += ["--expect", expect.rawValue] }
        return a
    }
}
