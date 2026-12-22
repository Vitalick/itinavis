// Finder's column view focuses a list. A selected item can expose its URL
// without providing AXShowMenu on either the list or its children.
function run() {
    ObjC.import("CoreGraphics")
    const bridge = value => $(value)
    bridge.NSURL = $.NSURL
    bridge.AXIsProcessTrusted = () => true
    bridge.NSWorkspace = {sharedWorkspace: {
        activateFileViewerSelectingURLs() {},
        frontmostApplication: {bundleIdentifier: $("com.apple.finder"), processIdentifier: 123}
    }}
    // Create real Quartz events, but never send them to a running process.
    for (const key of ["CGPointMake", "CGEventCreateMouseEvent", "kCGMouseButtonRight",
                       "kCGEventRightMouseDown", "kCGEventRightMouseUp", "CGEventSetFlags"]) {
        bridge[key] = $[key]
    }

    function check(name, paths, selection, frontmost, expected, view = "ColumnView", hit = true) {
        const keys = []
        const clicks = []
        const icon = {
            selected: () => true, position: () => [16, 40], size: () => [80, 60]
        }
        const focused = {
            attributes: {byName: key => ({value: () => key === "AXIdentifier" ? view : null})},
            uiElements: () => [{images: {whose: () => () => [icon]}}]
        }
        const process = {
            exists: () => true, frontmost,
            attributes: {byName: () => ({value: () => focused})}
        }
        bridge.AXUIElementCreateApplication = pid => pid
        bridge.AXUIElementCopyElementAtPosition = (_, x, y, out) => {
            out[0] = icon
            return 0
        }
        bridge.AXUIElementCopyAttributeValue = (_, key, out) => {
            out[0] = $(hit)
            return 0
        }
        bridge.CGEventPostToPid = (pid, event) => {
            const point = $.CGEventGetLocation(event)
            clicks.push([pid, $.CGEventGetType(event), point.x, point.y])
        }
        const finder = {
            version() {},
            selection: () => selection().map(url => ({url: () => url}))
        }
        const events = {
            processes: {byName: () => process},
            keyCode: (code, options) => keys.push([code, options.using])
        }
        const app = id => id === "Finder" ? finder : events
        const result = withFinder(app, bridge, () => {}, () => [])(paths)
        const pointer = view === "IconView" || view === "GalleryView"
        const wanted = expected && !pointer ? [[36, "control down"]] : []
        const mouse = expected && pointer ? [[123, 3, 56, 70], [123, 4, 56, 70]] : []
        if (JSON.stringify(keys) !== JSON.stringify(wanted) ||
            JSON.stringify(clicks) !== JSON.stringify(mouse) ||
            result !== (expected ? "shown" : "unavailable")) {
            throw Error(name + ": " + result + ", events " + JSON.stringify([keys, clicks]))
        }
    }

    const file = "/Users/Shared/a #%.txt"
    const url = "file:///Users/Shared/a%20%23%25.txt"
    const folder = "file:///Users/Shared/folder/"
    const active = () => true
    check("file", [file], () => [url], active, true)
    check("list", [file], () => [url], active, true, "ListView")
    check("icon", [file], () => [url], active, true, "IconView")
    check("gallery", [file], () => [url], active, true, "GalleryView")
    check("gallery pair", [file, "/Users/Shared/folder"], () => [folder, url], active, true, "GalleryView")
    check("missed icon", [file], () => [url], active, false, "IconView", false)
    check("volume", ["/Volumes/SD"], () => ["file:///Volumes/SD/"], active, true)
    check("mixed selection", [file, "/Users/Shared/folder"], () => [folder, url], active, true)
    check("extra item", [file], () => [url, folder], active, false)
    check("background", [file], () => [url], () => false, false)
    let reads = 0
    check("changed selection", [file], () => ++reads === 1 ? [url] : [folder], active, false)
    let focus = 0
    check("lost focus", [file], () => [url], () => ++focus === 1, false)
    bridge.NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier = $("other.app")
    check("switched app", [file], () => [url], active, false, "IconView")
    return "ok"
}
