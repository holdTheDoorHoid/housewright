// iOS glue for Housewright's reminders (D-234), the twin of Android's
// RemindersPlugin.kt and its receivers. Swift is used only here, because
// Tauri's iOS plugins and the notification APIs require it; every decision
// (what to remind, when, and recording Done) is made by the Rust core
// through the same command surface the interface uses.
//
// The commands the interface calls: `plugin:reminders|sync`, `|test`,
// `|pending`, `|view_file` (Quick Look), `|share_file` (the share sheet),
// `|open_link`, `|secure_screen`, and the standard permission commands. Rust also passes on
// sticker links (`housewright://item/<id>`, D-30) through `captureLink`,
// and they are reported through `pending` like a notification tap.

import Foundation
import QuickLook
import RemindersCore
import SwiftRs
import Tauri
import UIKit
import UserNotifications
import WebKit

struct TestArgs: Decodable {
    let inSeconds: Int?
}

struct LinkArgs: Decodable {
    let url: String
}

struct FileArgs: Decodable {
    /// A file NAME in the cache's `shared` folder (from `save_for_viewer`), never a path.
    let name: String
    let mime: String?
    let title: String?
}

struct SecureArgs: Decodable {
    let on: Bool
}

class RemindersPlugin: Plugin, UNUserNotificationCenterDelegate, QLPreviewControllerDataSource,
    QLPreviewControllerDelegate
{
    private let stateLock = NSLock()
    private var pendingAction: String?
    private var pendingTask: String?
    private weak var webview: WKWebView?
    private var previewItem: NSURL?
    /// The share sheet is open (its file must not be cleared yet).
    private var sharing = false
    /// A screen shows a secret: cover it in the app switcher (SH-8).
    private var secureOn = false
    private var cover: UIView?

    override init() {
        super.init()
        // Runs while Tauri is being built, before the app finishes
        // launching: the delegate must be in place by then, or iOS drops a
        // Done the app was woken for (Apple's rule for background actions).
        NativeCore.tellDbPath()
        // The key that seals the sync secrets (SH-1), before anything asks
        // the core. Before the first unlock the Keychain says "not now";
        // it is tried again on the way to the foreground.
        DeviceKeyStore.ensure()
        Scheduler.center.delegate = self
        Scheduler.registerCategories()
        Scheduler.registerRefresh()
        // No boot receiver on iOS, and none needed; refill whenever the app runs.
        Scheduler.syncFromCore()
        let nc = NotificationCenter.default
        nc.addObserver(
            self, selector: #selector(refill), name: UIApplication.willEnterForegroundNotification,
            object: nil)
        nc.addObserver(
            self, selector: #selector(refill),
            name: UIApplication.significantTimeChangeNotification, object: nil)
        nc.addObserver(
            self, selector: #selector(refill), name: .NSSystemTimeZoneDidChange, object: nil)
        // Shared files do not stay behind (SH-4): cleared now, on return to
        // the app, and when Quick Look or the share sheet closes.
        Self.clearShared()
        nc.addObserver(
            self, selector: #selector(enteredForeground),
            name: UIApplication.willEnterForegroundNotification, object: nil)
        nc.addObserver(
            self, selector: #selector(willResignActive),
            name: UIApplication.willResignActiveNotification, object: nil)
        nc.addObserver(
            self, selector: #selector(didBecomeActive),
            name: UIApplication.didBecomeActiveNotification, object: nil)
    }

    /// `<Caches>/<bundle id>/shared`, where the Rust shell's
    /// `save_for_viewer` writes (Tauri's app cache folder).
    private static var sharedFolder: URL {
        let caches =
            FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSTemporaryDirectory())
        return SharedFiles.folder(
            caches: caches, bundleId: Bundle.main.bundleIdentifier ?? "app.housewright")
    }

    private static func clearShared() {
        let n = SharedFiles.clear(sharedFolder)
        if n > 0 { hwLog.info("cleared \(n, privacy: .public) shared file(s)") }
    }

    @objc private func enteredForeground() {
        DeviceKeyStore.ensure()
        // Not while Quick Look or the share sheet still shows the file.
        if previewItem == nil && !sharing { Self.clearShared() }
    }

    @objc private func willResignActive() {
        guard secureOn, cover == nil, let window = manager.viewController?.view.window else { return }
        let v = UIView(frame: window.bounds)
        v.backgroundColor = .systemBackground
        v.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        window.addSubview(v)
        cover = v
    }

    @objc private func didBecomeActive() {
        cover?.removeFromSuperview()
        cover = nil
    }

    override func load(webview: WKWebView) {
        self.webview = webview
    }

    @objc private func refill() {
        Scheduler.syncFromCore()
    }

    private func setPending(_ action: String, _ id: String) {
        stateLock.lock()
        pendingAction = action
        pendingTask = id
        stateLock.unlock()
    }

    /// Tell the interface, if it is on screen, that a notification was
    /// answered (it then refreshes and reads `pending`). A fixed string: no
    /// data is ever put into the script.
    private func notifyWebview() {
        DispatchQueue.main.async {
            self.webview?.evaluateJavaScript(
                "window.dispatchEvent(new Event('housewright:native'))", completionHandler: nil)
        }
    }

    // MARK: Commands

    @objc public func sync(_ invoke: Invoke) {
        Scheduler.syncFromCore { n in invoke.resolve(["scheduled": n]) }
    }

    @objc public func test(_ invoke: Invoke) {
        let secs = (try? invoke.parseArgs(TestArgs.self))?.inSeconds ?? 30
        Scheduler.queue.async {
            do {
                guard let obj = try NativeCore.run("test_reminder", ["in_seconds": secs]) as? [String: Any],
                    var r = PlannedReminder(json: obj)
                else { throw CoreError(message: "could not schedule a test reminder") }
                r.test = true  // Done on a test reminder must never log a real completion
                Scheduler.add(r) { err in
                    if err != nil {
                        invoke.reject("Notifications are off for Housewright. Allow them in the iPhone's Settings, then try again.")
                        return
                    }
                    hwLog.info("test reminder scheduled for \(r.taskId, privacy: .public)")
                    var out: JsonObject = [:]
                    for (k, v) in obj { out[k] = v }
                    out["test"] = true
                    invoke.resolve(out)
                }
            } catch let e as CoreError {
                invoke.reject(e.message)
            } catch {
                invoke.reject("could not schedule a test reminder")
            }
        }
    }

    @objc public func pending(_ invoke: Invoke) {
        stateLock.lock()
        var out: [String: String] = [:]
        if let a = pendingAction { out["action"] = a }
        if let t = pendingTask { out["taskId"] = t }
        pendingAction = nil
        pendingTask = nil
        stateLock.unlock()
        invoke.resolve(out)
    }

    /// From Rust, when iOS opens the app with a link.
    @objc public func captureLink(_ invoke: Invoke) {
        if let args = try? invoke.parseArgs(LinkArgs.self), let url = URL(string: args.url),
            let id = Links.itemId(fromSticker: url)
        {
            setPending("open_item", id)
            hwLog.info("sticker link for item \(id, privacy: .public)")
            notifyWebview()
        }
        invoke.resolve()
    }

    private func topViewController() -> UIViewController? {
        var vc = manager.viewController
        while let next = vc?.presentedViewController { vc = next }
        return vc
    }

    @objc public func viewFile(_ invoke: Invoke) {
        guard let args = try? invoke.parseArgs(FileArgs.self) else {
            invoke.reject("could not open the file")
            return
        }
        // Only a file in the shared folder, of an openable type whose name
        // carries that type's extension (SH-2).
        guard let file = SharedFiles.resolve(name: args.name, in: Self.sharedFolder),
            SharedFiles.viewable(name: file.lastPathComponent, mime: args.mime ?? "")
        else {
            invoke.reject("That file cannot be opened.")
            return
        }
        let url = file as NSURL
        DispatchQueue.main.async {
            guard QLPreviewController.canPreview(url), let top = self.topViewController() else {
                invoke.reject("No app on this phone can open this kind of file.")
                return
            }
            self.previewItem = url
            let ql = QLPreviewController()
            ql.dataSource = self
            ql.delegate = self
            // Quick Look has its own share button, so a binder can be
            // printed or sent from here too.
            top.present(ql, animated: true)
            hwLog.info("showing \(url.lastPathComponent ?? "a file", privacy: .public)")
            invoke.resolve()
        }
    }

    func numberOfPreviewItems(in controller: QLPreviewController) -> Int {
        previewItem == nil ? 0 : 1
    }

    func previewController(_ controller: QLPreviewController, previewItemAt index: Int)
        -> QLPreviewItem
    {
        previewItem ?? NSURL(fileURLWithPath: "/")
    }

    func previewControllerDidDismiss(_ controller: QLPreviewController) {
        previewItem = nil
        Self.clearShared()
    }

    @objc public func shareFile(_ invoke: Invoke) {
        guard let args = try? invoke.parseArgs(FileArgs.self) else {
            invoke.reject("could not share the file")
            return
        }
        guard let url = SharedFiles.resolve(name: args.name, in: Self.sharedFolder),
            SharedFiles.shareable(args.mime ?? "application/octet-stream")
        else {
            invoke.reject("That file cannot be shared.")
            return
        }
        DispatchQueue.main.async {
            guard let top = self.topViewController() else {
                invoke.reject("could not share the file")
                return
            }
            let vc = UIActivityViewController(activityItems: [url], applicationActivities: nil)
            // Called when the sheet closes, whether something was done or not.
            vc.completionWithItemsHandler = { _, _, _, _ in
                self.sharing = false
                Self.clearShared()
            }
            self.sharing = true
            // On an iPad the share sheet is a popover and needs an anchor.
            vc.popoverPresentationController?.sourceView = top.view
            UIUtils.centerPopover(rootViewController: top, popoverController: vc)
            top.present(vc, animated: true)
            invoke.resolve()
        }
    }

    /// Hand a link to the phone. Only three kinds are accepted: a phone
    /// number (iOS shows the number and asks before calling), an e-mail
    /// address (opens Mail), and a web page (opens Safari).
    @objc public func openLink(_ invoke: Invoke) {
        guard let args = try? invoke.parseArgs(LinkArgs.self), let url = URL(string: args.url),
            Links.isAllowedExternal(url)
        else {
            invoke.reject("That kind of link cannot be opened.")
            return
        }
        DispatchQueue.main.async {
            UIApplication.shared.open(url, options: [:]) { ok in
                if ok { invoke.resolve() } else { invoke.reject("No app on this phone can open that.") }
            }
        }
    }

    /// Keep a screen that shows a secret (the recovery key, a pairing code,
    /// a revealed sensitive value) out of the app switcher (SH-8): while it
    /// is on, a plain cover is laid over the app whenever it stops being
    /// active, so the snapshot iOS takes shows the cover. iOS gives apps no
    /// way to block a screenshot itself.
    @objc public func secureScreen(_ invoke: Invoke) {
        let on = (try? invoke.parseArgs(SecureArgs.self))?.on ?? false
        DispatchQueue.main.async {
            self.secureOn = on
            if !on { self.didBecomeActive() }
            invoke.resolve()
        }
    }

    private static func state(_ s: UNAuthorizationStatus) -> String {
        switch s {
        case .authorized, .provisional, .ephemeral: return "granted"
        case .denied: return "denied"
        case .notDetermined: return "prompt"
        @unknown default: return "prompt"
        }
    }

    @objc public override func checkPermissions(_ invoke: Invoke) {
        Scheduler.center.getNotificationSettings { s in
            invoke.resolve(["notifications": Self.state(s.authorizationStatus)])
        }
    }

    /// Asked only from Settings or "Try a reminder now", never at launch
    /// (D-62). No badge: a red count is an anti-pattern (P10).
    @objc public override func requestPermissions(_ invoke: Invoke) {
        Scheduler.center.requestAuthorization(options: [.alert, .sound]) { _, _ in
            Scheduler.center.getNotificationSettings { s in
                hwLog.info("notification permission: \(Self.state(s.authorizationStatus), privacy: .public)")
                invoke.resolve(["notifications": Self.state(s.authorizationStatus)])
            }
        }
    }

    // MARK: Notifications

    /// Show reminders while the app is open too, as Android does.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completionHandler:
            @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list, .sound])
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let content = response.notification.request.content
        let action: NotificationAction
        switch response.actionIdentifier {
        case UNNotificationDefaultActionIdentifier: action = .tap
        case UNNotificationDismissActionIdentifier: action = .dismiss
        case ActionId.done: action = .done
        case ActionId.reschedule: action = .reschedule
        default: action = ActionId.move(response.actionIdentifier).map { .move($0) } ?? .other
        }
        switch outcome(action, userInfo: content.userInfo) {
        case .testDone(let id):
            // A test reminder only checks that buttons work; it must not log a fake completion.
            Self.clearDelivered(taskId: id)
            hwLog.info("test reminder done for \(id, privacy: .public): nothing recorded")
            completionHandler()
        case .recordDone(let id):
            // The app may have been woken in the background just for this.
            var bg = UIBackgroundTaskIdentifier.invalid
            bg = UIApplication.shared.beginBackgroundTask(withName: "housewright-done") {
                UIApplication.shared.endBackgroundTask(bg)
            }
            Scheduler.queue.async {
                do {
                    _ = try NativeCore.run("complete", ["id": id])
                    hwLog.info("done recorded from notification for \(id, privacy: .public)")
                    Self.clearDelivered(taskId: id)
                } catch {
                    hwLog.error("could not record done for \(id, privacy: .public): \(String(describing: error), privacy: .public)")
                }
                Scheduler.syncFromCore { _ in
                    DispatchQueue.main.async {
                        self.notifyWebview()
                        completionHandler()
                        UIApplication.shared.endBackgroundTask(bg)
                    }
                }
            }
        case .recordMove(let id, let how):
            var bg = UIBackgroundTaskIdentifier.invalid
            bg = UIApplication.shared.beginBackgroundTask(withName: "housewright-move") {
                UIApplication.shared.endBackgroundTask(bg)
            }
            Scheduler.queue.async {
                do {
                    _ = try NativeCore.run("quick_move", ["id": id, "how": how])
                    hwLog.info("moved from notification (\(how, privacy: .public)) for \(id, privacy: .public)")
                    Self.clearDelivered(taskId: id)
                } catch {
                    hwLog.error("could not move \(id, privacy: .public): \(String(describing: error), privacy: .public)")
                }
                Scheduler.syncFromCore { _ in
                    DispatchQueue.main.async {
                        self.notifyWebview()
                        completionHandler()
                        UIApplication.shared.endBackgroundTask(bg)
                    }
                }
            }
        case .openApp(let a, let id):
            setPending(a, id)
            hwLog.info("notification action \(a, privacy: .public) for \(id, privacy: .public)")
            notifyWebview()
            completionHandler()
        case .nothing:
            completionHandler()
        }
    }

    /// Remove the task's notifications from Notification Centre (a due one
    /// and its follow-up share the task's thread).
    private static func clearDelivered(taskId: String) {
        let c = Scheduler.center
        c.getDeliveredNotifications { list in
            let ids = list.filter { $0.request.content.threadIdentifier == taskId }.map(
                \.request.identifier)
            c.removeDeliveredNotifications(withIdentifiers: ids)
        }
    }
}

@_cdecl("init_plugin_reminders")
public func initPlugin() -> Plugin {
    return RemindersPlugin()
}
