import Darwin
import Foundation

enum ResidentMemoryError: Error, CustomStringConvertible {
  case invalidRoot(Int32)
  case process(Int32, String, Int32)

  var description: String {
    switch self {
    case .invalidRoot(let pid): return "invalid root pid: \(pid)"
    case .process(let pid, let operation, let code):
      return "\(operation) failed for pid \(pid): \(String(cString: strerror(code)))"
    }
  }
}

/// A best-effort process-tree snapshot; processes may exit between kernel queries.
func residentBytes(root: Int32) throws -> [String: UInt64] {
  guard root > 0 else { throw ResidentMemoryError.invalidRoot(root) }
  var result: [String: UInt64] = [:]
  var pending = [root]
  var seen = Set<Int32>()
  while let pid = pending.popLast() {
    guard seen.insert(pid).inserted else { continue }
    var info = proc_taskinfo()
    let size = Int32(MemoryLayout<proc_taskinfo>.size)
    errno = 0
    let read = proc_pidinfo(pid, PROC_PIDTASKINFO, 0, &info, size)
    if read != size {
      let code = errno == 0 ? EIO : errno
      if pid != root && code == ESRCH { continue }
      throw ResidentMemoryError.process(pid, "proc_pidinfo", code)
    }
    result[String(pid)] = info.pti_resident_size
    var capacity = 32
    while true {
      var children = [Int32](repeating: 0, count: capacity)
      errno = 0
      let childCount = children.withUnsafeMutableBytes {
        proc_listchildpids(pid, $0.baseAddress, Int32($0.count))
      }
      if childCount < 0 {
        let code = errno
        if pid != root && code == ESRCH { break }
        throw ResidentMemoryError.process(pid, "proc_listchildpids", code)
      }
      let count = Int(childCount)
      if count >= capacity {
        capacity *= 2
        continue
      }
      pending.append(contentsOf: children.prefix(count).filter { $0 > 0 })
      break
    }
  }
  return result
}
