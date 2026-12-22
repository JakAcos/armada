import Foundation
import Observation
import UIKit

/// Holds the Rust core and the latest snapshots it published. Views read these and call commands;
/// everything about the server lives in the core.
@MainActor
@Observable
final class AppModel {
    private(set) var home: HomeSnapshot
    private(set) var threads: [String: ThreadSnapshot] = [:]
    /// Unsent text by thread, so leaving a chat does not lose it.
    var drafts: [String: String] = [:]
    @ObservationIgnored private let core: Core
    @ObservationIgnored private let events: CoreEvents
    @ObservationIgnored private var viewers: [String: Int] = [:]

    init() {
        let events = CoreEvents()
        let core = Core(
            listener: events,
            store: KeychainStore(),
            client: ClientInfo(deviceLabel: UIDevice.current.name)
        )
        self.events = events
        self.core = core
        self.home = core.home()
        events.model = self
    }

    fileprivate func refresh(home changed: Bool, threadIds: [String]) {
        if changed {
            let next = core.home()
            if next != home { home = next }
        }
        for id in threadIds where viewers[id, default: 0] > 0 {
            let next = core.thread(threadId: id)
            if next != threads[id] { threads[id] = next }
        }
    }

    // MARK: Commands

    func pair(link: String, host: String, code: String) {
        core.pair(link: link, host: host, code: code)
    }

    func dismissPairingError() {
        core.dismissPairingError()
    }

    func forget() {
        core.forget()
        threads.removeAll()
        drafts.removeAll()
    }

    func open(_ threadId: String) {
        viewers[threadId, default: 0] += 1
        if viewers[threadId] == 1 {
            core.openThread(threadId: threadId)
            threads[threadId] = core.thread(threadId: threadId)
        }
    }

    func close(_ threadId: String) {
        viewers[threadId, default: 0] -= 1
        if viewers[threadId, default: 0] <= 0 {
            viewers[threadId] = nil
            threads[threadId] = nil
            core.closeThread(threadId: threadId)
        }
    }

    func send(_ text: String, to threadId: String) {
        core.sendMessage(threadId: threadId, text: text)
    }

    func retry(itemId: String, in threadId: String) {
        core.retryMessage(threadId: threadId, itemId: itemId)
    }

    func stop(_ threadId: String) {
        core.stop(threadId: threadId)
    }

    func respond(threadId: String, requestId: String, approve: Bool) {
        core.respond(threadId: threadId, requestId: requestId, approve: approve)
    }

    func setForeground(_ foreground: Bool) {
        core.setForeground(foreground: foreground)
    }

    func retryNow() {
        core.retryNow()
    }

    func bot(id: String) -> BotRow? {
        home.bots.first { $0.id == id }
    }
}

/// The core calls this from its own threads; the model is only touched on the main actor.
private final class CoreEvents: CoreListener, @unchecked Sendable {
    weak var model: AppModel?

    func changed(home: Bool, threadIds: [String]) {
        Task { @MainActor [weak self] in
            self?.model?.refresh(home: home, threadIds: threadIds)
        }
    }
}
