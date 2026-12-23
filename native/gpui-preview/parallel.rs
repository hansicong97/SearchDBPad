// Compiled inside gpui_platform_windows::platform for the optional experiment
// only. All windows, presentation, TSF interfaces and recovery stay on the
// application thread. No raw D3D pointer or borrowed window crosses threads.
use super::*;
use std::os::windows::io::AsRawHandle;
use windows::Win32::UI::TextServices::{CLSID_TF_ThreadMgr, ITfThreadMgr};

struct Activation(ITfThreadMgr);

impl Drop for Activation {
    fn drop(&mut self) {
        // SAFETY: created after a successful Activate on this OLE thread.
        if unsafe { self.0.Deactivate() }.is_err() {
            log::warn!("Could not release the startup TSF activation");
        }
    }
}

fn warm_text_services() {
    // SAFETY: WindowsPlatform::new initialized OLE on this thread. These
    // objects never leave the function. No profile or focus is selected.
    let manager: windows::core::Result<ITfThreadMgr> =
        unsafe { CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER) };
    if let Ok(manager) = manager {
        if unsafe { manager.Activate() }.is_ok() {
            let active = Activation(manager);
            drop(unsafe { active.0.CreateDocumentMgr() });
        }
    }
}

pub(super) fn create(disable: bool) -> Result<GraphicsSession> {
    static FIRST: AtomicBool = AtomicBool::new(true);
    if !FIRST.swap(false, Ordering::Relaxed) || std::env::var_os("SDBP_GP_SERIAL_DEVICE").is_some()
    {
        return GraphicsSession::new(disable);
    }
    let Ok(worker) = std::thread::Builder::new()
        .name("gpui-d3d11".into())
        .spawn(move || GraphicsSession::new(disable))
    else {
        return GraphicsSession::new(disable);
    };
    warm_text_services();
    // No swap chain or app window exists yet. Service synchronous SendMessage
    // traffic from drivers without consuming GPUI's queued messages or input.
    let handle = HANDLE(worker.as_raw_handle());
    loop {
        // SAFETY: the join handle owns this live OS handle until join below.
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(
                Some(&[handle]),
                30_000,
                QS_SENDMESSAGE,
                MWMO_INPUTAVAILABLE,
            )
        };
        if result == WAIT_OBJECT_0 {
            break;
        }
        if result.0 != WAIT_OBJECT_0.0 + 1 {
            return Err(anyhow!("D3D11 startup wait failed or timed out"));
        }
        // SAFETY: the output is valid and PM_NOREMOVE preserves posted messages.
        let mut msg = MSG::default();
        let _ = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE) };
    }
    // Move the Send session exactly once. The worker never draws or presents.
    match worker.join() {
        Ok(Ok(graphics)) => Ok(graphics),
        _ => GraphicsSession::new(disable),
    }
}
