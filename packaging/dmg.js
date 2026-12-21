// Run with osascript's JavaScript bridge. Finder draws both icons and labels.
ObjC.import("AppKit")

function run(args) {
    const [action, path] = args
    if (action === "verify") {
        const files = $.NSFileManager.defaultManager
        const name = p => ObjC.unwrap(files.displayNameAtPath(p))
        if (name(path) !== name("/Applications")) {
            throw Error("The DMG shortcut and /Applications have different display names")
        }
        return
    }
    if (action !== "background") throw Error("Unknown DMG action")
    const image = $.NSImage.alloc.initWithSize($.NSMakeSize(640, 240))
    image.lockFocus
    const arrow = $.NSBezierPath.bezierPath
    arrow.moveToPoint($.NSMakePoint(265, 120))
    arrow.lineToPoint($.NSMakePoint(375, 120))
    arrow.moveToPoint($.NSMakePoint(349, 146))
    arrow.lineToPoint($.NSMakePoint(375, 120))
    arrow.lineToPoint($.NSMakePoint(349, 94))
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
