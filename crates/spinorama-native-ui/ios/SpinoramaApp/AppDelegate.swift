import UIKit

@main
class AppDelegate: UIResponder, UIApplicationDelegate {

    var window: UIWindow?
    private var displayLink: CADisplayLink?

    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
    ) -> Bool {
        // Point the Rust pack loader at the app-private Documents
        // directory, seeding it from a bundled demo pack if present.
        // The pack is ciphertext; its key comes from the API at
        // runtime and is cached in the Keychain by the Rust code.
        if let documents = FileManager.default.urls(
            for: .documentDirectory, in: .userDomainMask
        ).first {
            let pack = documents.appendingPathComponent("measurements.spack")
            if !FileManager.default.fileExists(atPath: pack.path),
               let bundled = Bundle.main.url(forResource: "measurements", withExtension: "spack") {
                try? FileManager.default.copyItem(at: bundled, to: pack)
            }
            setenv("SPINORAMA_PACK_PATH", pack.path, 1)
        }

        // Launch the GPUI app. On iOS the run loop is managed by
        // UIApplicationMain, so this returns after registering GPUI's app
        // callback and opening the Spinorama window.
        spinorama_ios_start()

        displayLink = CADisplayLink(target: self, selector: #selector(renderFrame))
        displayLink?.add(to: .main, forMode: .common)

        return true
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
