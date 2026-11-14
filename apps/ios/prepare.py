#!/usr/bin/env python3
"""Pin a temporary mobile backend and align it with im-gui's GPUI."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent
REV = "7548ebc4b24f00494af9976af8852c7163ded9ce"
URL = "https://github.com/longbridge/gpui-mobile.git"
source = ROOT / "backend"
if not source.exists():
    subprocess.run(["git", "clone", URL, str(source)], check=True)
subprocess.run(["git", "checkout", "--detach", REV], cwd=source,
               check=True)
manifest = source / "Cargo.toml"
text = manifest.read_text()
# Align the pinned backend with the shared GPUI version.
text = text.replace('version = "=0.3.10"', 'version = "=0.3.11"')
# The client does not enable offscreen rendering or the vendor patch.
text = text.replace('"gpui_wgpu/offscreen", ', '')
manifest.write_text(text)
window = source / "src/ios/window.rs"
text = window.read_text()
old = 'WgpuContext::new(metal_instance, &surface, None)'
new = 'WgpuContext::new(metal_instance, &surface, &config, None)'
text = text.replace(old, new)
# GPUI 0.3.11 inputs request the keyboard through PlatformWindow.
marker = "impl PlatformWindow for IosWindow {"
hooks = """
    fn show_soft_keyboard(&self) {
        self.show_keyboard_with_type(crate::KeyboardType::Default);
    }

    fn hide_soft_keyboard(&self) {
        self.hide_keyboard();
    }
"""
if "fn show_soft_keyboard(" not in text:
    if text.count(marker) != 1:
        raise RuntimeError("pinned iOS window implementation changed")
    text = text.replace(marker, marker + hooks)
window.write_text(text)
platform = source / "src/ios/platform.rs"
text = platform.read_text()
old = ("                let ns_string: *mut AnyObject =\n"
       "                    msg_send![class!(NSString), "
       "stringWithUTF8String: text.as_ptr()];\n"
       "                let _: () = msg_send![pasteboard, "
       "setString: ns_string];")
new = """                let string: *mut AnyObject =
                    msg_send![class!(NSString), alloc];
                let string: *mut AnyObject = msg_send![string,
                    initWithBytes:
                        text.as_ptr().cast::<std::ffi::c_void>(),
                    length: text.len(), encoding: 4_usize
                ];
                let _: () = msg_send![pasteboard, setString: string];
                let _: () = msg_send![string, release];"""
if old not in text and new not in text:
    raise RuntimeError("pinned clipboard implementation changed")
platform.write_text(text.replace(old, new))
print(f"mobile source: {REV}; GPUI compatibility override: 0.3.11")
