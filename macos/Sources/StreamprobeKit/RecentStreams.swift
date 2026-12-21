import Foundation
import Observation

/// The streams checked lately, newest first, for the starting screen. Kept on this Mac.
@MainActor @Observable
public final class RecentStreams {
    public static let limit = 8
    private static let key = "recentStreams"

    public private(set) var urls: [String]
    @ObservationIgnored private let defaults: UserDefaults

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        urls = defaults.stringArray(forKey: Self.key) ?? []
    }

    /// Remembers a stream, unless its address may carry a secret: a user name or
    /// password, or a query (tokens and signed links go there).
    public func add(_ url: String) {
        let u = url.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !u.isEmpty, !u.contains("@"), !u.contains("?") else { return }
        save([u] + urls.filter { $0 != u })
    }

    public func remove(_ url: String) { save(urls.filter { $0 != url }) }

    public func clear() { save([]) }

    private func save(_ new: [String]) {
        urls = Array(new.prefix(Self.limit))
        defaults.set(urls, forKey: Self.key)
    }
}
