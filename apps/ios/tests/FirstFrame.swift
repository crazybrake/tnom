import Foundation
import CoreGraphics
import ImageIO

// Status and home bars do not count as app content.
let url = URL(fileURLWithPath: CommandLine.arguments[1])
guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
      let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
    fatalError("cannot read simulator screenshot")
}
let width = image.width
let height = image.height
var pixels = [UInt8](repeating: 0, count: width * height * 4)
let valid = pixels.withUnsafeMutableBytes { storage -> Bool in
    guard let context = CGContext(
        data: storage.baseAddress, width: width, height: height,
        bitsPerComponent: 8, bytesPerRow: width * 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    ) else { return false }
    context.draw(image, in: CGRect(x: 0, y: 0,
                                   width: width, height: height))
    return true
}
guard valid else { fatalError("cannot decode screenshot pixels") }
var minimum = 255
var maximum = 0
var different = 0
let step = max(1, width / 200)
for y in stride(from: height * 12 / 100,
                to: height * 88 / 100, by: step) {
    for x in stride(from: width / 10, to: width * 9 / 10, by: step) {
        let offset = (y * width + x) * 4
        let value = (Int(pixels[offset]) + Int(pixels[offset + 1])
                     + Int(pixels[offset + 2])) / 3
        minimum = min(minimum, value)
        maximum = max(maximum, value)
        if value < 240 { different += 1 }
    }
}
if maximum - minimum < 16 || different < 50 {
    fputs("FAIL: the app content region is blank\n", stderr)
    exit(1)
}
print("PASS: the simulator app rendered visible content")
