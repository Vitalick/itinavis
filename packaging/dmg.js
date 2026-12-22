// Run with osascript's JavaScript bridge. Finder draws both icons and labels.
ObjC.import("AppKit")

function shortcut(path) {
    const url = $.NSURL.fileURLWithPathIsDirectory(path, false)
    const data = $.NSData.dataWithContentsOfFile(path)
    if (!$.NSURL.writeBookmarkDataToURLOptionsError(data, url, 0, $())) {
        throw Error("Could not create the Applications alias")
    }
    // Finder can show a dotted placeholder for a link on a read-only DMG.
    // Store the system folder icon on the alias itself.
    const workspace = $.NSWorkspace.sharedWorkspace
    if (!workspace.setIconForFileOptions(workspace.iconForFile("/Applications"), path, 0)) {
        throw Error("Could not set the Applications alias icon")
    }
}

function verify(path) {
    const url = $.NSURL.fileURLWithPathIsDirectory(path, false)
    const keys = $([$.NSURLIsAliasFileKey, $.NSURLLocalizedNameKey])
    const values = url.resourceValuesForKeysError(keys, $())
    if (!ObjC.unwrap(values.objectForKey($.NSURLIsAliasFileKey)) ||
        ObjC.unwrap(values.objectForKey($.NSURLLocalizedNameKey)) !== "Applications") {
        throw Error("Expected a Finder alias named Applications")
    }
    const options = $.NSURLBookmarkResolutionWithoutUI | $.NSURLBookmarkResolutionWithoutMounting
    const target = $.NSURL.URLByResolvingAliasFileAtURLOptionsError(url, options, $())
    if (!target || ObjC.unwrap(target.path) !== "/Applications") {
        throw Error("The DMG alias does not open /Applications")
    }
    if (!$.NSData.dataWithContentsOfFile(path + "/..namedfork/rsrc").length) {
        throw Error("Missing Applications alias icon")
    }
}

function run(args) {
    const [action, path] = args
    if (action === "shortcut") return shortcut(path)
    if (action === "verify") return verify(path)
    if (action !== "background") throw Error("Unknown DMG action")
    const image = $.NSImage.alloc.initWithSize($.NSMakeSize(640, 320))
    image.lockFocus
    // AppKit measures from the bottom. Keep the arrow 120 points from the top.
    const y = image.size.height - 120
    const arrow = $.NSBezierPath.bezierPath
    arrow.moveToPoint($.NSMakePoint(265, y))
    arrow.lineToPoint($.NSMakePoint(375, y))
    arrow.moveToPoint($.NSMakePoint(349, y + 26))
    arrow.lineToPoint($.NSMakePoint(375, y))
    arrow.lineToPoint($.NSMakePoint(349, y - 26))
    arrow.lineWidth = 9
    arrow.lineCapStyle = $.NSRoundLineCapStyle
    arrow.lineJoinStyle = $.NSRoundLineJoinStyle
    $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.28, 0.53, 0.88, 1).setStroke
    arrow.stroke
    image.unlockFocus
    if (!image.TIFFRepresentation.writeToFileAtomically($(path), true)) {
        throw Error("Could not write the DMG background")
    }
}
