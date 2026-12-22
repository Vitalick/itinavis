// Executed by osascript. Ask Finder to show its own selection menu so that
// Finder Sync extensions, Quick Actions and Services see the same URLs.
ObjC.import("AppKit")
ObjC.import("ApplicationServices")

function normalized(path) {
    return ObjC.unwrap($(path).stringByStandardizingPath.precomposedStringWithCanonicalMapping)
}

function selectionMatches(finder, paths) {
    const selected = finder.selection().map(item =>
        normalized(ObjC.unwrap($.NSURL.URLWithString(item.url()).path)))
    return JSON.stringify(selected.sort()) === JSON.stringify(paths)
}

function attribute(element, name) {
    try { return element.attributes.byName(name).value() } catch (_) { return null }
}

function menuTarget(element, paths, depth) {
    if (!element || depth > 8) return null
    const url = attribute(element, "AXURL")
    if (url && paths.indexOf(normalized(ObjC.unwrap($.NSURL.URLWithString(url).path))) >= 0
        && element.actions.byName("AXShowMenu").exists()) return element
    // Reach only selected rows, cells and their descendants, including the
    // focused column in column view. Do not enumerate an entire directory.
    for (const key of ["AXSelectedRows", "AXSelectedChildren", "AXFocusedUIElement"]) {
        const value = attribute(element, key)
        if (!value) continue
        for (const selected of Array.isArray(value) ? value : [value]) {
            if (selected.actions.byName("AXShowMenu").exists()
                && attribute(selected, "AXSelected") === true) return selected
            const target = menuTarget(selected, paths, depth + 1)
            if (target) return target
        }
    }
    return null
}

function run(argv) {
    if (!argv.length || !$.AXIsProcessTrusted()) return "unavailable"
    const finder = Application("Finder")
    const process = Application("System Events").processes.byName("Finder")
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
        const target = menuTarget(focused, paths, 0)
        if (!target) continue
        if (!process.frontmost() || !selectionMatches(finder, paths)) break
        target.actions.byName("AXShowMenu").perform()
        return "shown"
    }
    return "unavailable"
}
