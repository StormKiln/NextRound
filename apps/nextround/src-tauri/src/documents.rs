//! iOS document picker. Unlike the modal macOS panels it finishes asynchronously, through a callback.
use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    sync::mpsc,
};

type Outcome = Result<Option<Vec<u8>>, String>;
type Done = extern "C" fn(*mut c_void, c_int, *const u8, usize, *const c_char);
extern "C" {
    fn nr_document(
        saving: c_int,
        csv: c_int,
        name: *const c_char,
        bytes: *const u8,
        length: usize,
        limit: usize,
        done: Done,
        context: *mut c_void,
    );
}
struct Pending<G> {
    sender: mpsc::Sender<Outcome>,
    failure: &'static str,
    // Held until the picker closes so a second request is refused.
    _guard: G,
}
extern "C" fn done<G>(
    context: *mut c_void,
    status: c_int,
    bytes: *const u8,
    length: usize,
    message: *const c_char,
) {
    // The native side reports exactly once, so ownership returns here exactly once.
    let pending = unsafe { Box::from_raw(context.cast::<Pending<G>>()) };
    let outcome = match status {
        1 if bytes.is_null() => Ok(Some(Vec::new())),
        1 => Ok(Some(
            unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec(),
        )),
        0 => Ok(None),
        _ if message.is_null() => Err(pending.failure.into()),
        _ => Err(unsafe { CStr::from_ptr(message) }
            .to_string_lossy()
            .into_owned()),
    };
    let _ = pending.sender.send(outcome);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Json,
    Csv,
}
pub struct Request {
    pub kind: Kind,
    pub name: CString,
    /// Contents to export, or `None` to open a file.
    pub contents: Option<String>,
    pub limit: usize,
    pub failure: &'static str,
}
pub async fn present<G: Send + 'static>(
    app: tauri::AppHandle,
    request: Request,
    guard: G,
) -> Outcome {
    let (sender, receiver) = mpsc::channel();
    app.run_on_main_thread(move || {
        let bytes = request.contents.as_deref().unwrap_or("").as_bytes();
        let pending = Box::new(Pending {
            sender,
            failure: request.failure,
            _guard: guard,
        });
        unsafe {
            nr_document(
                request.contents.is_some().into(),
                (request.kind == Kind::Csv).into(),
                request.name.as_ptr(),
                bytes.as_ptr(),
                bytes.len(),
                request.limit,
                done::<G>,
                Box::into_raw(pending).cast(),
            )
        }
    })
    .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || receiver.recv())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| "The file dialog closed unexpectedly. Try again.".to_string())?
}
