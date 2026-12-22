// Executed by osascript. Ask Finder to show its own selection menu so that
// Finder Sync extensions, Quick Actions and Services see the same URLs.
ObjC.import("AppKit")
ObjC.import("ApplicationServices")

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
        // Column view can focus a list whose rows lack AXShowMenu. Ask Finder
        // for its selection menu with Control-Return (macOS 15+). System Events
        // sends keys to the frontmost app, so check focus last and never retry.
        if (!selectionMatches(finder, paths) || !process.frontmost()) break
        events.keyCode(36, {using: "control down"})
        return "shown"
    }
    return "unavailable"
}
