// Draws the Canopy app icon with Core Graphics and writes a macOS
// .iconset (every size Finder and the Dock use).
//
//   swift tools/icon/make_icon.swift <output.iconset> [preview.png]
//
// Layout follows Apple's macOS icon grid: a 1024 canvas with an 824 pt body
// (100 pt margin), a superellipse outline like Apple's continuous corners,
// and a soft shadow under the body.

import AppKit
import CoreGraphics

let canvas: CGFloat = 1024
let bodyRect = CGRect(x: 100, y: 100, width: 824, height: 824)

func rgb(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(
        srgbRed: CGFloat((hex >> 16) & 0xff) / 255,
        green: CGFloat((hex >> 8) & 0xff) / 255,
        blue: CGFloat(hex & 0xff) / 255,
        alpha: alpha)
}

/// A superellipse (|x|^n + |y|^n = 1), close to Apple's icon shape.
func squircle(in rect: CGRect, n: CGFloat = 5) -> CGPath {
    let path = CGMutablePath()
    let (cx, cy) = (rect.midX, rect.midY)
    let (a, b) = (rect.width / 2, rect.height / 2)
    let steps = 720
    for i in 0...steps {
        let t = CGFloat(i) / CGFloat(steps) * 2 * .pi
        let (c, s) = (cos(t), sin(t))
        let x = cx + a * (c >= 0 ? 1 : -1) * pow(abs(c), 2 / n)
        let y = cy + b * (s >= 0 ? 1 : -1) * pow(abs(s), 2 / n)
        if i == 0 { path.move(to: CGPoint(x: x, y: y)) } else { path.addLine(to: CGPoint(x: x, y: y)) }
    }
    path.closeSubpath()
    return path
}

func polygon(_ points: [CGPoint]) -> CGPath {
    let path = CGMutablePath()
    path.addLines(between: points)
    path.closeSubpath()
    return path
}

func fillGradient(_ ctx: CGContext, _ path: CGPath, _ colors: [CGColor], from: CGPoint, to: CGPoint) {
    ctx.saveGState()
    ctx.addPath(path)
    ctx.clip()
    let gradient = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB), colors: colors as CFArray, locations: nil)!
    ctx.drawLinearGradient(gradient, start: from, end: to, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    ctx.restoreGState()
}

func lerp(_ a: CGPoint, _ b: CGPoint, _ t: CGFloat) -> CGPoint {
    CGPoint(x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t)
}


// ---------------------------------------------------------------------------------------------
// Canopy's mark: one root fanning into three branches, each ending in a commit, under a thin
// arched canopy. A single gradient glyph (the app's ice blue into green) on a near-black blue
// body, lit softly from the top. Adapted from containerize's icon script (same grid, shape and
// shadow); the drawing is Canopy's own.

func circle(_ center: CGPoint, _ r: CGFloat) -> CGPath {
    CGPath(ellipseIn: CGRect(x: center.x - r, y: center.y - r, width: 2 * r, height: 2 * r), transform: nil)
}

/// Fills the outline of `path`, stroked at `width`, with a gradient.
func strokeGradient(_ ctx: CGContext, _ path: CGPath, width: CGFloat, _ colors: [CGColor], from: CGPoint, to: CGPoint) {
    ctx.saveGState()
    ctx.addPath(path)
    ctx.setLineWidth(width)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.replacePathWithStrokedPath()
    ctx.clip()
    let gradient = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB), colors: colors as CFArray, locations: nil)!
    ctx.drawLinearGradient(gradient, start: from, end: to, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    ctx.restoreGState()
}

func drawIcon(_ ctx: CGContext, detail: Bool) {
    let body = squircle(in: bodyRect)

    // A soft shadow under the body.
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -14), blur: 30, color: rgb(0x000000, 0.45))
    ctx.addPath(body)
    ctx.setFillColor(rgb(0x0e161f))
    ctx.fillPath()
    ctx.restoreGState()

    // The body: near-black blue, a little lighter at the top.
    fillGradient(ctx, body, [rgb(0x22364a), rgb(0x0c131b)], from: CGPoint(x: 512, y: 924), to: CGPoint(x: 512, y: 100))

    ctx.saveGState()
    ctx.addPath(body)
    ctx.clip()

    // A soft light from above, and a hairline rim catching it.
    if detail {
        let glow = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB), colors: [rgb(0x7cc0f2, 0.22), rgb(0x7cc0f2, 0)] as CFArray, locations: nil)!
        ctx.drawRadialGradient(glow, startCenter: CGPoint(x: 512, y: 860), startRadius: 0, endCenter: CGPoint(x: 512, y: 860), endRadius: 560, options: [])
    }

    // The glyph's geometry.
    let root = CGPoint(x: 512, y: 250)
    let fork = CGPoint(x: 512, y: 430)
    let tips = [CGPoint(x: 330, y: 640), CGPoint(x: 512, y: 700), CGPoint(x: 694, y: 640)]
    let branches = CGMutablePath()
    branches.move(to: root)
    branches.addLine(to: fork)
    for tip in tips {
        branches.move(to: fork)
        if tip.x == fork.x {
            branches.addLine(to: tip)
        } else {
            branches.addCurve(to: tip, control1: CGPoint(x: fork.x, y: fork.y + 120), control2: CGPoint(x: tip.x, y: tip.y - 130))
        }
    }
    // The canopy: an arc over the tips, open at its ends.
    let canopy = CGMutablePath()
    canopy.addArc(center: CGPoint(x: 512, y: 520), radius: 330, startAngle: .pi * 0.10, endAngle: .pi * 0.90, clockwise: false)

    let colors = [rgb(0x9fd3ff), rgb(0x5cc28a)]
    let (top, bottom) = (CGPoint(x: 512, y: 860), CGPoint(x: 512, y: 220))

    // A faint glow behind the glyph.
    if detail {
        ctx.saveGState()
        ctx.setShadow(offset: .zero, blur: 40, color: rgb(0x7cc0f2, 0.55))
        ctx.addPath(branches)
        ctx.addPath(canopy)
        ctx.setLineWidth(34)
        ctx.setLineCap(.round)
        ctx.setStrokeColor(rgb(0x7cc0f2, 0.25))
        ctx.strokePath()
        ctx.restoreGState()
    }

    strokeGradient(ctx, canopy, width: 30, colors, from: top, to: bottom)
    strokeGradient(ctx, branches, width: 34, colors, from: top, to: bottom)

    // Commits: rings on the dark body, solid at the root.
    let ring = CGMutablePath()
    for p in [fork] + tips { ring.addPath(circle(p, 44)) }
    ctx.addPath(ring)
    ctx.setFillColor(rgb(0x101a24))
    ctx.fillPath()
    strokeGradient(ctx, ring, width: 22, colors, from: top, to: bottom)
    let rootDot = circle(root, 46)
    ctx.saveGState()
    ctx.addPath(rootDot)
    ctx.clip()
    let fillGrad = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB), colors: colors as CFArray, locations: nil)!
    ctx.drawLinearGradient(fillGrad, start: top, end: bottom, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    ctx.restoreGState()

    ctx.restoreGState()

    // A hairline rim, lighter at the top.
    if detail {
        ctx.saveGState()
        ctx.addPath(body)
        ctx.setLineWidth(3)
        ctx.replacePathWithStrokedPath()
        ctx.clip()
        let rim = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB), colors: [rgb(0xffffff, 0.22), rgb(0xffffff, 0.02)] as CFArray, locations: nil)!
        ctx.drawLinearGradient(rim, start: CGPoint(x: 512, y: 924), end: CGPoint(x: 512, y: 100), options: [])
        ctx.restoreGState()
    }
}

func render(size: Int) -> Data {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                        space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.interpolationQuality = .high
    ctx.setShouldAntialias(true)
    let scale = CGFloat(size) / canvas
    ctx.scaleBy(x: scale, y: scale)
    drawIcon(ctx, detail: size >= 64)
    let image = ctx.makeImage()!
    let rep = NSBitmapImageRep(cgImage: image)
    return rep.representation(using: .png, properties: [:])!
}

let args = CommandLine.arguments
guard args.count >= 2 else {
    print("usage: swift make_icon.swift <output.iconset> [preview.png]")
    exit(1)
}
let iconset = URL(fileURLWithPath: args[1])
try? FileManager.default.createDirectory(at: iconset, withIntermediateDirectories: true)
for base in [16, 32, 128, 256, 512] {
    try! render(size: base).write(to: iconset.appendingPathComponent("icon_\(base)x\(base).png"))
    try! render(size: base * 2).write(to: iconset.appendingPathComponent("icon_\(base)x\(base)@2x.png"))
}
if args.count >= 3 {
    try! render(size: 1024).write(to: URL(fileURLWithPath: args[2]))
}
print("wrote \(iconset.path)")
