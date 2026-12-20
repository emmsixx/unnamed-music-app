// Render the existing assets/icon.svg monogram as an opaque square. iOS
// applies the device mask. This runs on the Mac and never enters the app.
import AppKit

let catalog = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let images = catalog.appendingPathComponent("AppIcon.appiconset", isDirectory: true)
try FileManager.default.createDirectory(at: images, withIntermediateDirectories: true)
let info: [String: Any] = ["version": 1, "author": "xcode"]
func write(_ json: [String: Any], to directory: URL) throws {
    let data = try JSONSerialization.data(withJSONObject: json, options: [.prettyPrinted])
    try data.write(to: directory.appendingPathComponent("Contents.json"))
}
try write(["info": info], to: catalog)
try write(
    [
        "info": info,
        "images": [
            ["filename": "AppIcon.png", "idiom": "universal", "platform": "ios", "size": "1024x1024"]
        ],
    ], to: images)

let context = CGContext(
    data: nil, width: 1024, height: 1024, bitsPerComponent: 8, bytesPerRow: 0,
    space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
let bounds = CGRect(x: 0, y: 0, width: 1024, height: 1024)
context.setFillColor(red: 220 / 255.0, green: 38 / 255.0, blue: 38 / 255.0, alpha: 1)
context.fill(bounds)
NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
let text = NSAttributedString(
    string: "UM",
    attributes: [
        .font: NSFont.systemFont(ofSize: 416, weight: .semibold),
        .foregroundColor: NSColor.white,
    ])
let size = text.size()
text.draw(at: CGPoint(x: bounds.midX - size.width / 2, y: bounds.midY - size.height / 2))
let image = NSBitmapImageRep(cgImage: context.makeImage()!)
let png = image.representation(using: .png, properties: [:])!
try png.write(to: images.appendingPathComponent("AppIcon.png"))
