import SwiftUI

/// The threads a bot started, newest first.
struct WorkThreadsView: View {
    let botId: String
    @Environment(AppModel.self) private var model

    var body: some View {
        let bot = model.bot(id: botId)
        List {
            if let bot, !bot.work.isEmpty {
                ForEach(bot.work, id: \.id) { row in
                    NavigationLink(value: Route.thread(row.id)) {
                        ThreadRowView(row: row, showProject: true)
                    }
                }
            } else {
                ContentUnavailableView(
                    "No work threads",
                    systemImage: "square.stack.3d.up",
                    description: Text("Threads \(bot?.name ?? "the bot") starts for bigger jobs show up here.")
                )
                .listRowBackground(Color.clear)
            }
        }
        .navigationTitle("\(bot?.name ?? "Bot") work")
        .navigationBarTitleDisplayMode(.inline)
    }
}
