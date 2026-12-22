import SwiftUI

/// A thread's state as a symbol and word. Idle shows nothing in compact form.
struct StatusBadge: View {
    let status: RowStatus
    let compact: Bool

    static func label(_ status: RowStatus) -> String? {
        switch status {
        case .attention: "Needs you"
        case .failed: "Failed"
        case .working: "Working"
        case .unread: "New"
        case .idle: nil
        }
    }

    private var symbol: String {
        switch status {
        case .attention: "exclamationmark.circle.fill"
        case .failed: "xmark.octagon.fill"
        case .working: "circle.dotted"
        case .unread: "circle.fill"
        case .idle: "checkmark.circle"
        }
    }

    private var tint: Color {
        switch status {
        case .attention: .orange
        case .failed: .red
        case .working, .unread: .accentColor
        case .idle: .secondary
        }
    }

    var body: some View {
        if let label = Self.label(status) {
            HStack(spacing: 4) {
                Image(systemName: symbol)
                    .imageScale(status == .unread ? .small : .medium)
                if !compact { Text(label) }
            }
            .font(.caption.weight(.medium))
            .foregroundStyle(tint)
            .accessibilityLabel(label)
        } else if !compact {
            Text("Done")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }
}

/// Shown while the app is not connected. It fixes itself; the button only skips the wait.
struct ConnectionBanner: View {
    @Environment(AppModel.self) private var model
    let connection: ConnectionStatus

    var body: some View {
        switch connection.phase {
        case .connected, .unpaired:
            EmptyView()
        case .connecting:
            banner(symbol: "antenna.radiowaves.left.and.right", title: "Connecting", detail: nil, tint: .secondary, action: nil)
        case .reconnecting:
            banner(
                symbol: "wifi.exclamationmark",
                title: "Reconnecting",
                detail: connection.detail,
                tint: .orange,
                action: ("Retry Now", { model.retryNow() })
            )
        case .signedOut:
            banner(
                symbol: "person.crop.circle.badge.exclamationmark",
                title: "Signed out",
                detail: connection.detail,
                tint: .red,
                action: ("Pair Again", { model.forget() })
            )
        }
    }

    private func banner(
        symbol: String,
        title: String,
        detail: String?,
        tint: Color,
        action: (String, () -> Void)?
    ) -> some View {
        Section {
            HStack(alignment: .top, spacing: 12) {
                Image(systemName: symbol)
                    .foregroundStyle(tint)
                    .font(.title3)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 4) {
                    Text(title).font(.headline)
                    if let detail {
                        Text(detail)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                    if let action {
                        Button(action.0, action: action.1)
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                            .padding(.top, 2)
                    }
                }
            }
            .padding(.vertical, 2)
            .accessibilityElement(children: .combine)
        }
    }
}
