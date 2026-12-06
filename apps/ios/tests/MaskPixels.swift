import Foundation
import CoreGraphics
import ImageIO

// The isolated fixture uses contrasting list and chat backgrounds.
guard CommandLine.arguments.count == 4,
      let offset = Double(CommandLine.arguments[2]),
      let scale = Double(CommandLine.arguments[3]),
      let source = CGImageSourceCreateWithURL(
        URL(fileURLWithPath: CommandLine.arguments[1]) as CFURL, nil),
      let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
    fatalError("usage: mask-pixels IMAGE OFFSET_POINTS SCALE")
}
func pixel(_ x: Int, _ y: Int) -> [UInt8] {
    let crop = image.cropping(to: CGRect(x: x, y: y, width: 1, height: 1))!
    var rgba = [UInt8](repeating: 0, count: 4)
    rgba.withUnsafeMutableBytes { bytes in
        let context = CGContext(data: bytes.baseAddress, width: 1,
            height: 1, bitsPerComponent: 8, bytesPerRow: 4,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo:
                CGBitmapInfo.byteOrder32Big.rawValue
                    | CGImageAlphaInfo.premultipliedLast.rawValue)!
        context.draw(crop, in: CGRect(x: 0, y: 0, width: 1, height: 1))
    }
    return Array(rgba.prefix(3))
}
func difference(_ a: [UInt8], _ b: [UInt8]) -> Int {
    zip(a, b).map { abs(Int($0) - Int($1)) }.reduce(0, +)
}
let edge = Int(offset * scale)
for y in [3, image.height - 4] {
    let underlay = pixel(20, y)
    let outside = pixel(edge + 2, y)
    let inside = pixel(edge + Int(120 * scale), y)
    guard difference(underlay, outside) <= 3 else {
        fputs("FAIL: moving corner covers its underlay at row \(y)\n", stderr)
        exit(1)
    }
    guard difference(inside, underlay) >= 12 else {
        fputs("FAIL: fixture lacks a visible moving surface\n", stderr)
        exit(1)
    }
}
let lowerContent = pixel(20, image.height - Int(60 * scale))
let homeArea = pixel(20, image.height - 4)
guard difference(lowerContent, homeArea) <= 3 else {
    fputs("FAIL: underlay changes color in the home indicator area\n", stderr)
    exit(1)
}
print("PASS: rounded corners and a continuous underlay background")
