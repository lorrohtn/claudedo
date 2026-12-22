// ClaudeDo's eyes and mouse on macOS: the small native half of mac-mcp.mjs.
// mac-mcp.mjs starts this program once per call with one command and reads
// one line of JSON back. It moves and clicks the mouse, scrolls, reads the
// accessibility tree of the window in front, lists screens, programs and
// windows, and moves windows. It never presses keys: every key goes through
// ClaudeDo itself (keys.rs).
//
// All coordinates here are global screen points, origin top-left of the main
// screen, the way CGEvent and the accessibility API count them.
//
// Built by build.rs with swiftc into engine/bin/mac-helper.

import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

func out(_ value: Any) {
    if let data = try? JSONSerialization.data(withJSONObject: value, options: []),
       let text = String(data: data, encoding: .utf8) {
        print(text)
    } else {
        print("{\"ok\":false,\"error\":\"could not write the answer\"}")
    }
}

func fail(_ message: String) -> Never {
    out(["ok": false, "error": message])
    exit(1)
}

let args = Array(CommandLine.arguments.dropFirst())
guard let command = args.first else { fail("no command") }

func num(_ i: Int) -> Double {
    guard i < args.count, let value = Double(args[i]) else { fail("argument \(i) is not a number") }
    return value
}

func str(_ i: Int) -> String {
    guard i < args.count else { fail("argument \(i) is missing") }
    return args[i]
}

let source = CGEventSource(stateID: .hidSystemState)

func post(_ event: CGEvent?) {
    event?.post(tap: .cghidEventTap)
}

func pause(_ ms: UInt32) {
    usleep(ms * 1000)
}

func move(to point: CGPoint) {
    post(CGEvent(mouseEventSource: source, mouseType: .mouseMoved, mouseCursorPosition: point, mouseButton: .left))
}

func buttonTypes(_ name: String) -> (CGEventType, CGEventType, CGMouseButton) {
    switch name {
    case "right": return (.rightMouseDown, .rightMouseUp, .right)
    case "middle": return (.otherMouseDown, .otherMouseUp, .center)
    default: return (.leftMouseDown, .leftMouseUp, .left)
    }
}

func click(at point: CGPoint, button: String, clicks: Int) {
    move(to: point)
    pause(40)
    if clicks <= 0 { return }
    let (down, up, which) = buttonTypes(button)
    for n in 1...clicks {
        let d = CGEvent(mouseEventSource: source, mouseType: down, mouseCursorPosition: point, mouseButton: which)
        d?.setIntegerValueField(.mouseEventClickState, value: Int64(n))
        post(d)
        pause(20)
        let u = CGEvent(mouseEventSource: source, mouseType: up, mouseCursorPosition: point, mouseButton: which)
        u?.setIntegerValueField(.mouseEventClickState, value: Int64(n))
        post(u)
        pause(60)
    }
}

func drag(from a: CGPoint, to b: CGPoint) {
    move(to: a)
    pause(60)
    post(CGEvent(mouseEventSource: source, mouseType: .leftMouseDown, mouseCursorPosition: a, mouseButton: .left))
    pause(80)
    let steps = 20
    for i in 1...steps {
        let t = Double(i) / Double(steps)
        let p = CGPoint(x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t)
        post(CGEvent(mouseEventSource: source, mouseType: .leftMouseDragged, mouseCursorPosition: p, mouseButton: .left))
        pause(12)
    }
    pause(60)
    post(CGEvent(mouseEventSource: source, mouseType: .leftMouseUp, mouseCursorPosition: b, mouseButton: .left))
}

func scroll(at point: CGPoint, dx: Int32, dy: Int32) {
    move(to: point)
    pause(40)
    // one "wheel time" is a few lines, as one notch of a mouse wheel
    let event = CGEvent(scrollWheelEvent2Source: source, units: .line, wheelCount: 2, wheel1: dy, wheel2: dx, wheel3: 0)
    post(event)
}

func cursor() -> CGPoint {
    CGEvent(source: nil)?.location ?? .zero
}

// ---------------------------------------------------------------- screens

func displays() -> [[String: Any]] {
    var list: [[String: Any]] = []
    let mainHeight = NSScreen.screens.first?.frame.height ?? 0
    for (i, screen) in NSScreen.screens.enumerated() {
        let f = screen.frame
        // NSScreen counts from the bottom-left of the main screen; CG from its top-left
        let top = mainHeight - f.origin.y - f.height
        let id = (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.intValue ?? 0
        list.append([
            "index": i, "id": id, "name": screen.localizedName,
            "x": f.origin.x, "y": top, "width": f.width, "height": f.height,
            "scale": screen.backingScaleFactor, "main": i == 0,
        ])
    }
    return list
}

// ---------------------------------------------------------------- programs and windows

func frontApp() -> NSRunningApplication? {
    NSWorkspace.shared.frontmostApplication
}

/// Is this name of a program 1Password's? The titles of its windows name items.
func onePassword(_ name: String) -> Bool {
    name.lowercased().replacingOccurrences(of: " ", with: "").contains("1password")
}

func windows() -> [[String: Any]] {
    let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
    guard let info = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else { return [] }
    var list: [[String: Any]] = []
    for w in info {
        guard (w[kCGWindowLayer as String] as? Int) == 0 else { continue }
        let bounds = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
        list.append([
            "program": w[kCGWindowOwnerName as String] as? String ?? "",
            "pid": w[kCGWindowOwnerPID as String] as? Int ?? 0,
            "title": onePassword(w[kCGWindowOwnerName as String] as? String ?? "") ? "" : w[kCGWindowName as String] as? String ?? "",
            "x": bounds["X"] ?? 0, "y": bounds["Y"] ?? 0,
            "width": bounds["Width"] ?? 0, "height": bounds["Height"] ?? 0,
        ])
    }
    return list
}

func apps() -> [[String: Any]] {
    let front = frontApp()?.processIdentifier
    return NSWorkspace.shared.runningApplications
        .filter { $0.activationPolicy == .regular }
        .map { app in
            [
                "name": app.localizedName ?? "",
                "bundle": app.bundleIdentifier ?? "",
                "pid": Int(app.processIdentifier),
                "front": app.processIdentifier == front,
                "hidden": app.isHidden,
            ] as [String: Any]
        }
}

func findApp(_ name: String) -> NSRunningApplication? {
    let wanted = name.lowercased()
    let running = NSWorkspace.shared.runningApplications.filter { $0.activationPolicy == .regular }
    return running.first { ($0.localizedName ?? "").lowercased() == wanted || ($0.bundleIdentifier ?? "").lowercased() == wanted }
        ?? running.first { ($0.localizedName ?? "").lowercased().contains(wanted) }
}

/// 1Password is the user's own (policy.rs): it is not brought to the front
/// by a name that only resembles it, such as "password" or its bundle id.
func isOnePassword(_ app: NSRunningApplication) -> Bool {
    let name = (app.localizedName ?? "").lowercased().replacingOccurrences(of: " ", with: "")
    let bundle = (app.bundleIdentifier ?? "").lowercased()
    return name.contains("1password") || bundle.contains("1password") || bundle.contains("onepassword") || bundle.hasPrefix("com.agilebits.")
}

func activate(_ name: String) -> Bool {
    guard let app = findApp(name) else { return false }
    if isOnePassword(app) { fail("1Password is the user's own: ClaudeDo does not let you bring it to the front.") }
    if app.isHidden { app.unhide() }
    return app.activate(options: [.activateAllWindows])
}

// ---------------------------------------------------------------- accessibility

func attr(_ element: AXUIElement, _ name: String) -> AnyObject? {
    var value: AnyObject?
    let result = AXUIElementCopyAttributeValue(element, name as CFString, &value)
    return result == .success ? value : nil
}

func text(_ element: AXUIElement, _ name: String) -> String {
    if let s = attr(element, name) as? String { return s }
    if let n = attr(element, name) as? NSNumber { return n.stringValue }
    return ""
}

func frame(_ element: AXUIElement) -> CGRect? {
    guard let p = attr(element, kAXPositionAttribute), let s = attr(element, kAXSizeAttribute) else { return nil }
    var point = CGPoint.zero
    var size = CGSize.zero
    // swiftlint:disable force_cast
    AXValueGetValue(p as! AXValue, .cgPoint, &point)
    AXValueGetValue(s as! AXValue, .cgSize, &size)
    // swiftlint:enable force_cast
    return CGRect(origin: point, size: size)
}

let interactive: Set<String> = [
    "AXButton", "AXCheckBox", "AXRadioButton", "AXTextField", "AXTextArea", "AXSecureTextField",
    "AXComboBox", "AXPopUpButton", "AXMenuButton", "AXMenuItem", "AXMenuBarItem", "AXLink",
    "AXSlider", "AXIncrementor", "AXTab", "AXTabGroup", "AXRow", "AXCell", "AXDisclosureTriangle",
    "AXSearchField", "AXSegmentedControl", "AXColorWell", "AXDockItem", "AXOutlineRow",
]
let readable: Set<String> = ["AXStaticText", "AXHeading", "AXImage", "AXValueIndicator"]

var found: [[String: Any]] = []
var visited = 0
/// A program that is busy answers each question only after the timeout (six
/// seconds by default): the walk stops in time with what it has, well within
/// the twenty seconds mac-mcp.mjs waits for this program.
let walkEnds = Date().addingTimeInterval(8)

func walk(_ element: AXUIElement, depth: Int, clip: CGRect, withText: Bool) {
    visited += 1
    if visited > 4000 || found.count > 600 || depth > 40 || Date() > walkEnds { return }
    let role = text(element, kAXRoleAttribute)
    let rect = frame(element)
    if let rect = rect, rect.width > 1, rect.height > 1, rect.intersects(clip) {
        let isInteractive = interactive.contains(role)
        let isReadable = withText && readable.contains(role)
        if isInteractive || isReadable {
            var name = text(element, kAXTitleAttribute)
            if name.isEmpty { name = text(element, kAXDescriptionAttribute) }
            if name.isEmpty { name = text(element, "AXLabel") }
            let value = role == "AXSecureTextField" ? "" : text(element, kAXValueAttribute)
            if name.isEmpty && role == "AXStaticText" { name = value }
            let enabled = (attr(element, kAXEnabledAttribute) as? Bool) ?? true
            let focused = (attr(element, kAXFocusedAttribute) as? Bool) ?? false
            if isInteractive || !name.isEmpty {
                // the middle of the part that is in the window: a long list or
                // text area reaches far past it, and its own middle can lie
                // outside the window, on whatever is there
                let seen = rect.intersection(clip)
                found.append([
                    "role": role, "name": String(name.prefix(120)),
                    "value": String(value.prefix(120)),
                    "x": seen.midX, "y": seen.midY, "width": rect.width, "height": rect.height,
                    "enabled": enabled, "focused": focused, "interactive": isInteractive,
                ])
            }
        }
    }
    guard let children = attr(element, kAXChildrenAttribute) as? [AXUIElement] else { return }
    for child in children { walk(child, depth: depth + 1, clip: clip, withText: withText) }
}

func tree(withText: Bool) -> [String: Any] {
    guard AXIsProcessTrusted() else {
        fail("ClaudeDo may not read windows yet: allow it in System Settings > Privacy & Security > Accessibility")
    }
    guard let app = frontApp() else { fail("no program is in front") }
    // 1Password may be on a picture of the screen, but nothing in its window is
    // read out: a field there can hold a password that is shown as dots
    if isOnePassword(app) {
        return ["ok": true, "program": app.localizedName ?? "", "window": "",
                "window_frame": ["x": 0, "y": 0, "width": 0, "height": 0], "elements": [[String: Any]]()]
    }
    // one second at most for each question, for every program (the system-wide element sets it for all)
    AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), 1.0)
    let element = AXUIElementCreateApplication(app.processIdentifier)
    var clip = CGRect(x: -100000, y: -100000, width: 200000, height: 200000)
    var title = ""
    if let window = attr(element, kAXFocusedWindowAttribute) {
        // swiftlint:disable:next force_cast
        let w = window as! AXUIElement
        title = text(w, kAXTitleAttribute)
        if let rect = frame(w) { clip = rect }
        walk(w, depth: 0, clip: clip, withText: withText)
    }
    // the menu bar of the program in front, the way a person sees it at the top
    if let bar = attr(element, kAXMenuBarAttribute) {
        // swiftlint:disable:next force_cast
        let b = bar as! AXUIElement
        if let items = attr(b, kAXChildrenAttribute) as? [AXUIElement] {
            for item in items {
                let name = text(item, kAXTitleAttribute)
                if let rect = frame(item), !name.isEmpty {
                    found.append(["role": "AXMenuBarItem", "name": name, "value": "", "x": rect.midX, "y": rect.midY,
                                  "width": rect.width, "height": rect.height, "enabled": true, "focused": false, "interactive": true])
                }
            }
        }
    }
    return ["ok": true, "program": app.localizedName ?? "", "window": title,
            "window_frame": ["x": clip.origin.x, "y": clip.origin.y, "width": clip.width, "height": clip.height],
            "elements": found]
}

func resize(_ name: String?, x: Double?, y: Double?, w: Double?, h: Double?) {
    guard AXIsProcessTrusted() else {
        fail("ClaudeDo may not move windows yet: allow it in System Settings > Privacy & Security > Accessibility")
    }
    // a program that was named and is not running is not swapped for the one in front
    if let name = name, findApp(name) == nil { fail("no running program is called \(name)") }
    let app = name.flatMap { findApp($0) } ?? frontApp()
    guard let app = app else { fail("that program is not running") }
    let element = AXUIElementCreateApplication(app.processIdentifier)
    guard let window = attr(element, kAXFocusedWindowAttribute) ?? (attr(element, kAXWindowsAttribute) as? [AnyObject])?.first else {
        fail("that program has no window")
    }
    // swiftlint:disable:next force_cast
    let win = window as! AXUIElement
    if let x = x, let y = y {
        var point = CGPoint(x: x, y: y)
        if let value = AXValueCreate(.cgPoint, &point) { AXUIElementSetAttributeValue(win, kAXPositionAttribute as CFString, value) }
    }
    if let w = w, let h = h {
        var size = CGSize(width: w, height: h)
        if let value = AXValueCreate(.cgSize, &size) { AXUIElementSetAttributeValue(win, kAXSizeAttribute as CFString, value) }
    }
    let rect = frame(win) ?? .zero
    out(["ok": true, "program": app.localizedName ?? "", "x": rect.origin.x, "y": rect.origin.y, "width": rect.width, "height": rect.height])
}

// ---------------------------------------------------------------- commands

switch command {
case "trusted":
    out(["ok": true, "accessibility": AXIsProcessTrusted(), "screen": CGPreflightScreenCaptureAccess()])
case "ask":
    // shows macOS's own prompts for the two permissions, once
    let options = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
    let ax = AXIsProcessTrustedWithOptions(options)
    let screen = CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess()
    out(["ok": true, "accessibility": ax, "screen": screen])
case "displays":
    out(["ok": true, "displays": displays()])
case "cursor":
    let p = cursor()
    out(["ok": true, "x": p.x, "y": p.y])
case "click":
    click(at: CGPoint(x: num(1), y: num(2)), button: str(3), clicks: Int(num(4)))
    out(["ok": true])
case "move":
    move(to: CGPoint(x: num(1), y: num(2)))
    out(["ok": true])
case "drag":
    drag(from: CGPoint(x: num(1), y: num(2)), to: CGPoint(x: num(3), y: num(4)))
    out(["ok": true])
case "scroll":
    scroll(at: CGPoint(x: num(1), y: num(2)), dx: Int32(num(3)), dy: Int32(num(4)))
    out(["ok": true])
case "release":
    // lets go of every mouse button, should one still be down
    let p = cursor()
    for (_, up, which) in [buttonTypes("left"), buttonTypes("right"), buttonTypes("middle")] {
        post(CGEvent(mouseEventSource: source, mouseType: up, mouseCursorPosition: p, mouseButton: which))
    }
    out(["ok": true])
case "apps":
    out(["ok": true, "apps": apps()])
case "windows":
    out(["ok": true, "windows": windows()])
case "front":
    let app = frontApp()
    out(["ok": true, "name": app?.localizedName ?? "", "bundle": app?.bundleIdentifier ?? "", "pid": Int(app?.processIdentifier ?? 0)])
case "activate":
    let name = str(1)
    if activate(name) {
        pause(250)
        out(["ok": true, "name": frontApp()?.localizedName ?? name])
    } else {
        fail("no running program is called \(name)")
    }
case "tree":
    out(tree(withText: args.count > 1 && args[1] == "text"))
case "resize":
    let name = args.count > 1 && args[1] != "-" ? args[1] : nil
    let x = args.count > 3 && args[2] != "-" ? Double(args[2]) : nil
    let y = args.count > 3 && args[3] != "-" ? Double(args[3]) : nil
    let w = args.count > 5 && args[4] != "-" ? Double(args[4]) : nil
    let h = args.count > 5 && args[5] != "-" ? Double(args[5]) : nil
    resize(name, x: x, y: y, w: w, h: h)
default:
    fail("unknown command \(command)")
}
