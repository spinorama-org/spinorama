import UIKit

/// Scene entry point (required from iOS 27). The first scene to connect
/// claims the single GPUI window; gpui-ios logs and ignores later scenes
/// until the primary disconnects.
final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    private static let sessionType = "org.spinorama.apps.scene"
    private static let sessionKey = "chartView"
    private static let fallbackURL = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)
        .first?.appendingPathComponent("spinorama-scene.json")
    private var awaitingRestoration = false

    private struct SceneBackup: Codable {
        let identifier: String
        let encoded: String
    }

    func scene(
        _ scene: UIScene,
        willConnectTo session: UISceneSession,
        options connectionOptions: UIScene.ConnectionOptions
    ) {
        let arguments = CommandLine.arguments
        var startupTarget = StartupTarget.none
        if let url = connectionOptions.urlContexts.first?.url
            ?? connectionOptions.userActivities.compactMap(\.webpageURL).first {
            open(url)
        } else if let flag = arguments.firstIndex(of: "--measure-startup-plot"),
                  let url = arguments.dropFirst(flag + 1).first.flatMap({ URL(string: $0) }) {
            startupTarget = .cea2034
            open(url)
        } else if arguments.contains("--measure-startup-browse") {
            startupTarget = .browse
        } else {
            let saved = takeFallback(for: session)
            if let activity = session.stateRestorationActivity {
                restore(activity)
            } else if let saved {
                restore(saved)
            } else {
                awaitingRestoration = true
            }
        }
        // Create the GPUI window in its scene so UIKit tracks its safe area on rotation.
        gpui_ios_scene_will_connect(
            UnsafeMutableRawPointer(Unmanaged.passUnretained(scene).toOpaque()))
        (UIApplication.shared.delegate as? AppDelegate)?.startGPUI(startupTarget: startupTarget)
    }

    func stateRestorationActivity(for scene: UIScene) -> NSUserActivity? {
        let activity = NSUserActivity(activityType: Self.sessionType)
        activity.isEligibleForHandoff = false
        let saved = spinorama_ios_save_session(Unmanaged.passUnretained(activity).toOpaque()) {
            context, encoded in
            let activity = Unmanaged<NSUserActivity>.fromOpaque(context).takeUnretainedValue()
            activity.addUserInfoEntries(from: [SceneDelegate.sessionKey: String(cString: encoded)])
        }
        if let url = Self.fallbackURL {
            if saved, let encoded = activity.userInfo?[Self.sessionKey] as? String {
                let backup = SceneBackup(identifier: scene.session.persistentIdentifier, encoded: encoded)
                do {
                    try JSONEncoder().encode(backup).write(to: url, options: .atomic)
                } catch {
                    try? FileManager.default.removeItem(at: url)
                }
            } else {
                try? FileManager.default.removeItem(at: url)
            }
        }
        return saved ? activity : nil
    }

    private func takeFallback(for session: UISceneSession) -> String? {
        guard let url = Self.fallbackURL else { return nil }
        defer { try? FileManager.default.removeItem(at: url) }
        guard let data = try? Data(contentsOf: url),
            let backup = try? JSONDecoder().decode(SceneBackup.self, from: data),
            backup.identifier == session.persistentIdentifier else { return nil }
        return backup.encoded
    }

    func scene(_ scene: UIScene, restoreInteractionStateWith activity: NSUserActivity) {
        guard awaitingRestoration else { return }
        awaitingRestoration = false
        restore(activity)
    }

    private func restore(_ activity: NSUserActivity) {
        guard activity.activityType == Self.sessionType,
            let saved = activity.userInfo?[Self.sessionKey] as? String else { return }
        restore(saved)
    }

    private func restore(_ saved: String) {
        saved.withCString { spinorama_ios_restore_session($0) }
    }

    func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) {
        if let url = contexts.first?.url {
            open(url)
        }
    }

    func scene(_ scene: UIScene, continue userActivity: NSUserActivity) {
        if userActivity.activityType == NSUserActivityTypeBrowsingWeb,
            let url = userActivity.webpageURL {
            open(url)
        }
    }

    private func open(_ url: URL) {
        awaitingRestoration = false
        if let backup = Self.fallbackURL {
            try? FileManager.default.removeItem(at: backup)
        }
        url.absoluteString.withCString { spinorama_ios_open_url($0) }
    }

    func sceneDidDisconnect(_ scene: UIScene) {
        gpui_ios_scene_did_disconnect(
            UnsafeMutableRawPointer(Unmanaged.passUnretained(scene).toOpaque()))
    }

    // Scene life cycle replaces the app-delegate foreground/background
    // callbacks, so forward scene state to the GPUI window from here.
    func sceneWillEnterForeground(_ scene: UIScene) {
        gpui_ios_lifecycle_forwarding_will_enter_foreground(gpui_ios_get_window())
    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        awaitingRestoration = false
        gpui_ios_lifecycle_forwarding_did_become_active(gpui_ios_get_window())
    }

    func sceneWillResignActive(_ scene: UIScene) {
        gpui_ios_lifecycle_forwarding_will_resign_active(gpui_ios_get_window())
    }

    func sceneDidEnterBackground(_ scene: UIScene) {
        gpui_ios_lifecycle_forwarding_did_enter_background(gpui_ios_get_window())
    }
}
