import SwiftUI

struct PairView: View {
    @Environment(AppModel.self) private var model
    @State private var link = ""
    @State private var host = ""
    @State private var code = ""
    @State private var typeIt = false

    var body: some View {
        let pairing = model.home.pairing
        let working = pairing == .working
        Form {
            Section {
                VStack(alignment: .leading, spacing: 8) {
                    Image(systemName: "sailboat.fill")
                        .font(.largeTitle)
                        .foregroundStyle(Color.accentColor)
                        .accessibilityHidden(true)
                    Text("Connect to your server")
                        .font(.title2.bold())
                    Text("In T3 Code on your computer, open Settings, then Sharing & access, and create a pairing link.")
                        .foregroundStyle(.secondary)
                }
                .padding(.vertical, 6)
            }
            if typeIt {
                Section("Server") {
                    TextField("Address, such as 100.64.0.1:3773", text: $host)
                        .textContentType(.URL)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    TextField("Pairing code", text: $code)
                        .textInputAutocapitalization(.characters)
                        .autocorrectionDisabled()
                        .font(.body.monospaced())
                }
            } else {
                Section {
                    TextField("Pairing link", text: $link, axis: .vertical)
                        .lineLimit(1...4)
                        .textContentType(.URL)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    PasteButton(payloadType: String.self) { strings in
                        if let first = strings.first { link = first }
                    }
                } header: {
                    Text("Pairing link")
                }
            }
            if case .failed(let message) = pairing {
                Section {
                    Label(message, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                }
            }
            Section {
                Button {
                    model.pair(link: typeIt ? "" : link, host: typeIt ? host : "", code: typeIt ? code : "")
                } label: {
                    HStack {
                        Spacer()
                        if working { ProgressView().padding(.trailing, 6) }
                        Text(working ? "Connecting" : "Connect").bold()
                        Spacer()
                    }
                }
                .alignmentGuide(.listRowSeparatorLeading) { _ in 0 }
                .disabled(working || (typeIt ? host.isEmpty || code.isEmpty : link.isEmpty))
                Button(typeIt ? "Paste a link instead" : "Type the address and code instead") {
                    typeIt.toggle()
                }
                .font(.subheadline)
            }
        }
        .navigationTitle("Armada")
    }
}
