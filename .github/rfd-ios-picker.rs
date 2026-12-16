//! iOS backend for rfd, added by the TextureCraft iPad build.
//!
//! rfd has no iOS backend of its own, so this one provides:
//! - File picking through the system document picker (Files, iCloud Drive, other apps), in
//!   "import" mode: iOS copies the chosen file into the app's temporary folder and the app reads
//!   that copy.
//! - Saving and folder picking inside the app's Documents folder, which the Files app shows under
//!   "On My iPad > TextureCraft".
//! - Message boxes answer with their safest button, without showing anything.

use std::cell::RefCell;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_ui_kit::{
    UIApplication, UIDocumentPickerDelegate, UIDocumentPickerMode, UIDocumentPickerViewController,
};

use crate::backend::{
    AsyncFilePickerDialogImpl, AsyncFileSaveDialogImpl, AsyncFolderPickerDialogImpl,
    AsyncMessageDialogImpl, DialogFutureType, FilePickerDialogImpl, FileSaveDialogImpl,
    FolderPickerDialogImpl, MessageDialogImpl,
};
use crate::{FileDialog, FileHandle, MessageButtons, MessageDialog, MessageDialogResult};

//
// Waiting for the picker
//

/// What the picker answered: `None` when it was cancelled.
type Picked = Option<Vec<PathBuf>>;

#[derive(Default)]
struct Slot {
    answer: Option<Picked>,
    waker: Option<Waker>,
}

/// The answer's hand-over between the main thread (where the picker lives) and whoever waits.
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Slot>>);

impl Shared {
    fn finish(&self, picked: Picked) {
        let waker = {
            let mut slot = self.0.lock().unwrap();
            slot.answer = Some(picked);
            slot.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// Completes when the picker has answered.
struct Wait(Shared);

impl Future for Wait {
    type Output = Picked;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Picked> {
        let mut slot = (self.0).0.lock().unwrap();
        match slot.answer.take() {
            Some(answer) => Poll::Ready(answer),
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

struct Park(std::thread::Thread);

impl Wake for Park {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = Box::pin(future);
    let waker = Waker::from(Arc::new(Park(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        std::thread::park();
    }
}

//
// The document picker (main thread only)
//

struct Ivars {
    shared: Shared,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RfdIosPickerDelegate"]
    #[ivars = Ivars]
    struct PickerDelegate;

    unsafe impl NSObjectProtocol for PickerDelegate {}

    unsafe impl UIDocumentPickerDelegate for PickerDelegate {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn did_pick(&self, _controller: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            let mut paths = Vec::new();
            for url in urls.iter() {
                if let Some(path) = url.path() {
                    paths.push(PathBuf::from(path.to_string()));
                }
            }
            self.done(Some(paths));
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn was_cancelled(&self, _controller: &UIDocumentPickerViewController) {
            self.done(None);
        }
    }
);

thread_local! {
    /// The picker only holds its delegate weakly, so the delegates live here until they answer.
    static KEEP: RefCell<Vec<Retained<PickerDelegate>>> = const { RefCell::new(Vec::new()) };
}

impl PickerDelegate {
    fn new(mtm: MainThreadMarker, shared: Shared) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(Ivars { shared });
        unsafe { msg_send![super(this), init] }
    }

    fn done(&self, picked: Picked) {
        self.ivars().shared.finish(picked);
        let me: *const PickerDelegate = self;
        KEEP.with(|keep| {
            keep.borrow_mut().retain(|d| !std::ptr::eq(&**d as *const PickerDelegate, me));
        });
    }
}

/// Shows the picker on top of the app's window. Runs on the main thread.
fn present(mtm: MainThreadMarker, multiple: bool, shared: Shared) {
    let delegate = PickerDelegate::new(mtm, shared.clone());

    // Every file: "public.item" is the type all files and folders conform to.
    let types = NSArray::from_retained_slice(&[NSString::from_str("public.item")]);
    #[allow(deprecated)]
    let picker = unsafe {
        UIDocumentPickerViewController::initWithDocumentTypes_inMode(
            mtm.alloc(),
            &types,
            UIDocumentPickerMode::Import,
        )
    };
    unsafe {
        picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        picker.setAllowsMultipleSelection(multiple);
    }

    let app = UIApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    let window = unsafe { app.keyWindow() };
    let root = window.and_then(|window| unsafe { window.rootViewController() });
    let Some(mut top) = root else {
        log::warn!("rfd: no window to show the document picker on");
        shared.finish(None);
        return;
    };
    // Put the picker on top of whatever is already presented.
    while let Some(next) = unsafe { top.presentedViewController() } {
        top = next;
    }

    KEEP.with(|keep| keep.borrow_mut().push(delegate));
    unsafe { top.presentViewController_animated_completion(&picker, true, None) };
}

/// Starts the picker on the main thread; the result arrives through the returned future.
fn start(multiple: bool) -> Wait {
    let shared = Shared::default();
    let for_main = shared.clone();
    DispatchQueue::main().exec_async(move || match MainThreadMarker::new() {
        Some(mtm) => present(mtm, multiple, for_main),
        None => for_main.finish(None),
    });
    Wait(shared)
}

/// Picks and waits. Never from the main thread, which the picker needs free.
fn pick_blocking(multiple: bool) -> Option<Vec<PathBuf>> {
    if MainThreadMarker::new().is_some() {
        log::warn!("rfd: a blocking file picker cannot run on the main thread of an iOS app");
        return None;
    }
    block_on(start(multiple)).filter(|paths| !paths.is_empty())
}

//
// File picker
//

impl FilePickerDialogImpl for FileDialog {
    fn pick_file(self) -> Option<PathBuf> {
        pick_blocking(false).and_then(|paths| paths.into_iter().next())
    }

    fn pick_files(self) -> Option<Vec<PathBuf>> {
        pick_blocking(true)
    }
}

impl AsyncFilePickerDialogImpl for FileDialog {
    fn pick_file_async(self) -> DialogFutureType<Option<FileHandle>> {
        let wait = start(false);
        Box::pin(async move {
            wait.await.and_then(|paths| paths.into_iter().next()).map(FileHandle::from)
        })
    }

    fn pick_files_async(self) -> DialogFutureType<Option<Vec<FileHandle>>> {
        let wait = start(true);
        Box::pin(async move {
            wait.await
                .filter(|paths| !paths.is_empty())
                .map(|paths| paths.into_iter().map(FileHandle::from).collect())
        })
    }
}

//
// Folder picker and save dialog: the app's Documents folder
//

/// The app's Documents folder, created when it is missing.
fn documents() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("HOME")?).join("Documents");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn save_path(dialog: &FileDialog) -> Option<PathBuf> {
    let dir = documents()?;
    let mut name = dialog
        .file_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "untitled".to_owned());
    name = name.replace(['/', '\\'], "_");
    if Path::new(&name).extension().is_none() {
        if let Some(extension) = dialog.filters.first().and_then(|f| f.extensions.first()) {
            name.push('.');
            name.push_str(extension);
        }
    }
    Some(dir.join(name))
}

impl FolderPickerDialogImpl for FileDialog {
    fn pick_folder(self) -> Option<PathBuf> {
        documents()
    }

    fn pick_folders(self) -> Option<Vec<PathBuf>> {
        documents().map(|dir| vec![dir])
    }
}

impl AsyncFolderPickerDialogImpl for FileDialog {
    fn pick_folder_async(self) -> DialogFutureType<Option<FileHandle>> {
        let answer = documents().map(FileHandle::from);
        Box::pin(std::future::ready(answer))
    }

    fn pick_folders_async(self) -> DialogFutureType<Option<Vec<FileHandle>>> {
        let answer = documents().map(|dir| vec![FileHandle::from(dir)]);
        Box::pin(std::future::ready(answer))
    }
}

impl FileSaveDialogImpl for FileDialog {
    fn save_file(self) -> Option<PathBuf> {
        save_path(&self)
    }
}

impl AsyncFileSaveDialogImpl for FileDialog {
    fn save_file_async(self) -> DialogFutureType<Option<FileHandle>> {
        let answer = save_path(&self).map(FileHandle::from);
        Box::pin(std::future::ready(answer))
    }
}

//
// Message dialog: nothing is shown; the safest button answers
//

fn safest(buttons: &MessageButtons) -> MessageDialogResult {
    match buttons {
        MessageButtons::Ok => MessageDialogResult::Ok,
        MessageButtons::OkCustom(label) => MessageDialogResult::Custom(label.clone()),
        MessageButtons::YesNo => MessageDialogResult::No,
        _ => MessageDialogResult::Cancel,
    }
}

impl MessageDialogImpl for MessageDialog {
    fn show(self) -> MessageDialogResult {
        safest(&self.buttons)
    }
}

impl AsyncMessageDialogImpl for MessageDialog {
    fn show_async(self) -> DialogFutureType<MessageDialogResult> {
        Box::pin(std::future::ready(safest(&self.buttons)))
    }
}
