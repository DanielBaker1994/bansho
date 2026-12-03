// ks-livetext — Live Text (VisionKit ImageAnalyzer) on one picture: its text on stdout.
//   ks-livetext <file.png>     exit 0 + text, 3 = no text / Live Text unavailable, 2 = usage
// Copy Text's stand-in while Vision's accurate model compiles (ShotOCR::live_text):
// Live Text runs in a system service, so it needs no ~45 s per-app compile.
// ImageAnalyzer is Swift-only on macOS, hence this helper (built by bin/build-app.sh).
import AppKit
import VisionKit

let args = CommandLine.arguments
guard args.count == 2 else {
    FileHandle.standardError.write("usage: ks-livetext <file.png>\n".data(using: .utf8)!)
    exit(2)
}
guard ImageAnalyzer.isSupported,
      let data = FileManager.default.contents(atPath: args[1]),
      let image = NSBitmapImageRep(data: data)?.cgImage
else { exit(3) }
do {
    let analysis = try await ImageAnalyzer().analyze(image, orientation: .up, configuration: ImageAnalyzer.Configuration([.text]))
    let text = analysis.transcript
    if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { exit(3) }
    FileHandle.standardOutput.write(text.data(using: .utf8)!)
} catch {
    FileHandle.standardError.write("ks-livetext: \(error)\n".data(using: .utf8)!)
    exit(3)
}
