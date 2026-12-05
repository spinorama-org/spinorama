import UIKit
import UniformTypeIdentifiers
import os

enum StartupTarget: Int32 {
    case none = 0
    case browse = 1
    case cea2034 = 2
}

@main
class AppDelegate: UIResponder, UIApplicationDelegate {

    var window: UIWindow?
    private var displayLink: CADisplayLink?

    func startGPUI(startupTarget: StartupTarget) {
        guard displayLink == nil else { return }
        spinorama_ios_start(exportEqFile, shareLink,
                            startupTarget.rawValue, reportStartupFrame)

        displayLink = CADisplayLink(target: self, selector: #selector(renderFrame))
        displayLink?.add(to: .main, forMode: .common)
    }

    @objc private func renderFrame() {
        gpui_ios_request_current_frame()
    }

    // MARK: - Lifecycle forwarding

    func applicationWillEnterForeground(_ application: UIApplication) {
        gpui_ios_will_enter_foreground(nil)
    }

    func applicationDidBecomeActive(_ application: UIApplication) {
        gpui_ios_did_become_active(nil)
    }

    func applicationWillResignActive(_ application: UIApplication) {
        gpui_ios_will_resign_active(nil)
    }

    func applicationDidEnterBackground(_ application: UIApplication) {
        gpui_ios_did_enter_background(nil)
    }

    func applicationWillTerminate(_ application: UIApplication) {
        gpui_ios_will_terminate(nil)
    }
}

private let startupSignposter = OSSignposter(subsystem: "org.spinorama.apps", category: .pointsOfInterest)

private func reportStartupFrame(_ content: UnsafePointer<CChar>) {
    startupSignposter.emitEvent("Startup content ready", "\(String(cString: content), privacy: .public)")
}

func activeModalPresenter() -> UIViewController? {
    guard Thread.isMainThread,
        let presenter = UIApplication.shared.connectedScenes
            .compactMap({ $0 as? UIWindowScene })
            .filter({ $0.activationState == .foregroundActive })
            .flatMap(\.windows)
            .first(where: \.isKeyWindow)?.rootViewController,
        presenter.presentedViewController == nil else {
        return nil
    }
    return presenter
}

private func shareLink(_ address: UnsafePointer<CChar>) -> Bool {
    guard let presenter = activeModalPresenter(),
          let url = URL(string: String(cString: address)) else {
        return false
    }
    let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
    sheet.completionWithItemsHandler = { activity, completed, _, _ in
        if completed && activity == .copyToPasteboard {
            UIPasteboard.general.items = [[
                UTType.url.identifier: url,
                UTType.utf8PlainText.identifier: url.absoluteString,
            ]]
        }
    }
    if let popover = sheet.popoverPresentationController {
        guard let view = presenter.viewIfLoaded else { return false }
        popover.sourceView = view
        popover.sourceRect = CGRect(x: view.bounds.midX, y: view.bounds.midY, width: 1, height: 1)
        popover.permittedArrowDirections = []
    }
    presenter.present(sheet, animated: true)
    return true
}
