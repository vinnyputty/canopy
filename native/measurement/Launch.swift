import AppKit

/// Opens packaged apps on empty profiles and measures the first window and resident memory.
struct Launch {
  let windowMs: Double
  let idleMiB: Double
  let peakMiB: Double
  let idleProcesses: Int
}

struct Failure: Error, CustomStringConvertible {
  let description: String
  init(_ message: String) { description = message }
}

func milliseconds() -> Double { Double(DispatchTime.now().uptimeNanoseconds) / 1e6 }

func hasWindow(_ pid: Int32) -> Bool {
  let windows =
    CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
    as? [[String: Any]] ?? []
  return windows.contains { window in
    guard window[kCGWindowOwnerPID as String] as? Int32 == pid,
      window[kCGWindowLayer as String] as? Int == 0,
      window[kCGWindowAlpha as String] as? Double ?? 1 > 0,
      let bounds = window[kCGWindowBounds as String] as? NSDictionary,
      let size = CGRect(dictionaryRepresentation: bounds)?.size
    else { return false }
    return size.width >= 300 && size.height >= 200
  }
}

func quit(_ process: Process) throws {
  _ = NSRunningApplication(processIdentifier: process.processIdentifier)?.terminate()
  let deadline = milliseconds() + 10000
  while process.isRunning && milliseconds() < deadline { usleep(50000) }
  guard process.isRunning else { return }
  process.terminate()
  throw Failure("pid \(process.processIdentifier) did not quit when asked")
}

func launch(_ app: URL) throws -> Launch {
  guard let executable = Bundle(url: app)?.executableURL else {
    throw Failure("\(app.path) is not an app")
  }
  let files = FileManager.default
  let profile = files.temporaryDirectory.appendingPathComponent("canopy-launch-" + UUID().uuidString)
  try files.createDirectory(at: profile, withIntermediateDirectories: false)
  defer { try? files.removeItem(at: profile) }
  let process = Process()
  process.executableURL = executable
  var environment = ProcessInfo.processInfo.environment
  for name in ["ELECTRON_RUN_AS_NODE", "NODE_OPTIONS"] { environment.removeValue(forKey: name) }
  environment["CANOPY_USER_DATA"] = profile.path
  process.environment = environment
  process.standardOutput = FileHandle.nullDevice
  process.standardError = FileHandle.nullDevice
  let start = milliseconds()
  try process.run()
  do {
    var peak: UInt64 = 0
    var windowMs: Double?
    var nextSample = start
    while windowMs == nil {
      guard process.isRunning else { throw Failure("\(app.lastPathComponent) exited early") }
      guard milliseconds() - start < 20000 else { throw Failure("No window after 20 seconds") }
      if hasWindow(process.processIdentifier) { windowMs = milliseconds() - start }
      if milliseconds() >= nextSample {
        peak = max(peak, try residentBytes(root: process.processIdentifier).values.reduce(0, +))
        nextSample += 100
      }
      usleep(2000)
    }
    let idleAt = milliseconds() + 10000
    var last = [String: UInt64]()
    while milliseconds() < idleAt {
      usleep(100000)
      last = try residentBytes(root: process.processIdentifier)
      peak = max(peak, last.values.reduce(0, +))
    }
    try quit(process)
    return Launch(
      windowMs: windowMs!, idleMiB: Double(last.values.reduce(0, +)) / 1_048_576,
      peakMiB: Double(peak) / 1_048_576, idleProcesses: last.count)
  } catch {
    if process.isRunning { try? quit(process) }
    throw error
  }
}

func summary(_ values: [Double]) -> String {
  let sorted = values.sorted()
  return String(format: "%.1f (%.1f–%.1f)", sorted[sorted.count / 2], sorted[0], sorted.last!)
}

@main struct Measure {
  static func main() {
    let apps = CommandLine.arguments.dropFirst().map { URL(fileURLWithPath: $0) }
    let session = CGSessionCopyCurrentDictionary() as? [String: Any]
    guard !apps.isEmpty, session != nil, session?["CGSSessionScreenIsLocked"] as? Bool != true
    else {
      fputs("Expected one or more apps and an unlocked desktop\n", stderr)
      exit(1)
    }
    var results = [URL: [Launch]]()
    do {
      for round in 0...7 {
        for app in round % 2 == 0 ? apps : apps.reversed() {
          let result = try launch(app)
          print(
            String(
              format: "%@ %@: window %.1f ms, idle %.1f MiB, peak %.1f MiB, %d processes",
              app.lastPathComponent, round == 0 ? "warmup" : "run \(round)", result.windowMs,
              result.idleMiB, result.peakMiB, result.idleProcesses))
          if round > 0 { results[app, default: []].append(result) }
        }
      }
    } catch {
      fputs("Launch measurement failed: \(error)\n", stderr)
      exit(1)
    }
    print("Median and range of 7 runs")
    for app in apps {
      let runs = results[app]!
      print(
        "\(app.lastPathComponent): window \(summary(runs.map(\.windowMs))) ms, "
          + "idle \(summary(runs.map(\.idleMiB))) MiB, peak \(summary(runs.map(\.peakMiB))) MiB")
    }
  }
}
