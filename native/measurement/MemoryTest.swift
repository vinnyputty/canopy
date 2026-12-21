import Darwin
import Foundation

@main
struct MemoryTest {
  static func main() throws {
    let child = Process()
    child.executableURL = URL(fileURLWithPath: "/bin/sleep")
    child.arguments = ["1"]
    try child.run()
    defer { child.waitUntilExit() }
    let sample = try residentBytes(root: getpid())
    precondition((sample[String(getpid())] ?? 0) > 0, "root RSS missing")
    precondition((sample[String(child.processIdentifier)] ?? 0) > 0, "child RSS missing")
    let leaf = try residentBytes(root: child.processIdentifier)
    precondition(leaf.count == 1, "leaf contains unexpected processes")
    child.waitUntilExit()
    do {
      _ = try residentBytes(root: child.processIdentifier)
      fatalError("exited root accepted")
    } catch is ResidentMemoryError {}
    do {
      _ = try residentBytes(root: 0)
      fatalError("invalid root accepted")
    } catch is ResidentMemoryError {}
    print("memory tests passed: root, owned child, leaf, exited root, invalid root")
  }
}
