import UIKit

func exportEqFile(
    _ filename: UnsafePointer<CChar>,
    _ bytes: UnsafePointer<UInt8>,
    _ length: Int
) -> Bool {
    guard let presenter = activeModalPresenter(),
        EqExportDelegate.active == nil else {
        return false
    }

    let files = FileManager.default
    let directory = files.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let file = directory.appendingPathComponent(String(cString: filename))
    do {
        try files.createDirectory(at: directory, withIntermediateDirectories: false)
        try Data(bytes: bytes, count: length).write(to: file, options: .atomic)
    } catch {
        try? files.removeItem(at: directory)
        return false
    }

    let picker = UIDocumentPickerViewController(forExporting: [file], asCopy: true)
    let delegate = EqExportDelegate(directory: directory)
    EqExportDelegate.active = delegate
    picker.delegate = delegate
    picker.presentationController?.delegate = delegate
    presenter.present(picker, animated: true)
    return true
}

private final class EqExportDelegate: NSObject, UIDocumentPickerDelegate,
    UIAdaptivePresentationControllerDelegate {
    static var active: EqExportDelegate?
    private let directory: URL

    init(directory: URL) {
        self.directory = directory
    }

    func documentPicker(
        _ controller: UIDocumentPickerViewController,
        didPickDocumentsAt urls: [URL]
    ) {
        finish()
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        finish()
    }

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        finish()
    }

    private func finish() {
        try? FileManager.default.removeItem(at: directory)
        if Self.active === self {
            Self.active = nil
        }
    }
}
