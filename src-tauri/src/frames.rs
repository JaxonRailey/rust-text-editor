//! Tells the interface when a site refuses to be shown in the "Browser" tab. The interface
//! cannot know it: a refused page looks like any other page of another origin.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use tauri::{AppHandle, Emitter, Manager};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{NavigationCompletedEventHandler, NavigationStartingEventHandler, take_pwstr};
use windows_core::{BOOL, Interface, PWSTR, Result};

/// Sends `page-refused`, with the address, for each page that does not let itself be framed.
pub fn watch(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let app = app.clone();
    // Without these events the tab still works: only the notice is missing.
    let _ = window.with_webview(move |webview| {
        let _ = unsafe { webview.controller().CoreWebView2() }.and_then(|core| listen(&core, app));
    });
}

/// The events of the single frame stop at the first page: only those of the webview also
/// tell about the links. They come from the frames inside a page too, such as ads.
fn listen(core: &ICoreWebView2, app: AppHandle) -> Result<()> {
    // Only the start tells the address. A redirect starts again with the same id.
    let started = Rc::new(RefCell::new(HashMap::<u64, String>::new()));
    let addresses = started.clone();
    let starting = NavigationStartingEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let (mut id, mut uri) = (0, PWSTR::null());
        unsafe {
            args.NavigationId(&mut id)?;
            args.Uri(&mut uri)?;
        }
        addresses.borrow_mut().insert(id, take_pwstr(uri));
        Ok(())
    }));
    let completed = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let (mut id, mut ok, mut error, mut status) = (0, BOOL(0), Default::default(), 0);
        unsafe { args.NavigationId(&mut id)? };
        let url = started.borrow_mut().remove(&id);
        unsafe {
            args.IsSuccess(&mut ok)?;
            args.WebErrorStatus(&mut error)?;
            args.cast::<ICoreWebView2NavigationCompletedEventArgs2>()?
                .HttpStatusCode(&mut status)?;
        }
        if let Some(url) = url.filter(|_| refused(ok.as_bool(), error, status)) {
            let _ = app.emit_to("main", "page-refused", url);
        }
        Ok(())
    }));
    let mut token = 0;
    unsafe {
        core.add_FrameNavigationStarting(&starting, &mut token)?;
        core.add_FrameNavigationCompleted(&completed, &mut token)
    }
}

/// The site has answered well, yet the page is not there and no error says why. A page with
/// an HTTP error also counts as failed, but it is usually in view: it is not told apart.
fn refused(ok: bool, error: COREWEBVIEW2_WEB_ERROR_STATUS, status: i32) -> bool {
    !ok && error == COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN && (200..300).contains(&status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_refusal_from_other_failures() {
        let unknown = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
        assert!(refused(false, unknown, 200));
        assert!(!refused(true, unknown, 200));
        // A page not found, a closed port, a load stopped halfway.
        assert!(!refused(false, unknown, 404));
        assert!(!refused(false, unknown, 0));
        assert!(!refused(
            false,
            COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED,
            0
        ));
    }
}
