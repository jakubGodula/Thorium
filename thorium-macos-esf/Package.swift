// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "ThoriumESF",
    platforms: [.macOS(.v13)],
    targets: [
        .executableTarget(
            name: "ThoriumESF",
            linkerSettings: [
                .unsafeFlags(["-lEndpointSecurity"])
            ]
        )
    ]
)

