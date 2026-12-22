import SwiftUI

struct ThreadView: View {
    let threadId: String
    @Environment(AppModel.self) private var model
    @FocusState private var composerFocused: Bool

    var body: some View {
        let thread = model.threads[threadId]
        let draft = Binding(
            get: { model.drafts[threadId] ?? "" },
            set: { model.drafts[threadId] = $0.isEmpty ? nil : $0 }
        )
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                if let thread {
                    if thread.items.isEmpty {
                        emptyState(thread)
                    }
                    ForEach(thread.items, id: \.id) { item in
                        TimelineRow(threadId: threadId, item: item)
                    }
                    if thread.working {
                        WorkingRow()
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
        }
        .defaultScrollAnchor(.bottom)
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .top, spacing: 0) {
            ThreadConnectionPill(connection: model.home.connection, thread: thread)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            Composer(
                draft: draft,
                focused: $composerFocused,
                working: thread?.working ?? false,
                enabled: thread?.listed ?? false,
                placeholder: thread?.bot.map { "Message \($0.name)" } ?? "Message",
                send: {
                    model.send(draft.wrappedValue, to: threadId)
                    draft.wrappedValue = ""
                },
                stop: { model.stop(threadId) }
            )
        }
        .navigationTitle(thread?.title ?? "")
        .threadSubtitle(subtitle(thread))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if let bot = thread?.bot {
                ToolbarItem(placement: .topBarTrailing) {
                    NavigationLink(value: Route.work(botId: bot.id)) {
                        Label("Work, \(bot.work.count) threads", systemImage: "square.stack.3d.up")
                            .labelStyle(.iconOnly)
                            .overlay(alignment: .topTrailing) {
                                if bot.attentionCount > 0 {
                                    Circle().fill(.orange).frame(width: 9, height: 9).offset(x: 4, y: -3)
                                }
                            }
                    }
                }
            }
        }
        .onAppear { model.open(threadId) }
        .onDisappear { model.close(threadId) }
    }

    private func subtitle(_ thread: ThreadSnapshot?) -> String {
        guard let thread else { return "" }
        if thread.bot != nil { return "Bot" }
        var parts = [thread.projectTitle]
        if let status = StatusBadge.label(thread.status) { parts.append(status) }
        return parts.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    @ViewBuilder
    private func emptyState(_ thread: ThreadSnapshot) -> some View {
        if thread.loaded {
            ContentUnavailableView(
                thread.bot != nil ? "Say hello" : "No messages yet",
                systemImage: "bubble.left",
                description: Text(thread.bot.map { "\($0.name) answers here and starts work threads for bigger jobs." } ?? "Send a message to start.")
            )
            .padding(.top, 60)
        } else {
            HStack { Spacer(); ProgressView(); Spacer() }
                .padding(.top, 80)
        }
    }
}

private extension View {
    @ViewBuilder
    func threadSubtitle(_ text: String) -> some View {
        if #available(iOS 26, *) {
            navigationSubtitle(text)
        } else {
            self
        }
    }
}

/// A short line under the title bar while the thread may be out of date.
struct ThreadConnectionPill: View {
    @Environment(AppModel.self) private var model
    let connection: ConnectionStatus
    let thread: ThreadSnapshot?

    var body: some View {
        let text: String? = switch connection.phase {
        case .connected: thread?.error
        case .connecting: "Connecting"
        case .reconnecting: "Reconnecting. Showing what was last loaded."
        case .signedOut: "Signed out of the server"
        case .unpaired: nil
        }
        if let text {
            HStack(spacing: 8) {
                Image(systemName: connection.phase == .connected ? "exclamationmark.triangle.fill" : "wifi.exclamationmark")
                    .accessibilityHidden(true)
                Text(text)
                    .lineLimit(2)
                Spacer(minLength: 0)
                if connection.phase == .reconnecting {
                    Button("Retry") { model.retryNow() }
                        .buttonStyle(.borderless)
                        .bold()
                }
            }
            .font(.footnote)
            .foregroundStyle(connection.phase == .connected ? .red : .primary)
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(.bar)
            .accessibilityElement(children: .combine)
        }
    }
}

struct WorkingRow: View {
    var body: some View {
        Label("Working", systemImage: "circle.dotted")
            .font(.subheadline)
            .foregroundStyle(.secondary)
            .accessibilityLabel("The agent is working")
    }
}

struct Composer: View {
    @Binding var draft: String
    var focused: FocusState<Bool>.Binding
    let working: Bool
    let enabled: Bool
    let placeholder: String
    let send: () -> Void
    let stop: () -> Void

    var body: some View {
        let empty = draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        HStack(alignment: .bottom, spacing: 8) {
            TextField(placeholder, text: $draft, axis: .vertical)
                .lineLimit(1...6)
                .focused(focused)
                .padding(.horizontal, 14)
                .padding(.vertical, 9)
                .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 20, style: .continuous))
                .disabled(!enabled)
                // The placeholder stops naming the field once there is text in it.
                .accessibilityLabel(placeholder)
            if working && empty {
                Button(action: stop) {
                    Image(systemName: "stop.circle.fill")
                        .font(.system(size: 34))
                        .symbolRenderingMode(.hierarchical)
                }
                .accessibilityLabel("Stop")
            } else {
                Button(action: send) {
                    Image(systemName: "arrow.up.circle.fill")
                        .font(.system(size: 34))
                }
                .disabled(empty || !enabled)
                .accessibilityLabel("Send")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(.bar)
    }
}

struct TimelineRow: View {
    let threadId: String
    let item: TimelineItem
    @Environment(AppModel.self) private var model

    var body: some View {
        switch item.kind {
        case .user(let text, let delivery):
            UserBubble(text: text, delivery: delivery) {
                model.retry(itemId: item.id, in: threadId)
            }
        case .assistant(let text, let streaming):
            VStack(alignment: .leading, spacing: 4) {
                MarkdownView(text: text)
                if streaming && text.isEmpty {
                    Text("…").foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        case .activity(let icon, let title, let detail, let status):
            ActivityRow(icon: icon, title: title, detail: detail, status: status)
        case .approval(let requestId, let kind, let prompt, let state):
            ApprovalCard(kind: kind, prompt: prompt, state: state) { approve in
                model.respond(threadId: threadId, requestId: requestId, approve: approve)
            }
        case .notice(let text, let isError):
            Label(text, systemImage: isError ? "exclamationmark.triangle.fill" : "info.circle")
                .font(.footnote)
                .foregroundStyle(isError ? Color.red : Color.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

struct UserBubble: View {
    let text: String
    let delivery: Delivery
    let retry: () -> Void

    var body: some View {
        VStack(alignment: .trailing, spacing: 4) {
            Text(text)
                .textSelection(.enabled)
                .padding(.horizontal, 14)
                .padding(.vertical, 9)
                .foregroundStyle(.white)
                .background(Color.accentColor, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                .opacity(delivery == .sending ? 0.65 : 1)
            switch delivery {
            case .sent:
                EmptyView()
            case .sending:
                Text("Sending")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            case .failed(let message):
                Button(action: retry) {
                    Label("Not sent. Tap to try again.", systemImage: "exclamationmark.circle.fill")
                        .font(.caption)
                        .foregroundStyle(.red)
                }
                .accessibilityHint(message)
            }
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .padding(.leading, 48)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("You: \(text)")
    }
}

struct ActivityRow: View {
    let icon: ActivityIcon
    let title: String
    let detail: String?
    let status: ActivityStatus

    private var symbol: String {
        switch icon {
        case .thinking: "brain"
        case .plan: "checklist"
        case .tool: "wrench.and.screwdriver"
        case .file: "doc.text"
        case .command: "terminal"
        case .search: "magnifyingglass"
        case .agent: "person.2"
        case .other: "sparkles"
        }
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: symbol)
                .frame(width: 18)
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .lineLimit(2)
                if let detail {
                    Text(detail)
                        .font(icon == .command ? .caption.monospaced() : .caption)
                        .lineLimit(2)
                        .foregroundStyle(.tertiary)
                }
            }
            Spacer(minLength: 0)
            switch status {
            case .failed:
                Image(systemName: "xmark.circle.fill").foregroundStyle(.red)
                    .accessibilityLabel("Failed")
            case .running:
                Image(systemName: "circle.dotted").foregroundStyle(.secondary)
                    .accessibilityLabel("Running")
            case .done:
                EmptyView()
            }
        }
        .font(.subheadline)
        .foregroundStyle(.secondary)
        .accessibilityElement(children: .combine)
    }
}

struct ApprovalCard: View {
    let kind: String
    let prompt: String
    let state: ApprovalState
    let answer: (Bool) -> Void

    private var heading: String {
        switch kind {
        case "command": "Run this command?"
        case "file_change", "file_write": "Change these files?"
        case "file_read": "Read these files?"
        default: "Allow this?"
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label(heading, systemImage: "hand.raised.fill")
                .font(.headline)
                .foregroundStyle(state == .waiting || state == .answering ? Color.orange : Color.secondary)
            if !prompt.isEmpty {
                Text(prompt)
                    .font(.callout.monospaced())
                    .textSelection(.enabled)
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color(.tertiarySystemFill), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            }
            switch state {
            case .waiting, .answering:
                HStack(spacing: 10) {
                    Button(role: .destructive) { answer(false) } label: {
                        Text("Deny").frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.bordered)
                    Button { answer(true) } label: {
                        Text("Approve").frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                }
                .controlSize(.large)
                .disabled(state == .answering)
            case .approved:
                Label("Approved", systemImage: "checkmark.circle.fill").foregroundStyle(.green).font(.subheadline)
            case .denied:
                Label("Denied", systemImage: "xmark.circle.fill").foregroundStyle(.red).font(.subheadline)
            case .closed:
                Label("No longer waiting", systemImage: "clock").foregroundStyle(.secondary).font(.subheadline)
            }
        }
        .padding(14)
        .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .accessibilityElement(children: .contain)
    }
}
