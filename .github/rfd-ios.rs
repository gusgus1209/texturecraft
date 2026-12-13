//! iOS backend for rfd, added by the TextureCraft iPad build.
//!
//! rfd has no iOS backend, so the crate does not compile for iOS. This one shows no dialog at
//! all: every file picker answers "cancelled" and every message box answers `Cancel`. A real
//! picker (the system document picker) replaces it later.

use std::path::PathBuf;

use crate::backend::{
    AsyncFilePickerDialogImpl, AsyncFileSaveDialogImpl, AsyncFolderPickerDialogImpl,
    AsyncMessageDialogImpl, DialogFutureType, FilePickerDialogImpl, FileSaveDialogImpl,
    FolderPickerDialogImpl, MessageDialogImpl,
};
use crate::{FileDialog, FileHandle, MessageDialog, MessageDialogResult};

fn unavailable(what: &str) {
    log::warn!("rfd: {what} is not available on iOS yet; answering as cancelled");
}

//
// File picker
//

impl FilePickerDialogImpl for FileDialog {
    fn pick_file(self) -> Option<PathBuf> {
        unavailable("the file picker");
        None
    }

    fn pick_files(self) -> Option<Vec<PathBuf>> {
        unavailable("the file picker");
        None
    }
}

impl AsyncFilePickerDialogImpl for FileDialog {
    fn pick_file_async(self) -> DialogFutureType<Option<FileHandle>> {
        unavailable("the file picker");
        Box::pin(std::future::ready(None))
    }

    fn pick_files_async(self) -> DialogFutureType<Option<Vec<FileHandle>>> {
        unavailable("the file picker");
        Box::pin(std::future::ready(None))
    }
}

//
// Folder picker
//

impl FolderPickerDialogImpl for FileDialog {
    fn pick_folder(self) -> Option<PathBuf> {
        unavailable("the folder picker");
        None
    }

    fn pick_folders(self) -> Option<Vec<PathBuf>> {
        unavailable("the folder picker");
        None
    }
}

impl AsyncFolderPickerDialogImpl for FileDialog {
    fn pick_folder_async(self) -> DialogFutureType<Option<FileHandle>> {
        unavailable("the folder picker");
        Box::pin(std::future::ready(None))
    }

    fn pick_folders_async(self) -> DialogFutureType<Option<Vec<FileHandle>>> {
        unavailable("the folder picker");
        Box::pin(std::future::ready(None))
    }
}

//
// Save dialog
//

impl FileSaveDialogImpl for FileDialog {
    fn save_file(self) -> Option<PathBuf> {
        unavailable("the save dialog");
        None
    }
}

impl AsyncFileSaveDialogImpl for FileDialog {
    fn save_file_async(self) -> DialogFutureType<Option<FileHandle>> {
        unavailable("the save dialog");
        Box::pin(std::future::ready(None))
    }
}

//
// Message dialog
//

impl MessageDialogImpl for MessageDialog {
    fn show(self) -> MessageDialogResult {
        unavailable("the message box");
        MessageDialogResult::Cancel
    }
}

impl AsyncMessageDialogImpl for MessageDialog {
    fn show_async(self) -> DialogFutureType<MessageDialogResult> {
        unavailable("the message box");
        Box::pin(std::future::ready(MessageDialogResult::Cancel))
    }
}
