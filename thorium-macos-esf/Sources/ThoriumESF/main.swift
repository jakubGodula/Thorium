import Foundation
import EndpointSecurity
import CryptoKit

// Local Unix domain socket exposed by `thorium-agent` (`MacOsEngine`)
let esfSocketPath = "/var/run/thorium/esf.sock"

func sha256Hex(ofPath path: String) -> String? {
    guard let data = FileManager.default.contents(atPath: path) else { return nil }
    let digest = SHA256.hash(data: data)
    return digest.map { String(format: "%02x", $0) }.joined()
}

func queryAgentVerdict(sha256Hex: String) -> Bool {
    let fd = socket(AF_UNIX, SOCK_STREAM, 0)
    guard fd >= 0 else { return false }
    defer { close(fd) }

    var addr = sockaddr_un()
    addr.sun_family = sa_family_t(AF_UNIX)
    _ = withUnsafeMutablePointer(to: &addr.sun_path.0) { ptr in
        esfSocketPath.withCString { strncpy(ptr, $0, 103) }
    }

    let len = socklen_t(MemoryLayout<sockaddr_un>.size)
    let rc = withUnsafePointer(to: &addr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            connect(fd, $0, len)
        }
    }
    guard rc == 0 else { return false }

    let req = "\(sha256Hex)\n"
    _ = req.withCString { write(fd, $0, strlen($0)) }

    var buf = [UInt8](repeating: 0, count: 16)
    let n = read(fd, &buf, buf.count)
    guard n > 0 else { return false }
    let resp = String(bytes: buf.prefix(n), encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines)
    return resp == "DENY"
}

var client: OpaquePointer?
let result = es_new_client(&client) { client, message in
    switch message.pointee.event_type {
    case ES_EVENT_TYPE_AUTH_EXEC:
        let exec = message.pointee.event.exec
        let pathToken = exec.target.pointee.executable.pointee.path
        let path = String(cString: pathToken.data)
        var deny = false
        if let hash = sha256Hex(ofPath: path) {
            deny = queryAgentVerdict(sha256Hex: hash)
        }
        es_respond_auth_result(
            client,
            message,
            deny ? ES_AUTH_RESULT_DENY : ES_AUTH_RESULT_ALLOW,
            false
        )
    default:
        break
    }
}

guard result == ES_NEW_CLIENT_RESULT_SUCCESS, let esClient = client else {
    fputs("Failed to create EndpointSecurity client (check entitlements / SIP): \(result.rawValue)\n", stderr)
    exit(1)
}

var events = [ES_EVENT_TYPE_AUTH_EXEC]
es_subscribe(esClient, &events, UInt32(events.count))
dispatchMain()

