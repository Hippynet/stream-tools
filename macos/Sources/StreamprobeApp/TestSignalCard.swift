import StreamprobeKit
import SwiftUI

/// Whether the expected test signal is what listeners get (`--expect`).
struct TestSignalCard: View {
    let expected: LiveSnapshot.Expected?
    let signal: TestSignal

    var body: some View {
        Card("Test signal · \(signal.name)") {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Image(systemName: symbol).foregroundStyle(color).font(.title3)
                Text(title).font(.title3.weight(.semibold)).foregroundStyle(color)
                Spacer(minLength: 0)
            }
            HStack(spacing: 14) {
                if let e = expected, let from = e.foundAtS {
                    pair("Heard", e.endedAtS.map { "\(clock(from)) to \(clock($0))" } ?? "from \(clock(from))")
                    pair("Left", db(e.levelDbfsLeft, "dBFS"))
                    pair("Right", db(e.levelDbfsRight, "dBFS"))
                    if let p = e.presentPct { pair("Steady", String(format: "%.0f%%", p)) }
                } else if signal == .glits, [nil, "missing"].contains(expected?.status) {
                    Text("GLITS needs about 5 seconds of audio to be recognised.").foregroundStyle(.secondary)
                }
            }
            .font(.caption)
        }
    }

    private func pair(_ k: String, _ v: String) -> some View {
        HStack(spacing: 4) {
            Text(k).foregroundStyle(.secondary)
            Text(v).monospacedDigit()
        }
        .fixedSize()
    }

    private var ended: Bool { expected?.endedAtS != nil }

    private var title: String {
        switch expected?.status {
        case nil: "Listening for it…"
        case "ok" where signal == .glits: ended ? "Arrived, left and right correct, then stopped" : "Arriving, left and right correct"
        case "ok": ended ? "Arrived, then stopped" : "Arriving on both channels"
        case "swapped": "Left and right are swapped"
        case "mono": "Arriving in mono: both channels are the same"
        case "left_missing": "On the right channel only"
        case "right_missing": "On the left channel only"
        case "wrong_frequency": "A tone, but at the wrong frequency"
        case "no_ident": "A steady tone, without the GLITS breaks"
        case "unrecognised": "A tone, but its breaks don't match GLITS"
        default: "Not heard yet"
        }
    }

    private var color: Color {
        switch expected?.status {
        case "ok": .green
        case nil, "missing": .secondary
        default: .red
        }
    }

    private var symbol: String {
        switch expected?.status {
        case "ok": "checkmark.circle.fill"
        case nil, "missing": "ear"
        default: "xmark.octagon.fill"
        }
    }
}
