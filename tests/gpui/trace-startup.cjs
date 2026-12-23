'use strict'

// Invoke with the same compiler, target cache and shaders as windows.ps1.
// Instrument private GPUI/DXGI boundaries only in temporary crate copies.
// No patch or trace hook is linked into the benchmark or distribution.
const fs = require('node:fs')
const path = require('node:path')
const { execFileSync } = require('node:child_process')
const assert = require('node:assert/strict')
const root = path.resolve(__dirname, '../..')
const work = path.join(root, '.orca/gpui-startup')
fs.mkdirSync(work, {recursive:true})
const dir = fs.mkdtempSync(path.join(work, 'trace-'))
const project = path.join(root, 'native/gpui-preview')
const src = path.join(process.env.CARGO_HOME, 'registry/src')
const reg = path.join(src, fs.readdirSync(src).find(d => d.startsWith('index.crates.io-')))
const slash = s => s.replaceAll('\\', '/')
console.log(dir)
for (const name of ['src','Cargo.lock']) fs.cpSync(path.join(project, name), path.join(dir, name), { recursive: true })
let manifest = fs.readFileSync(path.join(project, 'Cargo.toml'), 'utf8')
  .replace('../transport', slash(path.join(root, 'native/transport'))) + '\n[patch.crates-io]\n'
for (const name of ['gpui_platform_windows', 'gpui_renderer_d3d11']) {
  fs.cpSync(path.join(reg, name + '-0.3.0'), path.join(dir, name), { recursive: true })
  manifest += name + ' = { path = "' + name + '" }\n'
}
fs.writeFileSync(path.join(dir, 'Cargo.toml'), manifest)
function instrument(file, anchors) {
  const full = path.join(dir, file)
  let code = fs.readFileSync(full, 'utf8')
  for (const [label, anchor] of Object.entries(anchors)) {
    // Initial creation precedes the near-identical device recovery path.
    assert.ok(code.includes(anchor), label)
    code = code.replace(anchor, 'eprintln!("TRACE ' + label + ' {}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros());\n' + anchor)
  }
  fs.writeFileSync(full, code)
}
instrument('gpui_platform_windows/src/platform.rs', {
  gpu: 'let graphics = GraphicsSession::new(self.disable_direct_composition)?;',
  attached: 'self.begin_vsync_thread(device_monitor);',
  open: 'let window = WindowsWindow::new(handle, options, self.generate_creation_info()?)?;',
  created: 'let handle = window.get_raw_handle();'
})
instrument('gpui_renderer_d3d11/src/directx_devices.rs', {
  factory: 'let debug_layer_available = check_debug_layer_available();',
  adapter: 'let (adapter, device, device_context, feature_level) =',
  device: 'if let Some(device) = get_device(',
  configured: 'match feature_level {'
})
instrument('gpui_platform_windows/src/window.rs', {
  create: 'let creation_result = unsafe {',
  font: 'let font_params = system_font_rendering_params();',
  renderer: 'let renderer = graphics.create_renderer(hwnd, font_params)?;',
  rendered: 'let callbacks = Callbacks::default();',
  manipulation: 'let direct_manipulation = DirectManipulationHandler::new(hwnd, scale_factor)',
  state: 'Ok(Rc::new(Self {\n            hwnd,',
  registered: 'register_drag_drop(&this)?;',
  placement: 'if params.show {',
  placed: 'Ok(Self { inner: this })'
})
instrument('gpui_renderer_d3d11/src/directx_renderer.rs', {
  resources: 'let resources = DirectXResources::new(&devices, 1, 1, hwnd, disable_direct_composition)',
  pipelines: 'let pipelines = DirectXRenderPipelines::new(&devices.device)',
  composition: 'let direct_composition = if disable_direct_composition {\n            None'
})
// Measure nested work dispatched by SetWindowPlacement, including default
// processing. Never capture message payloads, keystrokes or typed strings.
const events = path.join(dir, 'gpui_platform_windows/src/events.rs')
const handler = 'let handled = match msg {'
const srcEvents = fs.readFileSync(events, 'utf8')
assert.equal(srcEvents.split(handler).length, 2)
fs.writeFileSync(events, srcEvents.replace(handler, `
    struct WindowEvent(u32, std::time::Instant, u128);
    impl Drop for WindowEvent {
        fn drop(&mut self) {
            let us = self.1.elapsed().as_micros();
            if us > 250 {
                eprintln!("WINDOW {} {} {}", self.0, self.2, us);
            }
        }
    }
    let _timing = WindowEvent(msg, std::time::Instant::now(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros());
    ${handler}`))
instrument('gpui_platform_windows/src/events.rs', {
  resize: 'self.state.renderer.borrow_mut().resize(device_size);',
  resized: 'if let Some(mut callback) = self.state.callbacks.resize.take()'
})
if (process.argv.includes('--text-services')) {
  // Diagnostic copy only. Measure a local TSF activation before the first
  // HWND is shown. Do not change keyboard profiles, IME mode or global focus.
  const win = path.join(dir,'gpui_platform_windows')
  const toml = path.join(win,'Cargo.toml')
  const platform = path.join(win,'src/platform.rs')
  fs.writeFileSync(toml,fs.readFileSync(toml,'utf8').replace('"Win32_UI_Input_Ime",',
    '"Win32_UI_Input_Ime", "Win32_UI_TextServices",'))
  const before = 'self.connect_initially();'
  const code = fs.readFileSync(platform,'utf8')
  assert.equal(code.split(before).length,2)
  const activation = `
      use windows::Win32::UI::TextServices::{CLSID_TF_ThreadMgr,ITfThreadMgr};
      // WindowsPlatform::new initialized OLE on the current thread.
      // Both calls stay on that thread. No user text or input is generated.
      let clock = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros();
      eprintln!("TRACE tsfStart {}",clock());
      let manager: windows::core::Result<ITfThreadMgr> = unsafe {
          CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER)
      };
      if let Ok(manager) = manager {
          if unsafe { manager.Activate() }.is_ok() {
              eprintln!("TRACE tsfActive {}",clock());
              drop(unsafe { manager.CreateDocumentMgr() });
              let _ = unsafe { manager.Deactivate() };
          }
      }
      eprintln!("TRACE tsfEnd {}",clock());`
  if (process.argv.includes('--gpu-worker')) {
    // First launch only. Keep all TSF calls on the OLE thread.
    const create = 'let graphics = GraphicsSession::new(self.disable_direct_composition)?;'
    assert.equal(code.split(create).length,2)
    fs.writeFileSync(platform,code.replace(create,`
      static FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
      let disable = self.disable_direct_composition;
      let graphics = if FIRST.swap(false, std::sync::atomic::Ordering::Relaxed) {
          let worker = std::thread::Builder::new().spawn(move || GraphicsSession::new(disable))?;
          ${activation}
          worker.join().expect("GPU worker")?
      } else { GraphicsSession::new(disable)? };`))
  } else if (process.argv.includes('--tsf-worker')) {
    fs.writeFileSync(platform,code.replace(before,`
      let _worker = std::thread::spawn(|| {
          use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
          if unsafe { OleInitialize(None) }.is_ok() {
              ${activation}
              unsafe { OleUninitialize() }
          }
      });
      ${before}`))
  } else fs.writeFileSync(platform,code.replace(before,activation + '\n' + before))
}
execFileSync('cargo', ['build', '--offline', '--release', '--features', 'probe'], { cwd: dir, stdio: 'inherit' })
fs.copyFileSync(path.join(process.env.CARGO_TARGET_DIR, 'release/searchdbpad-gpui.exe'),
  path.join(dir, 'searchdbpad-gpui-probe.exe'))
