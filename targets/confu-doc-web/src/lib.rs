//! Main-thread document ABI. The host writes a UTF-8 JSON request, calls
//! `confu_doc_request`, then copies a JSON result and any binary engine
//! records. The result buffers are valid until the next request or destroy.

mod session;

use core::ptr;
use session::Session;

/// One document session and its reusable exchange buffers.
pub struct DocHandle {
    session: Session,
    input: Vec<u8>,
    output: Vec<u8>,
    records: Vec<u8>,
}

const MAX_REQUEST: usize = 16 * 1024 * 1024;

/// Creates a session with the factory song.
#[unsafe(no_mangle)]
pub extern "C" fn confu_doc_create() -> *mut DocHandle {
    Box::into_raw(Box::new(DocHandle {
        session: Session::new(),
        input: Vec::new(),
        output: Vec::new(),
        records: Vec::new(),
    }))
}

/// Reserves the request buffer. Null indicates an invalid handle or length.
///
/// # Safety
/// `handle` must be null or a live, exclusively accessed document handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_doc_input(handle: *mut DocHandle, len: u32) -> *mut u8 {
    // SAFETY: the caller guarantees exclusive access.
    let Some(handle) = (unsafe { handle.as_mut() }) else {
        return ptr::null_mut();
    };
    if len as usize > MAX_REQUEST {
        return ptr::null_mut();
    }
    handle.input.resize(len as usize, 0);
    handle.input.as_mut_ptr()
}

/// Runs the request. Zero is success. A nonzero result carries a UTF-8 error
/// in the output buffer, and clears records from the previous request.
///
/// # Safety
/// `handle` must be null or a live, exclusively accessed document handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_doc_request(handle: *mut DocHandle) -> u32 {
    // SAFETY: the caller guarantees exclusive access.
    let Some(handle) = (unsafe { handle.as_mut() }) else {
        return 1;
    };
    let result = core::str::from_utf8(&handle.input)
        .map_err(|_| "request must be UTF-8".to_owned())
        .and_then(|input| handle.session.request(input));
    match result {
        Ok(response) => {
            handle.output = response.body.to_string().into_bytes();
            handle.records = response.records;
            0
        }
        Err(error) => {
            handle.output = error.into_bytes();
            handle.records.clear();
            1
        }
    }
}

/// Decode WAV into canonical PCM. Uses the same input/output buffers as a
/// document request. Run this in the import worker.
///
/// # Safety
/// `handle` must be a live document handle with exclusive access.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_doc_decode_wave(handle: *mut DocHandle) -> u32 {
    // SAFETY: the caller guarantees exclusive access.
    let Some(handle) = (unsafe { handle.as_mut() }) else {
        return 1;
    };
    handle.records.clear();
    match confu_assets::decode_wav(&handle.input) {
        Ok(bytes) => {
            handle.output = bytes;
            0
        }
        Err(message) => {
            handle.output = message.as_bytes().to_vec();
            1
        }
    }
}

/// Validate an incoming canonical sample file on the import worker.
///
/// # Safety
/// `handle` must be a live document handle with exclusive access.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_doc_check_sample(handle: *mut DocHandle) -> u32 {
    // SAFETY: the caller guarantees exclusive access.
    let Some(handle) = (unsafe { handle.as_mut() }) else {
        return 1;
    };
    handle.output.clear();
    match confu_assets::check_canonical(&handle.input) {
        Ok(()) => 0,
        Err(message) => {
            handle.output.extend_from_slice(message.as_bytes());
            1
        }
    }
}

macro_rules! buffer_exports {
    ($ptr:ident, $len:ident, $field:ident) => {
        /// Returns the start of this result buffer.
        ///
        /// # Safety
        /// `handle` must be null or a live document handle.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $ptr(handle: *const DocHandle) -> *const u8 {
            // SAFETY: the caller guarantees the handle is live.
            unsafe { handle.as_ref() }.map_or(ptr::null(), |handle| handle.$field.as_ptr())
        }
        /// Returns the length of this result buffer.
        ///
        /// # Safety
        /// `handle` must be null or a live document handle.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $len(handle: *const DocHandle) -> u32 {
            // SAFETY: the caller guarantees the handle is live.
            unsafe { handle.as_ref() }.map_or(0, |handle| handle.$field.len() as u32)
        }
    };
}

buffer_exports!(confu_doc_output, confu_doc_output_len, output);
buffer_exports!(confu_doc_records, confu_doc_records_len, records);

/// Releases a session.
///
/// # Safety
/// `handle` must be null or a live handle that will never be accessed again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_doc_destroy(handle: *mut DocHandle) {
    if !handle.is_null() {
        // SAFETY: the pointer was created by Box::into_raw and has not been freed.
        unsafe { drop(Box::from_raw(handle)) };
    }
}
