#!/usr/bin/env python3
"""Pin a temporary mobile backend and align it with im-gui's GPUI."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent
REV = "7548ebc4b24f00494af9976af8852c7163ded9ce"
URL = "https://github.com/longbridge/gpui-mobile.git"
source = ROOT / "upstream"
if not source.exists():
    subprocess.run(["git", "clone", URL, str(source)], check=True)
subprocess.run(["git", "checkout", "--detach", REV], cwd=source,
               check=True)
manifest = source / "Cargo.toml"
text = manifest.read_text()
# Align GPUI versions. Input behavior stays as in the pinned source.
text = text.replace('version = "=0.3.10"', 'version = "=0.3.11"')
# This probe does not enable offscreen rendering or the vendor patch.
text = text.replace('"gpui_wgpu/offscreen", ', '')
manifest.write_text(text)
window = source / "src/ios/window.rs"
text = window.read_text()
old = 'WgpuContext::new(metal_instance, &surface, None)'
new = 'WgpuContext::new(metal_instance, &surface, &config, None)'
text = text.replace(old, new)
window.write_text(text)
print(f"mobile source: {REV}; GPUI compatibility override: 0.3.11")
