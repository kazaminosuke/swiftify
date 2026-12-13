// SPDX-License-Identifier: GPL-3.0-or-later
import SwiftUI
import AVFoundation
import CryptoKit
import Network
import Darwin

@main
struct SwiftifyReceiver: App {
    @StateObject private var receiver = Receiver()

    var body: some Scene {
        WindowGroup {
            ScrollView {
                VStack(spacing: 22) {
                    Image(systemName: "hifispeaker.2.fill").font(.system(size: 56))
                        .accessibilityHidden(true)
                    Text("Swiftify Receiver").font(.largeTitle.bold())
                    Text(receiver.status)
                    PairingView(store: receiver.pairing, active: receiver.active,
                                connect: receiver.connect, disconnect: receiver.stop)
                }
                .multilineTextAlignment(.center)
                .frame(maxWidth: 500)
                .padding(28)
                .frame(maxWidth: .infinity)
            }
        }
    }
}

/// One authenticated peer; the invitation is held only until Disconnect.
/// Networking, received frame ordering and node control all run on the main queue.
// Network callbacks run on the main queue. Notification selectors dispatch
// to it before touching state; no audio render callback accesses this object.
private final class Receiver: NSObject, ObservableObject, @unchecked Sendable {
    @Published var status: LocalizedStringKey = "Not connected"
    @Published var active = false
    let pairing = PairingStore()
    private var invite: Invitation?
    private var link: NWConnection?
    private var serial: UInt64 = 0
    private var attempt: UInt64 = 0
    private var failures = 0
    private var clock = LinkClock()
    private var cipher: SymmetricKey?
    private var proofPrefix = Data()
    private var nonce = Data()
    private var deadline: Int64 = 0
    private var watch = ConnectionWatch()
    private var interrupted = false
    private var sends = Set<UInt64>()
    private let engine = AVAudioEngine()
    private let player = AVAudioPlayerNode()
    private var audioFormat: AVAudioFormat?

    override init() {
        super.init()
        engine.attach(player)
        NotificationCenter.default.addObserver(self, selector: #selector(audioChanged),
            name: AVAudioSession.interruptionNotification, object: nil)
        NotificationCenter.default.addObserver(self, selector: #selector(audioChanged),
            name: AVAudioSession.routeChangeNotification, object: nil)
    }

    @objc private func audioChanged(_ notification: Notification) {
        let interruption = (notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt)
            .flatMap(AVAudioSession.InterruptionType.init(rawValue:))
        let options = AVAudioSession.InterruptionOptions(rawValue:
            notification.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
        let route = (notification.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt)
            .flatMap(AVAudioSession.RouteChangeReason.init(rawValue:))
        DispatchQueue.main.async { [weak self] in
            guard let self, self.active else { return }
            if let interruption {
                self.interrupted = interruption == .began
                if !self.interrupted, !options.contains(.shouldResume) {
                    self.stop()
                    return
                }
            } else if route == .oldDeviceUnavailable {
                // Do not unexpectedly switch from headphones to a speaker.
                self.stop()
                return
            } else if route != .newDeviceAvailable && route != .routeConfigurationChange {
                // Our own setCategory(.playback) must not stop a fresh engine.
                return
            }
            self.flush()
            self.engine.stop()
            self.audioFormat = nil
        }
    }

    private var now: Int64 {
        Int64(AVAudioTime.seconds(forHostTime: mach_absolute_time()) * 1_000_000)
    }

    func connect(_ invitation: Invitation) {
        interrupted = false
        invite = invitation
        failures = 0
        active = true
        start()
    }

    func stop() {
        invite = nil
        active = false
        close()
        status = "Not connected"
    }

    private func close() {
        attempt &+= 1
        link?.cancel()
        link = nil
        cipher = nil
        proofPrefix = Data()
        nonce = Data()
        serial = 0
        clock = LinkClock()
        _ = watch.enter(.idle)
        sends.removeAll()
        flush()
        engine.stop()
        audioFormat = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func retry() {
        close()
        guard active else { return }
        failures += 1
        guard failures < 12 else {
            stop()
            status = "Could not connect. Verify the code and Wi-Fi."
            return
        }
        status = "Reconnecting…"
        let ticket = attempt
        let seconds = min(8, 1 << min(3, failures - 1))
        DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(seconds)) { [weak self] in
            guard let self, self.attempt == ticket, self.active else { return }
            self.start()
        }
    }

    private func enter(_ phase: ConnectionWatch.Phase) {
        guard let generation = watch.enter(phase) else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 7) { [weak self] in
            guard let self, self.watch.generation == generation else { return }
            self.retry()
        }
    }

    private func start() {
        guard let invite, let ip = IPv4Address(invite.host), let port = NWEndpoint.Port(rawValue: invite.port) else {
            stop()
            return
        }
        status = "Connecting…"
        attempt &+= 1
        let ticket = attempt
        let parameters = NWParameters.tcp
        parameters.requiredInterfaceType = .wifi
        let connection = NWConnection(host: .ipv4(ip), port: port, using: parameters)
        link = connection
        connection.stateUpdateHandler = { [weak self] state in
            guard let self, self.attempt == ticket else { return }
            switch state {
            case .waiting(_):
                // Keep the NWConnection alive while the system prompts. If
                // access is restored, the same connection can become ready.
                if case .localNetworkDenied? = self.link?.currentPath?.unsatisfiedReason {
                    self.enter(.permission)
                    self.status = "Allow Local Network access for Swiftify Receiver in Settings to connect."
                } else if self.watch.phase == .permission {
                    self.status = "Connecting…"
                    self.enter(.connecting)
                }
            case .preparing where self.watch.phase == .permission:
                // Permission was granted. A missing PC must now time out
                // normally, even if the connection never becomes ready.
                self.status = "Connecting…"
                self.enter(.connecting)
            case .ready:
                self.status = "Connecting…"
                self.enter(.handshake)
                self.read(20) { [weak self] hello in self?.begin(hello) }
            case .failed, .cancelled:
                self.retry()
            default: break
            }
        }
        enter(.connecting)
        connection.start(queue: .main)
    }

    private func read(_ length: Int, completion: @escaping @Sendable (Data) -> Void) {
        let ticket = attempt
        link?.receive(minimumIncompleteLength: length, maximumLength: length) { [weak self] data, _, ended, error in
            guard let self, self.attempt == ticket else { return }
            guard let data, data.count == length, error == nil, !ended else {
                self.retry()
                return
            }
            completion(data)
        }
    }

    private func begin(_ hello: Data) {
        guard let invite, hello.prefix(4) == Data("SS01".utf8) else { retry(); return }
        nonce = SymmetricKey(size: .bits128).withUnsafeBytes { Data($0) }
        let key = SymmetricKey(data: invite.secret)
        let derivation = Data("audio".utf8) + hello + nonce
        cipher = SymmetricKey(data: Data(HMAC<SHA256>.authenticationCode(for: derivation, using: key)))
        proofPrefix = Data("ping".utf8) + hello
        deadline = now + 5_000_000
        ping()
        receiveRecord()
    }

    private func ping() {
        guard let invite, let link, now < deadline, sends.count < 6 else { retry(); return }
        let stamp = UInt64(now)
        sends.insert(stamp)
        var payload = nonce + Data.big(stamp)
        let auth = HMAC<SHA256>.authenticationCode(for: proofPrefix + payload, using: SymmetricKey(data: invite.secret))
        payload.append(contentsOf: auth)
        let ticket = attempt
        link.send(content: payload, completion: .contentProcessed { [weak self] error in
            guard let self, self.attempt == ticket, error != nil else { return }
            self.retry()
        })
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in
            guard let self, self.attempt == ticket else { return }
            self.ping()
        }
    }

    private func receiveRecord() {
        read(2) { [weak self] header in
            guard let self else { return }
            let size = Int(header.number(UInt16.self))
            guard (17...4125).contains(size) else { self.retry(); return }
            self.read(size) { [weak self] record in
                guard let self, let cipher = self.cipher, self.serial < UInt64.max else { return }
                do {
                    let iv = Data(repeating: 0, count: 4) + Data.big(self.serial)
                    let box = try AES.GCM.SealedBox(combined: iv + record)
                    let data = try AES.GCM.open(box, using: cipher)
                    self.serial += 1
                    try self.handle(data)
                    self.receiveRecord()
                } catch { self.retry() }
            }
        }
    }

    private enum Failure: Error { case invalid }

    private func handle(_ data: Data) throws {
        switch data.first {
        case 83 where data.count == 17: // S
            let echoed = data.number(UInt64.self, at: 1)
            let server = data.number(UInt64.self, at: 9)
            guard sends.remove(echoed) != nil, server < UInt64(Int64.max / 2) else { throw Failure.invalid }
            deadline = now + 5_000_000
            clock.observe(sent: Int64(echoed), arrived: now, server: Int64(server))
            if watch.phase != .streaming, clock.offset != nil {
                enter(.streaming)
                failures = 0
                status = "Connected"
                if let invite { pairing.authenticated(invite) }
            }
        case 70 where data.count == 1: // F
            flush()
        case 80 where data.count > 13 && (data.count - 13) % 8 == 0: // P
            guard watch.phase == .streaming && !interrupted else { return }
            try play(data)
        default: throw Failure.invalid
        }
    }

    private func flush() {
        player.stop()
        clock.flush()
    }

    private func play(_ data: Data) throws {
        let stamp = data.number(UInt64.self, at: 1)
        let rate = Int(data.number(UInt32.self, at: 9))
        let frames = (data.count - 13) / 8
        guard (8_000...384_000).contains(rate), stamp < UInt64(Int64.max / 2) else { throw Failure.invalid }
        if audioFormat?.sampleRate != Double(rate) || !engine.isRunning {
            flush()
            engine.stop()
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.playback)
            try session.setActive(true)
            guard let format = AVAudioFormat(standardFormatWithSampleRate: Double(rate), channels: 2)
                else { throw Failure.invalid }
            engine.disconnectNodeOutput(player)
            engine.connect(player, to: engine.mainMixerNode, format: format)
            try engine.start()
            audioFormat = format
        }
        guard let format = audioFormat,
              let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames)),
              let channels = buffer.floatChannelData else { throw Failure.invalid }
        buffer.frameLength = AVAudioFrameCount(frames)
        data.withUnsafeBytes { raw in
            for i in 0 ..< (2 * frames) {
                let bits = raw.loadUnaligned(fromByteOffset: 13 + 4 * i, as: UInt32.self)
                let sample = Float(bitPattern: UInt32(littleEndian: bits))
                channels[i % 2][i / 2] = sample.isFinite ? sample : 0
            }
        }
        let latency = Int64(engine.outputNode.presentationLatency * 1_000_000)
        switch clock.schedule(serverDue: Int64(stamp), now: now, outputLatency: latency, frames: frames, rate: rate) {
        case .discard: return
        case .append: player.scheduleBuffer(buffer, completionHandler: nil)
        case .start(let micros):
            player.stop()
            player.scheduleBuffer(buffer, completionHandler: nil)
            player.play(at: AVAudioTime(hostTime: AVAudioTime.hostTime(forSeconds: Double(micros) / 1_000_000)))
        }
    }
}
