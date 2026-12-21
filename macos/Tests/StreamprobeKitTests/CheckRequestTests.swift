import Foundation
import Testing
@testable import StreamprobeKit

@Test func requestTrimsAndAddsLiveJSON() {
    let r = CheckRequest(url: "  http://x/live \n")
    #expect(r.isValid)
    #expect(r.arguments == ["http://x/live", "--live-json"])
}

@Test func requestPassesSchemelessURLThrough() {
    #expect(CheckRequest(url: "stream.example.com/live").arguments.first == "stream.example.com/live")
}

@Test func blankRequestIsInvalid() {
    #expect(!CheckRequest(url: "   ").isValid)
    #expect(!CheckRequest(url: "").isValid)
}

@Test func requestOptionsBecomeFlags() {
    let r = CheckRequest(url: "http://x/", durationS: 120, insecure: true, allowInternal: true)
    #expect(r.arguments == ["http://x/", "--live-json", "-t", "120", "--insecure", "--allow-internal"])
}

@Test func expectedSignalBecomesAFlag() {
    #expect(CheckRequest(url: "http://x/", expect: .glits).arguments == ["http://x/", "--live-json", "--expect", "glits"])
}

@MainActor @Test func recentStreamsAreNewestFirstAndCapped() {
    let d = UserDefaults(suiteName: "streamprobe-tests-\(UUID().uuidString)")!
    let r = RecentStreams(defaults: d)
    for i in 1...10 { r.add("http://s\(i)/live") }
    r.add(" http://s5/live ")
    #expect(r.urls.count == RecentStreams.limit)
    #expect(r.urls.prefix(2) == ["http://s5/live", "http://s10/live"])
    #expect(RecentStreams(defaults: d).urls == r.urls)
    r.remove("http://s5/live")
    #expect(r.urls.first == "http://s10/live")
}

@MainActor @Test func recentStreamsNeverKeepAPossibleSecret() {
    let r = RecentStreams(defaults: UserDefaults(suiteName: "streamprobe-tests-\(UUID().uuidString)")!)
    r.add("http://user:pw@x/live")
    r.add("https://x/live?token=abc")
    #expect(r.urls.isEmpty)
}
