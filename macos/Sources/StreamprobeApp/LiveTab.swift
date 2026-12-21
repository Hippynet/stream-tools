import StreamprobeKit
import SwiftUI

struct LiveTab: View {
    let session: CheckSession
    let highlight: FindingHighlight

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                let live = session.live
                StationHeader(report: session.report, nowPlaying: live?.nowPlaying)
                if let signal = session.request?.expect {
                    TestSignalCard(expected: live?.expect, signal: signal)
                }
                Grid(horizontalSpacing: 12, verticalSpacing: 12) {
                    GridRow {
                        Card("Levels") { levels(live) }.gridCellColumns(2)
                        Card("Loudness") { loudness(live?.loudness) }
                    }
                    GridRow {
                        Card("Stereo") { stereo(live?.stereo) }
                        Card("Delivery") { delivery(live?.delivery) }
                        Card("Quality") { quality(live?.quality) }
                    }
                }
                Card("Timeline") {
                    if let t = session.report?.timeline, !t.points.isEmpty {
                        TimelineView(timeline: t, highlight: highlight,
                                     duration: max(session.report?.durationS ?? 0, session.live?.elapsedS ?? 0))
                    } else {
                        Text("Starts once audio arrives").foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, minHeight: 120)
                    }
                }
            }
            .padding([.horizontal, .bottom], 16)
            .padding(.top, 2)
        }
    }

    // MARK: cards

    @ViewBuilder private func levels(_ live: LiveSnapshot?) -> some View {
        if let l = live?.levels {
            VStack(spacing: 8) {
                MeterView(label: "L", rms: l.rmsL, peak: l.peakL)
                MeterView(label: "R", rms: l.rmsR, peak: l.peakR)
            }
        } else if session.sawAudio && session.isActive {
            Label("No audio arriving", systemImage: "speaker.slash.fill")
                .foregroundStyle(.red).font(.headline)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        } else {
            Text(session.isActive ? "Waiting for audio…" : "—").foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        }
    }

    private func loudness(_ l: LiveSnapshot.Loudness?) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Big(db(l?.integratedLufs), unit: "LUFS integrated")
            Small([("Momentary", db(l?.momentaryLufs)), ("Short-term", db(l?.shortTermLufs))])
            Small([("LRA", db(l?.lraLu, "LU")), ("True peak", db(l?.truePeakDbtp, "dBTP"))])
        }
    }

    private func stereo(_ s: LiveSnapshot.Stereo?) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(Palette.stereoName(s?.state))
                .font(.title3.weight(.semibold))
                // a tone is the same on both channels by design: no warning colour for it
                .foregroundStyle(s?.state == nil || (session.request?.expect != nil && s?.state == "mono_content")
                    ? .secondary : Palette.stereo(s?.state))
            Small([("Correlation", s?.correlation.map { String(format: "%+.3f", $0) } ?? "—"),
                   ("Side/mid", db(s?.sideDb, "dB"))])
        }
    }

    private func delivery(_ d: LiveSnapshot.Delivery?) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            let buf = d?.listenerBufferS ?? 0
            Big(d.map { String(format: "%.1f s", $0.listenerBufferS) } ?? "—", unit: "listener buffer",
                color: d == nil ? .secondary : buf > 1 ? .green : buf > 0 ? .yellow : .red)
            Small([("Realtime", d?.realtimeRatio.map { String(format: "%.2f×", $0) } ?? "—"),
                   ("In", d?.inputKbps.map { String(format: "%.0f kb/s", $0) } ?? "—")])
            Counts([("Underruns", d?.underruns, (d?.underruns ?? 0) > 0), ("Stalls", d?.stalls, (d?.stalls ?? 0) > 0),
                    ("Disconnects", d?.disconnects, (d?.disconnects ?? 0) > 0)])
        }
    }

    private func quality(_ q: LiveSnapshot.Quality?) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Big(q?.bandwidthHz.map { String(format: "~%.1f kHz", $0 / 1000) } ?? (session.isActive ? "measuring…" : "—"), unit: "bandwidth")
            Small([("Max peak", db(q?.maxPeakDbfs, "dBFS")), ("Full-scale", q.map { "\($0.samplesAtFullScale)" } ?? "—")])
            Counts([("Overs >0 dBFS", q?.samplesOver0Dbfs, (q?.samplesOver0Dbfs ?? 0) > 50),
                    ("Decode errors", q?.decodeErrors, (q?.decodeErrors ?? 0) > 0)])
        }
    }
}

/// Which station this is, in what format, and what it says is playing. All of it
/// comes from the server, so it's shown verbatim.
struct StationHeader: View {
    let report: ProbeReport?
    let nowPlaying: LiveSnapshot.NowPlaying?

    var body: some View {
        HStack(alignment: .top, spacing: 24) {
            VStack(alignment: .leading, spacing: 2) {
                untrusted(name ?? "Unnamed station").font(.title3.weight(.semibold)).lineLimit(1)
                    .foregroundStyle(name == nil ? .secondary : .primary)
                untrusted(format).font(.callout).foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            VStack(alignment: .trailing, spacing: 2) {
                if let title = nowPlaying?.title {
                    Label { untrusted(title).lineLimit(2) } icon: { Image(systemName: "music.note") }
                        .font(.body.weight(.medium)).textSelection(.enabled)
                        .help(Text(verbatim: title))
                    HStack(spacing: 10) {
                        if let s = nowPlaying?.sinceS { Text("since \(clock(s))") }
                        if let p = nowPlaying?.previous { Text("before: ") + untrusted(p) }
                    }
                    .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                } else {
                    Text("No now-playing title").foregroundStyle(.secondary)
                }
            }
            .multilineTextAlignment(.trailing)
        }
        .padding(.horizontal, 2)
    }

    private var name: String? {
        report?.headers["icy-name"]?.displayString.trimmingCharacters(in: .whitespaces).nilIfEmpty
    }

    private var format: String {
        guard let f = report?.format else { return "Reading the format…" }
        let rate = f["sample_rate"]?.numberValue.map { String(format: "%g kHz", $0 / 1000) }
        let kbps = (f["measured_kbps"]?.numberValue ?? f["declared_kbps"]?.numberValue)
            .map { String(format: "%.0f kb/s", $0) }
        let parts = [f["codec"]?.displayString.uppercased(), kbps, rate, f["channel_layout"]?.displayString]
        let known = parts.compactMap { $0?.nilIfEmpty }
        return known.isEmpty ? "Format not known yet" : known.joined(separator: " · ")
    }
}

// MARK: building blocks

struct Card<Content: View>: View {
    let title: String
    let content: Content

    init(_ title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title.uppercased()).font(.caption2.weight(.semibold)).foregroundStyle(.secondary).kerning(0.6)
            content
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .padding(12)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.separator.opacity(0.6)))
    }
}

private struct Big: View {
    let value: String
    let unit: String
    var color: Color = .primary

    init(_ value: String, unit: String, color: Color = .primary) {
        self.value = value
        self.unit = unit
        self.color = color
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(value).font(.title2.weight(.semibold).monospacedDigit()).foregroundStyle(color)
            Text(unit).font(.caption).foregroundStyle(.secondary)
        }
    }
}

private struct Small: View {
    let items: [(String, String)]
    init(_ items: [(String, String)]) { self.items = items }

    var body: some View {
        HStack(spacing: 12) {
            ForEach(items, id: \.0) { k, v in
                HStack(spacing: 4) {
                    Text(k).foregroundStyle(.secondary)
                    Text(v).monospacedDigit()
                }
                .fixedSize()
            }
        }
        .font(.caption)
    }
}

/// Counters, red where the dashboard shows them red.
private struct Counts: View {
    let items: [(String, Int?, Bool)]
    init(_ items: [(String, Int?, Bool)]) { self.items = items }

    var body: some View {
        HStack(spacing: 12) {
            ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                HStack(spacing: 4) {
                    Text(item.0).foregroundStyle(.secondary)
                    Text(item.1.map(String.init) ?? "—").monospacedDigit()
                        .foregroundStyle(item.2 ? .red : .primary)
                }
            }
        }
        .font(.caption)
    }
}
