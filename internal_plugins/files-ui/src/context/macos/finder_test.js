// Finder's column view focuses a list. A selected item can expose its URL
// without providing AXShowMenu on either the list or its children.
function run() {
    const bridge = value => $(value)
    bridge.NSURL = $.NSURL
    bridge.AXIsProcessTrusted = () => true
    bridge.NSWorkspace = {sharedWorkspace: {activateFileViewerSelectingURLs() {}}}

    function check(name, paths, selection, frontmost, expected) {
        const keys = []
        const finder = {
            version() {},
            selection: () => selection().map(url => ({url: () => url}))
        }
        const process = {exists: () => true, frontmost}
        const events = {
            processes: {byName: () => process},
            keyCode: (code, options) => keys.push([code, options.using])
        }
        const app = id => id === "Finder" ? finder : events
        const result = withFinder(app, bridge, () => {})(paths)
        const wanted = expected ? [[36, "control down"]] : []
        if (JSON.stringify(keys) !== JSON.stringify(wanted) ||
            result !== (expected ? "shown" : "unavailable")) {
            throw Error(name + ": " + result + ", keys " + JSON.stringify(keys))
        }
    }

    const file = "/Users/Shared/a #%.txt"
    const url = "file:///Users/Shared/a%20%23%25.txt"
    const folder = "file:///Users/Shared/folder/"
    const active = () => true
    check("file", [file], () => [url], active, true)
    check("volume", ["/Volumes/SD"], () => ["file:///Volumes/SD/"], active, true)
    check("mixed selection", [file, "/Users/Shared/folder"], () => [folder, url], active, true)
    check("extra item", [file], () => [url, folder], active, false)
    check("background", [file], () => [url], () => false, false)
    let reads = 0
    check("changed selection", [file], () => ++reads === 1 ? [url] : [folder], active, false)
    let focus = 0
    check("lost focus", [file], () => [url], () => ++focus === 1, false)
    return "ok"
}
