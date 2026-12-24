import AppKit
import ScreenCaptureKit
import VideoToolbox
import Vision

final class Frames: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
  let queue = DispatchQueue(label: "review.frames")
  private var pending = [(CGImage, Double, Double)]()
  private var failure: Failure?

  func next() throws -> (CGImage, Double, Double)? {
    try queue.sync {
      if let failure { throw failure }
      return pending.isEmpty ? nil : pending.removeFirst()
    }
  }

  func stream(_ stream: SCStream, didStopWithError error: Error) {
    queue.async { self.failure = Failure("Window stream stopped: " + error.localizedDescription) }
  }

  func stream(
    _ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType
  ) {
    let arrival = milliseconds()
    guard
      let records = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false)
        as? [[SCStreamFrameInfo: Any]], let metadata = records.first,
      let time = metadata[.displayTime] as? UInt64, let buffer = sample.imageBuffer,
      let status = metadata[.status] as? Int,
      status == SCFrameStatus.complete.rawValue || status == SCFrameStatus.started.rawValue
    else { return }
    var cg: CGImage?
    guard VTCreateCGImageFromCVPixelBuffer(buffer, options: nil, imageOut: &cg) == 0, let cg else {
      failure = Failure("Cannot convert window frame")
      return
    }
    var scale = mach_timebase_info_data_t()
    mach_timebase_info(&scale)
    // Release the stream buffer before retaining a frame for post-quit verification.
    guard
      let ctx = CGContext(
        data: nil, width: cg.width, height: cg.height, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else {
      failure = Failure("Cannot allocate review frame")
      return
    }
    ctx.draw(cg, in: CGRect(x: 0, y: 0, width: cg.width, height: cg.height))
    guard let copy = ctx.makeImage() else {
      failure = Failure("Cannot preserve review frame")
      return
    }
    pending.append((copy, Double(time) * Double(scale.numer) / Double(scale.denom) / 1e6, arrival))
  }
}

struct Failure: Error, CustomStringConvertible {
  let description: String
  init(_ message: String) { description = message }
}
func milliseconds() -> Double { Double(DispatchTime.now().uptimeNanoseconds) / 1e6 }
func pause(_ ms: Int) async throws { try await Task.sleep(nanoseconds: UInt64(ms) * 1_000_000) }

struct Sample: Codable {
  let ms: Double
  let phase: String
  let rss: [String: UInt64]
}

final class Sampler: @unchecked Sendable {
  let queue = DispatchQueue(label: "review.memory")
  let start: Double
  let pid: Int32
  var timer: DispatchSourceTimer?
  var samples = [Sample]()
  var failure: Error?
  init(_ start: Double, _ pid: Int32) {
    self.start = start
    self.pid = pid
  }
  func record(_ phase: String) {
    do {
      samples.append(
        Sample(ms: milliseconds() - start, phase: phase, rss: try residentBytes(root: pid)))
    } catch { if failure == nil { failure = error } }
  }
  func begin() {
    let t = DispatchSource.makeTimerSource(queue: queue)
    timer = t
    t.schedule(deadline: .now() + 0.25, repeating: .milliseconds(250))
    t.setEventHandler { [weak self] in self?.record("interval") }
    queue.sync { record("launch") }
    t.resume()
  }
  func stop() -> [Sample] {
    timer?.cancel()
    return queue.sync { samples }
  }
}

struct FrameObservation: Codable {
  let displayMs: Double
  let receivedMs: Double
  let originSelected: Bool
  let targetSelected: Bool
  let afterInput: Bool
  var searchMatched: Bool?
}

struct ResultLog: Codable {
  var interactions = [Interaction]()
  var searchInputMs: Double?
  var searchDisplayMs: Double?
  var searchDeliveryMs: Double?
  var hitRetries = 0
  var firstDisplayMs: Double?
  var deliveryMs: Double?
  var processStartedMs: Double?
  var frames = [FrameObservation]()
  var activationRequests = 0
  var windowQueries = 0
  var pid: Int32?
  var windowMs: Double?
  var inputMs: Double?
  var startupMs: Double?
  var samples = [Sample]()
  var error: String?
  var visible = [String]()
  var closed = false
  var profileRemoved = false
}

// Coordinates are in window points for the verified 1000-point-wide fixture.
// Only click when the active row stripe is present and the target is unselected.
struct Layout {
  let electron: Bool
  let large: Bool
  let interactions: Bool
  var height: Int { electron ? 650 : 682 }
  var stripe: Int { electron ? 181 : 1 }
  var rowHeight: Int { electron ? 30 : 40 }
  var origin: Int { large ? (electron ? 316 : 147) : (electron ? 351 : 267) }
  var target: Int { large ? (electron ? 346 : 187) : (electron ? 321 : 227) }
  var clickX: Int { electron ? 478 : 288 }
  func selected(_ frame: CGImage, _ y: Int) -> Bool {
    guard let patch = frame.cropping(to: CGRect(x: stripe, y: y - 4, width: 1, height: 8)) else {
      return false
    }
    var rgba = [UInt8](repeating: 0, count: 4)
    let ok = rgba.withUnsafeMutableBytes { buf -> Bool in
      guard
        let ctx = CGContext(
          data: buf.baseAddress, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
          space: CGColorSpace(name: CGColorSpace.sRGB)!,
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
      else { return false }
      ctx.draw(patch, in: CGRect(x: 0, y: 0, width: 1, height: 1))
      return true
    }
    let colors = electron ? [[101, 152, 209], [76, 130, 195]] : [[103, 160, 223]]
    return ok
      && colors.contains { color in (0..<3).allSatisfy { abs(Int(rgba[$0]) - color[$0]) < 30 } }
  }
  // A search adds a line with the number of matches above the native tree.
  var matchY: Int { electron ? 412 : 258 }
  func searchRows(_ image: CGImage, y: Int? = nil) throws -> Data {
    let rect = CGRect(
      x: electron ? 290 : 65, y: (y ?? matchY) - 12, width: electron ? 275 : 290,
      height: rowHeight + 24)
    guard let crop = image.cropping(to: rect),
      let context = CGContext(
        data: nil, width: crop.width, height: crop.height, bitsPerComponent: 8,
        bytesPerRow: crop.width * 4, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue), let pixels = context.data
    else { throw Failure("Missing search rows") }
    context.draw(crop, in: CGRect(origin: .zero, size: rect.size))
    return Data(bytes: pixels, count: context.bytesPerRow * context.height)
  }
  func validate(_ image: CGImage, y: Int, key: String, title: String) throws -> String {
    // The gutter connector can merge into the key in small text. Retry without it.
    let crops = electron ? [(225, 438)] : (large ? [(34, 530), (65, 410), (70, 300)] : [(34, 530)])
    var readings = [String]()
    for (x, width) in crops {
      guard let row = image.cropping(to: CGRect(x: x, y: y - 15, width: width, height: 30))
      else { throw Failure("Missing row for " + key) }
      for scale in [1, 2] {
        let text = try recognize(row, scale: scale)
        let keyMatches =
          large
          ? text.range(of: "#" + key + "(?![0-9])", options: .regularExpression) != nil
          : text.contains(key)
        if keyMatches && text.localizedCaseInsensitiveContains(title) { return text }
        readings.append(text)
      }
    }
    throw Failure("Expected " + key + " " + title + ", read " + readings.joined(separator: " / "))
  }
  func recognize(_ source: CGImage, scale: Int) throws -> String {
    var row = source
    if scale > 1 {
      let width = source.width * scale
      let height = source.height * scale
      guard
        let ctx = CGContext(
          data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
          space: CGColorSpaceCreateDeviceRGB(),
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
      else { throw Failure("Cannot scale row") }
      ctx.interpolationQuality = .high
      ctx.draw(source, in: CGRect(x: 0, y: 0, width: width, height: height))
      guard let image = ctx.makeImage() else { throw Failure("Cannot read scaled row") }
      row = image
    }
    let request = VNRecognizeTextRequest()
    // Pin the recognizer that was tried with both fixtures on the review Mac.
    request.revision = 2
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = false
    // Other apps can keep the Neural Engine's compiler busy for minutes.
    for (stage, devices) in try request.supportedComputeStageDevices {
      request.setComputeDevice(
        devices.first { if case .cpu = $0 { true } else { false } }, for: stage)
    }
    try VNImageRequestHandler(cgImage: row).perform([request])
    return (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }.joined(
      separator: " ")
  }
}

func hitTest(_ point: CGPoint, _ win: SCWindow, _ pid: pid_t) -> Bool {
  guard
    let windows = CGWindowListCopyWindowInfo(
      [.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]],
    let hit = windows.first(where: { item in
      guard item["kCGWindowLayer"] as? Int == 0, (item["kCGWindowAlpha"] as? Double ?? 1) > 0,
        let rect = item["kCGWindowBounds"] as? NSDictionary
      else { return false }
      return CGRect(dictionaryRepresentation: rect)?.contains(point) == true
    }), hit["kCGWindowNumber"] as? UInt32 == win.windowID,
    hit["kCGWindowOwnerPID"] as? Int32 == pid
  else { return false }
  return NSRunningApplication(processIdentifier: pid)?.isActive == true
}

func click(_ point: CGPoint) throws {
  for type in [CGEventType.leftMouseDown, .leftMouseUp] {
    guard
      let event = CGEvent(
        mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: .left)
    else { throw Failure("Cannot create selection event") }
    event.setIntegerValueField(.mouseEventClickState, value: 1)
    event.post(tap: .cghidEventTap)
  }
}

@MainActor
func search(
  _ pid: pid_t, _ win: SCWindow, _ layout: Layout, _ frames: Frames, _ start: Double,
  _ sampler: Sampler, _ log: inout ResultLog
) async throws -> CGImage {
  let point = CGPoint(
    x: win.frame.minX + (layout.electron ? 420 : 875),
    y: win.frame.minY + (layout.electron ? 160 : 55))
  try await pause(250)
  guard hitTest(point, win, pid) else { throw Failure("Search window hit test failed") }
  try click(point)
  try await pause(120)
  let keys: [CGKeyCode] = [15, 14, 5, 34, 31, 45, 49, 20]  // region 3
  var before: Data?
  for (index, code) in keys.enumerated() {
    guard NSRunningApplication(processIdentifier: pid)?.isActive == true else {
      throw Failure("Review lost focus before search")
    }
    while let (frame, _, _) = try frames.next() { before = try layout.searchRows(frame) }
    if index == keys.count - 1 {
      sampler.queue.sync { sampler.record("search input") }
      log.searchInputMs = milliseconds() - start
    }
    for down in [true, false] {
      guard
        let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
      else { throw Failure("Cannot create search event") }
      event.flags = []
      event.postToPid(pid)
    }
    if index < keys.count - 1 { try await pause(index == keys.count - 2 ? 600 : 80) }
  }
  let input = log.searchInputMs!
  // Match the final two result rows against captured pixels. OCR runs only after shutdown.
  var evidence = [(Data, FrameObservation)]()
  var last: CGImage?
  while milliseconds() - start - input < 1500 {
    guard let (frame, display, arrival) = try frames.next() else {
      try await pause(2)
      continue
    }
    guard display - start >= input else { continue }
    last = frame
    let pixels = try layout.searchRows(frame)
    if evidence.last?.0 != pixels {
      evidence.append(
        (
          pixels,
          FrameObservation(
            displayMs: display - start, receivedMs: arrival - start,
            originSelected: layout.selected(frame, layout.origin),
            targetSelected: layout.selected(frame, layout.target), afterInput: true)
        ))
      sampler.queue.sync { sampler.record("search frame") }
    }
  }
  guard let last, let final = evidence.last,
    let index = evidence.firstIndex(where: { $0.0 == final.0 })
  else { throw Failure("No search frame") }
  guard let before, before != final.0 else { throw Failure("Search rows did not change") }
  evidence[index].1.searchMatched = true
  log.frames += evidence.map { $0.1 }
  log.searchDisplayMs = evidence[index].1.displayMs
  log.searchDeliveryMs = evidence[index].1.receivedMs
  return last

}

struct Interaction: Codable {
  let action: String
  let inputMs: Double
  let displayMs: Double
  let receivedMs: Double
  var visible = ""
}

@MainActor
func exercise(
  _ pid: pid_t, _ win: SCWindow, _ layout: Layout, _ frames: Frames, _ start: Double,
  _ sampler: Sampler, _ log: inout ResultLog
) async throws -> [CGImage] {
  var images = [CGImage]()
  let electron = layout.electron
  let toggle = CGPoint(x: electron ? 238 : 42, y: layout.target)
  let steps: [(String, CGPoint)] = [
    ("clear", CGPoint(x: electron ? 620 : 973, y: electron ? 160 : 57)),
    ("collapse", toggle), ("expand", toggle),
    ("refresh", CGPoint(x: electron ? 660 : 951, y: electron ? 110 : 665)),
    ("scroll", CGPoint(x: 485, y: 495)),
  ]
  var previous: Data?
  for (action, offset) in steps {
    let point = CGPoint(x: win.frame.minX + offset.x, y: win.frame.minY + offset.y)
    guard hitTest(point, win, pid) else { throw Failure(action + " window hit test failed") }
    if action == "scroll" {
      guard
        let event = CGEvent(
          mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: point,
          mouseButton: .left)
      else { throw Failure("Cannot position scroll input") }
      event.post(tap: .cghidEventTap)
      try await pause(150)
      guard hitTest(point, win, pid) else { throw Failure("Lost scroll target") }
    }
    while try frames.next() != nil {}
    sampler.queue.sync { sampler.record(action + " input") }
    let input = milliseconds() - start
    if action == "scroll" {
      guard
        let event = CGEvent(
          scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: Int32(-3 * layout.rowHeight),
          wheel2: 0, wheel3: 0)
      else { throw Failure("Cannot create scroll input") }
      event.location = point
      event.post(tap: .cghidEventTap)
    } else {
      try click(point)
    }
    var changes = [(Data, Interaction)]()
    var last: CGImage?
    while milliseconds() - start - input < (action == "refresh" ? 1800 : 850) {
      guard let (image, display, arrival) = try frames.next() else {
        try await pause(2)
        continue
      }
      guard display - start >= input else { continue }
      let pixels = try layout.searchRows(image, y: layout.target + layout.rowHeight)
      if changes.last?.0 != pixels {
        changes.append(
          (
            pixels,
            Interaction(
              action: action, inputMs: input, displayMs: display - start,
              receivedMs: arrival - start)
          ))
        sampler.queue.sync { sampler.record(action + " frame") }
      }
      last = image
    }
    guard let last, let final = changes.last, let match = changes.first(where: { $0.0 == final.0 })
    else { throw Failure(action + " missing frame") }
    if action != "clear" {
      guard previous != final.0 else { throw Failure(action + " did not change the visible rows") }
      log.interactions.append(match.1)
    }
    previous = final.0
    images.append(last)
  }
  return images
}

@MainActor
func observe(
  _ process: Process, _ layout: Layout, _ start: Double, _ sampler: Sampler, _ log: inout ResultLog
) async throws -> (CGImage, CGImage, CGImage?, [CGImage]) {
  let pid = process.processIdentifier
  var before: CGImage?
  var window: SCWindow?
  let frames = Frames()
  var stream: SCStream?
  var current: (CGImage, Double, Double)?
  defer { stream?.stopCapture(completionHandler: nil) }
  let config = SCStreamConfiguration()
  config.minimumFrameInterval = CMTime(value: 1, timescale: 120)
  config.pixelFormat = kCVPixelFormatType_32BGRA
  config.queueDepth = 5
  config.showsCursor = false
  config.width = 1000
  config.height = layout.height
  config.ignoreShadowsSingleWindow = true
  config.scalesToFit = true
  while milliseconds() - start < 12000 {
    guard process.isRunning else { throw Failure("App exited before responding") }
    if window == nil {
      log.windowQueries += 1
      let content = try await SCShareableContent.excludingDesktopWindows(
        true, onScreenWindowsOnly: true)
      window = content.windows.first {
        $0.owningApplication?.processID == pid && $0.windowLayer == 0 && $0.frame.width == 1000
          && $0.frame.height == CGFloat(layout.height)
      }
      if window != nil {
        log.windowMs = milliseconds() - start
        sampler.queue.sync { sampler.record("window") }
      }
    }
    guard let win = window else {
      try await pause(15)
      continue
    }
    if stream == nil {
      let capture = SCStream(
        filter: SCContentFilter(desktopIndependentWindow: win), configuration: config,
        delegate: frames
      )
      try capture.addStreamOutput(frames, type: .screen, sampleHandlerQueue: frames.queue)
      stream = capture
      try await capture.startCapture()
    }
    let next = try frames.next()
    if let next { current = next }
    guard let (frame, display, arrival) = current else {
      try await pause(2)
      continue
    }
    let displayMs = display - start
    let receivedMs = arrival - start
    if let input = log.inputMs, displayMs < input {
      current = nil
      continue
    }
    let old = layout.selected(frame, layout.origin)
    let new = layout.selected(frame, layout.target)
    if next != nil {
      log.frames.append(
        FrameObservation(
          displayMs: displayMs, receivedMs: receivedMs,
          originSelected: old, targetSelected: new, afterInput: before != nil))
    }
    if let initial = before {
      // The native detail pane extends the new stripe through the old row position.
      if new && (!layout.electron || !old) {
        log.startupMs = displayMs
        log.deliveryMs = arrival - start
        sampler.queue.sync { sampler.record("response") }
        let result =
          layout.large ? try await search(pid, win, layout, frames, start, sampler, &log) : nil
        let extra =
          layout.interactions
          ? try await exercise(pid, win, layout, frames, start, sampler, &log) : []
        return (initial, frame, result, extra)
      }
    } else if old && !new {
      if log.firstDisplayMs == nil { log.firstDisplayMs = display - start }
      guard let app = NSRunningApplication(processIdentifier: pid) else {
        throw Failure("App disappeared")
      }
      if !app.isActive {
        log.activationRequests += 1
        app.activate(options: [])
        try await pause(15)
        continue
      }
      let point = CGPoint(
        x: win.frame.minX + CGFloat(layout.clickX), y: win.frame.minY + CGFloat(layout.target))
      guard hitTest(point, win, pid) else {
        log.hitRetries += 1
        guard log.hitRetries <= 30 else { throw Failure("Window hit test failed") }
        try await pause(25)
        continue
      }
      before = frame
      sampler.queue.sync { sampler.record("input") }
      log.inputMs = milliseconds() - start
      try click(point)
    }
    current = nil
  }
  throw Failure(
    log.windowMs == nil
      ? "No matching review window"
      : before == nil ? "Initial selection not detected" : "Selection did not move to target")
}

@main struct Probe {
  @MainActor static func main() async {
    let args = CommandLine.arguments
    guard
      [[], ["--large-tree"], ["--large-tree", "--interactions"]].contains(Array(args.dropFirst(4)))
        && args.count >= 4,
      !(ProcessInfo.processInfo.environment["CANOPY_DESKTOP_TOKEN"] ?? "").isEmpty
    else {
      fputs("Expected approved desktop, bundle, temporary directory and output\n", stderr)
      exit(1)
    }
    NSApplication.shared.setActivationPolicy(.prohibited)
    _ = CGMainDisplayID()
    let bundle = URL(fileURLWithPath: args[1])
    let temp = URL(fileURLWithPath: args[2])
    let output = URL(fileURLWithPath: args[3])
    let layout = Layout(
      electron: bundle.lastPathComponent == "Canopy Electron Review.app", large: args.count >= 5,
      interactions: args.count == 6)
    let id = "dev.local.canopy-" + (layout.electron ? "electron" : "native") + "-review"
    let process = Process()
    let deadline = DispatchTime.now() + 65
    var log = ResultLog()
    var sampler: Sampler?
    var images: (CGImage, CGImage, CGImage?, [CGImage])?
    do {
      guard let session = CGSessionCopyCurrentDictionary() as? [String: Any],
        session["CGSSessionScreenIsLocked"] as? Bool != true
      else { throw Failure("Desktop locked or unavailable") }
      guard AXIsProcessTrusted(), CGPreflightScreenCaptureAccess() else {
        throw Failure("Accessibility and window capture permission required")
      }
      guard Bundle(url: bundle)?.bundleIdentifier == id,
        ["dev.local.canopy-electron-review", "dev.local.canopy-native-review"].allSatisfy({
          NSRunningApplication.runningApplications(withBundleIdentifier: $0).isEmpty
        })
      else { throw Failure("Review identity mismatch or app already running") }
      guard try FileManager.default.contentsOfDirectory(atPath: temp.path).isEmpty else {
        throw Failure("Expected empty temporary directory")
      }
      process.executableURL = bundle.appendingPathComponent(
        "Contents/MacOS/" + (layout.electron ? "Canopy Electron Review" : "Canopy"))
      var env = ProcessInfo.processInfo.environment
      for name in [
        "ELECTRON_RUN_AS_NODE", "CANOPY_DESKTOP_TOKEN", "CANOPY_USER_DATA", "NODE_OPTIONS",
      ] { env.removeValue(forKey: name) }
      env["TMPDIR"] = temp.path + "/"
      process.environment = env
      process.standardOutput = FileHandle.nullDevice
      process.standardError = FileHandle.nullDevice
      DispatchQueue.global().asyncAfter(deadline: deadline) {
        fputs("Desktop trial deadline exceeded, stopping review\n", stderr)
        if process.isRunning {
          _ = NSRunningApplication(processIdentifier: process.processIdentifier)?.terminate()
        }
        // Give normal shutdown time to drain helpers and persist partial evidence.
        DispatchQueue.global().asyncAfter(deadline: .now() + 12) {
          if process.isRunning { process.terminate() }
          var partial =
            (try? JSONDecoder().decode(ResultLog.self, from: Data(contentsOf: output)))
            ?? ResultLog()
          partial.error = "Desktop trial deadline exceeded. Check review shutdown."
          try? JSONEncoder().encode(partial).write(to: output, options: .atomic)
          exit(1)
        }
      }
      let start = milliseconds()
      try process.run()
      log.processStartedMs = milliseconds() - start
      log.pid = process.processIdentifier
      try JSONEncoder().encode(log).write(to: output, options: .atomic)
      let monitor = Sampler(start, process.processIdentifier)
      sampler = monitor
      monitor.begin()
      images = try await observe(process, layout, start, monitor, &log)
      try await pause(
        max(
          0,
          Int(
            ceil(
              (log.interactions.last?.receivedMs ?? log.searchDisplayMs ?? log.startupMs!) + 5000
                - (milliseconds() - start))))
      )
      guard process.isRunning else { throw Failure("Premature exit before idle sample") }
      monitor.queue.sync { monitor.record("idle") }
      guard milliseconds() - start < 65000 else { throw Failure("Desktop trial deadline exceeded") }
      if layout.electron {
        let files = try FileManager.default.contentsOfDirectory(atPath: temp.path)
        guard files.filter({ $0.hasPrefix("canopy-review-") }).count == 1 else {
          throw Failure("Expected exactly one Electron review profile")
        }
      }
    } catch { log.error = String(describing: error) }
    if let monitor = sampler {
      log.samples = monitor.stop()
      if let error = monitor.failure, log.error == nil { log.error = String(describing: error) }
    }
    if log.pid != nil {
      if process.isRunning {
        _ = NSRunningApplication(processIdentifier: process.processIdentifier)?.terminate()
      }
      for _ in 0..<100 where process.isRunning { try? await pause(50) }
      log.closed = !process.isRunning
      if !log.closed {
        log.error =
          (log.error ?? "") + " Review process did not quit, pid "
          + String(process.processIdentifier)
      } else if process.terminationStatus != 0 {
        log.error = (log.error ?? "") + " Abnormal exit " + String(process.terminationStatus)
      }
      let children = Set(log.samples.flatMap { $0.rss.keys }.compactMap { Int32($0) }).subtracting([
        process.processIdentifier
      ])
      for _ in 0..<60 {
        if children.contains(where: { pid in
          var info = proc_bsdinfo()
          let size = Int32(MemoryLayout<proc_bsdinfo>.size)
          errno = 0
          let bytes = proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, size)
          if bytes == size { return info.pbi_status != SZOMB }
          return bytes != 0 || errno != ESRCH
        }) {
          try? await pause(50)
          continue
        }
        if let files = try? FileManager.default.contentsOfDirectory(atPath: temp.path),
          !files.contains(where: { $0.hasPrefix("canopy-review-") })
        {
          log.profileRemoved = true
          break
        }
        try? await pause(50)
      }
      if !log.profileRemoved { log.error = (log.error ?? "") + " Helper or profile cleanup failed" }
    }
    try? JSONEncoder().encode(log).write(to: output, options: .atomic)
    if let (initial, response, result, extra) = images, log.error == nil {
      do {
        let visible = try await Task.detached {
          var rows = [
            try layout.validate(
              initial, y: layout.origin, key: layout.large ? "1" : "419",
              title: layout.large ? "Service 0" : "Recover interrupted transfers"),
            try layout.validate(
              response, y: layout.target, key: layout.large ? "2" : "417",
              title: layout.large ? "Service 1" : "Retry failed uploads"),
          ]
          if let result {
            let match = try layout.validate(
              result, y: layout.matchY, key: "202", title: "Service 16")
            let next = try layout.validate(
              result, y: layout.matchY + layout.rowHeight, key: "1102",
              title: "Service 28")
            rows.append(match + " / " + next)
          }
          return rows
        }.value
        log.visible = visible
        if layout.interactions {
          let expected = [
            ("clear", "102", "Service 27", "202", "Service 16"),
            ("collapse", "3", "Service 2", "103", "Service 28"),
            ("expand", "102", "Service 27", "202", "Service 16"),
            ("refresh", "102", "Updated 27", "202", "Service 16"),
            ("scroll", "402", "Service 31", "502", "Service 20"),
          ]
          guard extra.count == expected.count else {
            throw Failure("Incomplete interaction frames")
          }
          for (index, (action, key, title, nextKey, nextTitle)) in expected.enumerated() {
            do {
              let row = try await Task.detached {
                let height = layout.rowHeight
                let first = try layout.validate(
                  extra[index], y: layout.target + height, key: key, title: title)
                let second = try layout.validate(
                  extra[index], y: layout.target + 2 * height, key: nextKey, title: nextTitle)
                return first + " / " + second
              }.value
              if index > 0 { log.interactions[index - 1].visible = row }
            } catch { throw Failure(action + ": " + String(describing: error)) }
          }
        }
      } catch { log.error = String(describing: error) }
    }
    if DispatchTime.now() >= deadline {
      log.error = "Desktop trial deadline exceeded. " + (log.error ?? "")
    }
    do { try JSONEncoder().encode(log).write(to: output, options: .atomic) } catch {
      fputs("Write trial: \(error)\n", stderr)
      exit(1)
    }
    if let error = log.error {
      fputs(error + "\n", stderr)
      exit(1)
    }
  }
}
