// Executed by osascript. Ask Finder to show its own selection menu so that
// Finder Sync extensions, Quick Actions and Services see the same URLs.
ObjC.import("AppKit")
ObjC.import("ApplicationServices")
ObjC.import("CoreGraphics")

function normalized(path) {
    return ObjC.unwrap($(path).stringByStandardizingPath.precomposedStringWithCanonicalMapping)
}

function selectionMatches(finder, paths) {
    const items = finder.selection()
    if (items.length !== paths.length) return false
    const selected = items.map(item =>
        normalized(ObjC.unwrap($.NSURL.URLWithString(item.url()).path)))
    return JSON.stringify(selected.sort()) === JSON.stringify(paths)
}

function attribute(element, key) {
    try { return element.attributes.byName(key).value() } catch (_) { return null }
}

// In Icon and Gallery views Control-Return opens the background menu. Finder
// groups its images inside sections, even when grouping is turned off.
function iconCenter(view) {
    const selected = attribute(view, "AXSelectedChildren")
    let icon = selected && selected[0]
    if (!icon) {
        for (const section of view.uiElements()) {
            icon = section.images.whose({selected: true})()[0]
            if (icon) break
        }
    }
    if (!icon || !icon.selected()) return null
    const [left, top] = icon.position()
    const [width, height] = icon.size()
    if (width <= 0 || height <= 0) return null
    return $.CGPointMake(left + width / 2, top + height / 2)
}

function showIconMenu(point) {
    const front = $.NSWorkspace.sharedWorkspace.frontmostApplication
    if (ObjC.unwrap(front.bundleIdentifier) !== "com.apple.finder") return false
    const pid = front.processIdentifier
    // Refuse to click the background or an unselected item if Finder scrolled.
    const app = $.AXUIElementCreateApplication(pid)
    const hit = Ref(), selected = Ref()
    if ($.AXUIElementCopyElementAtPosition(app, point.x, point.y, hit) !== 0 ||
        $.AXUIElementCopyAttributeValue(hit[0], $("AXSelected"), selected) !== 0 ||
        !ObjC.unwrap(selected[0])) return false
    const events = [$.kCGEventRightMouseDown, $.kCGEventRightMouseUp].map(type =>
        $.CGEventCreateMouseEvent(null, type, point, $.kCGMouseButtonRight))
    for (const event of events) {
        $.CGEventSetFlags(event, 0)
        $.CGEventPostToPid(pid, event)
    }
    return true
}

function run(argv) {
    if (!argv.length || !$.AXIsProcessTrusted()) return "unavailable"
    const finder = Application("Finder")
    const events = Application("System Events")
    const process = events.processes.byName("Finder")
    if (!process.exists()) return "unavailable"
    // Ask both automation targets before changing the frontmost window.
    // A denied Finder request must leave Itinavis in front to explain access.
    finder.version()
    const paths = argv.map(normalized).sort()
    const urls = argv.map(path => $.NSURL.fileURLWithPath(path))
    $.NSWorkspace.sharedWorkspace.activateFileViewerSelectingURLs($(urls))
    for (let attempt = 0; attempt < 30; attempt++) {
        delay(0.08)
        if (!process.frontmost() || !selectionMatches(finder, paths)) continue
        const focused = attribute(process, "AXFocusedUIElement")
        const view = attribute(focused, "AXIdentifier")
        const collection = view === "IconView" || view === "GalleryView"
        const point = collection ? iconCenter(focused) : null
        if (collection && !point) continue
        if (!selectionMatches(finder, paths) || !process.frontmost()) break
        if (collection) return showIconMenu(point) ? "shown" : "unavailable"
        // Column view can focus a list whose rows lack AXShowMenu. System Events
        // sends keys to the frontmost app, so check focus last and never retry.
        events.keyCode(36, {using: "control down"})
        return "shown"
    }
    return "unavailable"
}
