import StreamprobeKit
import SwiftUI

/// The empty window: what to do, and the streams checked lately, one click away.
struct StartView: View {
    let recent: RecentStreams
    let onCheck: (String) -> Void

    var body: some View {
        VStack(spacing: 28) {
            VStack(spacing: 8) {
                Image(systemName: "waveform.badge.magnifyingglass")
                    .font(.system(size: 44, weight: .light))
                    .foregroundStyle(.tint)
                    .accessibilityHidden(true)
                Text("Check a stream").font(.title2.weight(.semibold))
                Text("Paste an Icecast, Shoutcast, playlist or HLS address above and press Return.")
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            }
            if !recent.urls.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Text("Recent").font(.headline)
                        Spacer()
                        Button("Clear") { recent.clear() }.buttonStyle(.link).font(.callout)
                    }
                    .padding(.horizontal, 10)
                    ForEach(recent.urls, id: \.self) { url in
                        RecentRow(url: url, onCheck: { onCheck(url) }, onRemove: { recent.remove(url) })
                    }
                }
                .frame(maxWidth: 460)
            }
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct RecentRow: View {
    let url: String
    let onCheck: () -> Void
    let onRemove: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: onCheck) {
            HStack(spacing: 8) {
                Image(systemName: "dot.radiowaves.left.and.right").foregroundStyle(.secondary)
                Text(verbatim: url).lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 8)
                Image(systemName: "play.fill").foregroundStyle(.tint).opacity(hovering ? 1 : 0)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .contentShape(Rectangle())
            .background(hovering ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear),
                        in: RoundedRectangle(cornerRadius: 6))
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help(Text(verbatim: "Check \(url)"))
        .contextMenu { Button("Remove from Recent", action: onRemove) }
    }
}
