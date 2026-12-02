// Turns a shadowless capture of the (inactive) Selekt window into a landing page screenshot:
// scales it to 1280x800, repaints the traffic lights in their active colors, and adds a
// macOS-style window shadow on a 1392x912 canvas.
// With a crop rect (window points, top-left origin) it instead writes just that region at the
// capture's full resolution, for docs.
//   swift scripts/frame-window.swift <raw.png> <out.png> [x y w h]
import AppKit

let args = CommandLine.arguments
guard args.count == 3 || args.count == 7,
      let src = NSImage(contentsOfFile: args[1])?.cgImage(forProposedRect: nil, context: nil, hints: nil)
else { fatalError("usage: frame-window.swift <raw.png> <out.png> [x y w h]") }

func writePNG(_ image: CGImage) {
  let rep = NSBitmapImageRep(cgImage: image)
  try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: args[2]))
}

if args.count == 7 {
  let scale = CGFloat(src.width) / 1280
  let r = args[3...].map { CGFloat(Double($0)!) * scale }
  writePNG(src.cropping(to: CGRect(x: r[0], y: r[1], width: r[2], height: r[3]).integral)!)
  exit(0)
}

let win = CGSize(width: 1280, height: 800)
let canvas = CGSize(width: 1392, height: 912)
let origin = CGPoint(x: 56, y: 74) // bottom-left; the shadow falls downward
let space = CGColorSpace(name: CGColorSpace.sRGB)!
let ctx = CGContext(data: nil, width: Int(canvas.width), height: Int(canvas.height), bitsPerComponent: 8,
                    bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
ctx.interpolationQuality = .high

let rect = CGRect(origin: origin, size: win)
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -22), blur: 56, color: CGColor(gray: 0, alpha: 0.5))
ctx.draw(src, in: rect)
ctx.restoreGState()

// Inactive windows draw grey traffic lights; paint the active ones over them.
let lights: [(fill: UInt32, rim: UInt32)] = [(0xFF5F57, 0xE2463F), (0xFEBC2E, 0xE1A116), (0x28C840, 0x1AAB29)]
func color(_ hex: UInt32) -> CGColor {
  CGColor(srgbRed: CGFloat(hex >> 16 & 0xFF) / 255, green: CGFloat(hex >> 8 & 0xFF) / 255, blue: CGFloat(hex & 0xFF) / 255, alpha: 1)
}
for (i, light) in lights.enumerated() {
  let center = CGPoint(x: origin.x + 15.5 + CGFloat(i) * 23, y: origin.y + win.height - 15.5)
  let dot = CGRect(x: center.x - 7, y: center.y - 7, width: 14, height: 14)
  ctx.setFillColor(color(light.rim))
  ctx.fillEllipse(in: dot)
  ctx.setFillColor(color(light.fill))
  ctx.fillEllipse(in: dot.insetBy(dx: 0.5, dy: 0.5))
}

writePNG(ctx.makeImage()!)
