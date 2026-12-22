import SwiftUI

@main
struct ArmadaApp: App {
    @State private var model = AppModel()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(model)
        }
        .onChange(of: scenePhase) { _, phase in
            model.setForeground(phase == .active)
        }
    }
}

enum Route: Hashable {
    case thread(String)
    case work(botId: String)
}

struct RootView: View {
    @Environment(AppModel.self) private var model
    @State private var path: [Route] = []
    @State private var offeredLink: String?

    var body: some View {
        content
            .onOpenURL { url in
                switch AppLink(url) {
                // Any web page can open this link, so it may not replace a pairing by itself.
                case .pair(let link) where model.home.paired: offeredLink = link
                case .pair(let link): model.pair(link: link, host: "", code: "")
                case .thread(let id) where model.home.paired: path = [.thread(id)]
                default: break
                }
            }
            .alert(
                "Switch servers?",
                isPresented: Binding(get: { offeredLink != nil }, set: { if !$0 { offeredLink = nil } }),
                presenting: offeredLink
            ) { link in
                Button("Switch", role: .destructive) { model.pair(link: link, host: "", code: "") }
                Button("Cancel", role: .cancel) {}
            } message: { link in
                Text("A link wants to connect this phone to \(pairingLinkHost(link: link) ?? "another server"). You will need a new pairing code to return to \(model.home.serverLabel).")
            }
            .alert(
                "Could not switch servers",
                isPresented: Binding(get: { switchError != nil }, set: { if !$0 { model.dismissPairingError() } }),
                presenting: switchError
            ) { _ in
                Button("OK") {}
            } message: { reason in
                Text("\(reason) This phone is still connected to \(model.home.serverLabel).")
            }
            .task { applyLaunchArguments() }
            .onChange(of: model.home.paired) { _, paired in
                if paired { path = LaunchArguments.route.map { [$0] } ?? [] }
            }
    }

    /// The pairing screen shows its own error; once paired there is no such screen.
    private var switchError: String? {
        guard model.home.paired, case .failed(let message) = model.home.pairing else { return nil }
        return message
    }

    private func applyLaunchArguments() {
        if !model.home.paired, let host = LaunchArguments.pairHost, let code = LaunchArguments.pairCode {
            model.pair(link: "", host: host, code: code)
        } else if model.home.paired, let route = LaunchArguments.route {
            path = [route]
        }
    }

    @ViewBuilder
    private var content: some View {
        if model.home.paired {
            NavigationStack(path: $path) {
                HomeView()
                    .navigationDestination(for: Route.self) { route in
                        switch route {
                        case .thread(let id): ThreadView(threadId: id)
                        case .work(let botId): WorkThreadsView(botId: botId)
                        }
                    }
            }
        } else {
            NavigationStack { PairView() }
                .onAppear { path = [] }
        }
    }
}

/// `armada://pair?pairingUrl=<link>` pairs, as T3 Code's `t3code://pair` does, so a computer can
/// hand its pairing link to the phone. `armada://thread?id=<thread id>` opens a thread.
enum AppLink {
    case pair(String)
    case thread(String)

    init?(_ url: URL) {
        guard url.scheme == "armada",
              let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems
        else { return nil }
        let value = { (name: String) in items.first { $0.name == name }?.value?.trimmingCharacters(in: .whitespaces) }
        switch url.host() {
        case "pair":
            guard let link = value("pairingUrl"), !link.isEmpty else { return nil }
            self = .pair(link)
        case "thread":
            guard let id = value("id"), !id.isEmpty else { return nil }
            self = .thread(id)
        default:
            return nil
        }
    }
}

/// Launch arguments for scripted runs (Simulator checks, UI tests), where a deep link would stop
/// at the system's "Open in Armada?" prompt. iOS puts `-Key value` arguments in UserDefaults for
/// this launch only, so nothing here is stored.
enum LaunchArguments {
    private static func value(_ key: String) -> String? {
        UserDefaults.standard.string(forKey: key).flatMap { $0.isEmpty ? nil : $0 }
    }

    static var pairHost: String? { value("ArmadaPairHost") }
    static var pairCode: String? { value("ArmadaPairCode") }

    static var route: Route? {
        if let id = value("ArmadaOpenThread") { return .thread(id) }
        if let bot = value("ArmadaOpenWork") { return .work(botId: bot) }
        return nil
    }
}
