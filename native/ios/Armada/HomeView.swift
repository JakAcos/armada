import SwiftUI

struct HomeView: View {
    @Environment(AppModel.self) private var model
    @State private var confirmSignOut = false

    var body: some View {
        let home = model.home
        List {
            ConnectionBanner(connection: home.connection)
            if !home.loaded {
                Section {
                    HStack(spacing: 12) {
                        ProgressView()
                        Text("Loading threads")
                            .foregroundStyle(.secondary)
                    }
                }
            }
            if !home.bots.isEmpty || (home.loaded && !home.botsLoaded) {
                Section("Bots") {
                    ForEach(home.bots, id: \.id) { bot in
                        BotRowView(bot: bot)
                    }
                    if !home.botsLoaded {
                        Text("Looking for bots")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            ForEach(home.sections, id: \.id) { section in
                Section(section.title) {
                    ForEach(section.threads, id: \.id) { thread in
                        NavigationLink(value: Route.thread(thread.id)) {
                            ThreadRowView(row: thread, showProject: false)
                        }
                    }
                }
            }
            if home.loaded && home.botsLoaded && home.bots.isEmpty && home.sections.isEmpty {
                ContentUnavailableView(
                    "No threads yet",
                    systemImage: "bubble.left.and.bubble.right",
                    description: Text("Threads you start on \(home.serverLabel) show up here.")
                )
                .listRowBackground(Color.clear)
            }
        }
        .listStyle(.insetGrouped)
        .navigationTitle("Armada")
        .refreshable { model.retryNow() }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    Section(home.serverLabel) {
                        Text(home.serverAddress)
                    }
                    Button("Sign Out", systemImage: "rectangle.portrait.and.arrow.right", role: .destructive) {
                        confirmSignOut = true
                    }
                } label: {
                    Label("Server", systemImage: "server.rack")
                }
            }
        }
        .confirmationDialog("Sign out of \(home.serverLabel)?", isPresented: $confirmSignOut, titleVisibility: .visible) {
            Button("Sign Out", role: .destructive) { model.forget() }
        } message: {
            Text("You will need a new pairing code to connect again.")
        }
    }
}

struct BotRowView: View {
    let bot: BotRow

    var body: some View {
        NavigationLink(value: Route.thread(bot.threadId)) {
            HStack(spacing: 12) {
                BotAvatar(name: bot.name)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(bot.name)
                            .font(.headline)
                        StatusBadge(status: bot.status, compact: true)
                    }
                    Text(summary)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .padding(.vertical, 4)
        }
        .disabled(!bot.chatReady)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(bot.name), bot. \(StatusBadge.label(bot.status) ?? ""). \(summary)")
    }

    private var summary: String {
        if !bot.chatReady { return "Chat is archived" }
        var parts: [String] = []
        let count = bot.work.count
        parts.append(count == 1 ? "1 work thread" : "\(count) work threads")
        if bot.workingCount > 0 { parts.append("\(bot.workingCount) working") }
        if bot.attentionCount > 0 { parts.append(bot.attentionCount == 1 ? "1 needs you" : "\(bot.attentionCount) need you") }
        return parts.joined(separator: " · ")
    }
}

struct BotAvatar: View {
    let name: String
    var size: CGFloat = 40

    var body: some View {
        Text(String(name.prefix(1)).uppercased())
            .font(.system(size: size * 0.45, weight: .semibold, design: .rounded))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(Circle().fill(Color.accentColor.gradient))
            .accessibilityHidden(true)
    }
}

struct ThreadRowView: View {
    let row: ThreadRow
    var showProject: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(row.title)
                    .font(.body)
                    .lineLimit(2)
                Spacer(minLength: 4)
                if row.updatedAtMs > 0 {
                    Text(Date(timeIntervalSince1970: Double(row.updatedAtMs) / 1000), format: .relative(presentation: .named))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            HStack(spacing: 6) {
                StatusBadge(status: row.status, compact: false)
                if showProject {
                    Text(row.projectTitle)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
    }
}
