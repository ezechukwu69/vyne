// Two jobs for the GUI check, with AppKit and CoreGraphics only:
//   imagetool render-html IN.html OUT.png WxH     draws a static page as a PNG, 1 pixel per CSS pixel
//   imagetool diff A.png B.png DIFF.png           prints the share of pixels that differ, 0..1
//   imagetool shrink IN.png OUT.png               halves a capture made at the screen's scale
//   imagetool palette IMG.png                     prints the distinct colours of an image, "rrggbb count"
import AppKit
import WebKit

func fail(_ message: String) -> Never {
    FileHandle.standardError.write((message + "\n").data(using: .utf8)!)
    exit(1)
}

func load(_ path: String) -> (data: [UInt8], width: Int, height: Int) {
    guard let image = NSImage(contentsOfFile: path),
        let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil)
    else { fail("cannot read \(path)") }
    let (w, h) = (cg.width, cg.height)
    var data = [UInt8](repeating: 0, count: w * h * 4)
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let info = CGImageAlphaInfo.premultipliedLast.rawValue
    data.withUnsafeMutableBytes { buffer in
        let context = CGContext(
            data: buffer.baseAddress, width: w, height: h, bitsPerComponent: 8,
            bytesPerRow: w * 4, space: space, bitmapInfo: info)!
        context.draw(cg, in: CGRect(x: 0, y: 0, width: w, height: h))
    }
    return (data, w, h)
}

func save(_ data: [UInt8], _ w: Int, _ h: Int, _ path: String) {
    var data = data
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let cg = data.withUnsafeMutableBytes { buffer -> CGImage in
        let context = CGContext(
            data: buffer.baseAddress, width: w, height: h, bitsPerComponent: 8,
            bytesPerRow: w * 4, space: space,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        return context.makeImage()!
    }
    let rep = NSBitmapImageRep(cgImage: cg)
    guard let png = rep.representation(using: .png, properties: [:]) else { fail("cannot encode") }
    try! png.write(to: URL(fileURLWithPath: path))
}

let args = CommandLine.arguments
if args.count < 3 { fail("usage: imagetool render-html|diff|palette ...") }

switch args[1] {
case "diff":
    guard args.count >= 5 else { fail("usage: imagetool diff A.png B.png DIFF.png [x,y,w,h ...]") }
    // Places that hold what changes with the day, such as ages: left out of the comparison.
    let masks = args[5...].map { $0.split(separator: ",").compactMap { Int($0) } }.filter { $0.count == 4 }
    func masked(_ x: Int, _ y: Int) -> Bool {
        masks.contains { x >= $0[0] && x < $0[0] + $0[2] && y >= $0[1] && y < $0[1] + $0[3] }
    }
    let a = load(args[2]), b = load(args[3])
    if a.width != b.width || a.height != b.height {
        print("1.0 size \(a.width)x\(a.height) vs \(b.width)x\(b.height)")
        exit(0)
    }
    var out = [UInt8](repeating: 255, count: a.data.count)
    var differing = 0
    let tolerance = 8
    for p in 0..<(a.width * a.height) {
        let i = p * 4
        if masked(p % a.width, p / a.width) {
            out[i] = 120; out[i + 1] = 120; out[i + 2] = 255
            continue
        }
        var worst = 0
        for c in 0..<3 { worst = max(worst, abs(Int(a.data[i + c]) - Int(b.data[i + c]))) }
        if worst > tolerance {
            differing += 1
            out[i] = 255; out[i + 1] = 0; out[i + 2] = 80
        } else {
            // The baseline faded, so that what changed stands out.
            for c in 0..<3 { out[i + c] = UInt8(255 - (255 - Int(b.data[i + c])) / 4) }
        }
    }
    save(out, a.width, a.height, args[4])
    print(String(format: "%.6f", Double(differing) / Double(a.width * a.height)))
case "shrink":
    // A capture is at the screen's scale; the baselines and the design are at 1 pixel per CSS pixel.
    guard args.count == 4 else { fail("usage: imagetool shrink IN.png OUT.png") }
    let a = load(args[2])
    let (w, h) = (a.width / 2, a.height / 2)
    var src = a.data
    var out = [UInt8](repeating: 0, count: w * h * 4)
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let info = CGImageAlphaInfo.premultipliedLast.rawValue
    let big = src.withUnsafeMutableBytes { b in
        CGContext(data: b.baseAddress, width: a.width, height: a.height, bitsPerComponent: 8,
                  bytesPerRow: a.width * 4, space: space, bitmapInfo: info)!.makeImage()!
    }
    out.withUnsafeMutableBytes { b in
        let c = CGContext(data: b.baseAddress, width: w, height: h, bitsPerComponent: 8,
                          bytesPerRow: w * 4, space: space, bitmapInfo: info)!
        c.interpolationQuality = .high
        c.draw(big, in: CGRect(x: 0, y: 0, width: w, height: h))
    }
    save(out, w, h, args[3])
case "montage":
    // Up to four images at half size in one, to look at many captures quickly.
    var out = [UInt8](repeating: 0, count: 1280 * 800 * 4)
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    out.withUnsafeMutableBytes { b in
        let c = CGContext(data: b.baseAddress, width: 1280, height: 800, bitsPerComponent: 8, bytesPerRow: 1280 * 4,
                          space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        c.interpolationQuality = .high
        for (n, path) in args[3...].enumerated() where n < 4 {
            guard let image = NSImage(contentsOfFile: path), let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else { continue }
            c.draw(cg, in: CGRect(x: (n % 2) * 640, y: 400 - (n / 2) * 400, width: 640, height: 400))
        }
    }
    save(out, 1280, 800, args[2])
case "palette":
    let a = load(args[2])
    var counts = [UInt32: Int]()
    for p in 0..<(a.width * a.height) {
        let i = p * 4
        counts[UInt32(a.data[i]) << 16 | UInt32(a.data[i + 1]) << 8 | UInt32(a.data[i + 2]), default: 0] += 1
    }
    for (colour, n) in counts.sorted(by: { $0.value > $1.value }) where n >= 20 {
        print(String(format: "%06x %d", colour, n))
    }
case "render-html":
    guard args.count == 5 else { fail("usage: imagetool render-html IN.html OUT.png WxH") }
    let size = args[4].split(separator: "x").compactMap { Int($0) }
    guard size.count == 2 else { fail("bad size") }
    let (w, h) = (size[0], size[1])
    let app = NSApplication.shared
    app.setActivationPolicy(.prohibited)
    let frame = NSRect(x: 0, y: 0, width: w, height: h)
    let view = WKWebView(frame: frame)
    let window = NSWindow(contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
    window.contentView = view
    final class Delegate: NSObject, WKNavigationDelegate {
        let out: String, w: Int, h: Int
        init(_ out: String, _ w: Int, _ h: Int) { self.out = out; self.w = w; self.h = h }
        func webView(_ view: WKWebView, didFinish _: WKNavigation!) {
            // Fonts and scripts get a moment.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) {
                let config = WKSnapshotConfiguration()
                config.rect = CGRect(x: 0, y: 0, width: self.w, height: self.h)
                config.snapshotWidth = NSNumber(value: self.w)
                view.takeSnapshot(with: config) { image, error in
                    guard let image = image else { fail("snapshot failed: \(String(describing: error))") }
                    let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil)!
                    // The snapshot has the screen's scale; the page is wanted at 1 pixel per CSS pixel.
                    var data = [UInt8](repeating: 0, count: self.w * self.h * 4)
                    data.withUnsafeMutableBytes { buffer in
                        let context = CGContext(
                            data: buffer.baseAddress, width: self.w, height: self.h, bitsPerComponent: 8,
                            bytesPerRow: self.w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
                        context.interpolationQuality = .high
                        context.draw(cg, in: CGRect(x: 0, y: 0, width: self.w, height: self.h))
                    }
                    save(data, self.w, self.h, self.out)
                    exit(0)
                }
            }
        }
        func webView(_ v: WKWebView, didFail _: WKNavigation!, withError e: Error) { fail("load failed: \(e)") }
    }
    let delegate = Delegate(args[3], w, h)
    view.navigationDelegate = delegate
    let url = URL(fileURLWithPath: args[2])
    view.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
    DispatchQueue.main.asyncAfter(deadline: .now() + 30) { fail("timed out") }
    app.run()
default:
    fail("unknown command \(args[1])")
}
