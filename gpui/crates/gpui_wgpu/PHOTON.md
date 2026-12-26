# Photon's changes to gpui_wgpu

What [Photon](https://github.com/accreleus/photon) changed in this crate since
`pierreaubert/sotf-3rdparties` at `233ef4e2dccd42e50ed1d5d63c729cbfe8506722`. Each row is one commit of
this branch. The source has a `PHOTON` mark where a change added or altered lines; G3 is the licence
file and has none. Drop a change once upstream carries it. `VENDORING.md` and `PATCHES.md` are
upstream's own records against Zed.

| # | File | Change | Why |
|---|---|---|---|
| G1 | `src/shaders.wgsl` (`PHOTON`) | The shadow section is Zed v1.25.2's: the 112-byte `Shadow` struct (`element_bounds`, `element_corner_radii`, `inset`, `pad`), inset shadows, and a blur-0 path | `gpui::scene::Shadow` grew to 112 bytes but the WGSL struct stopped at `color` (72 bytes): every shadow after the first in a batch read garbage (solid cyan blocks). This hits every `gpui_wgpu` target, Linux too |
| G2 | `src/wgpu_renderer.rs` (`PHOTON`) | On wasm, a transparent surface asks for `PreMultiplied` alpha | wgpu's WebGPU backend reports only `Opaque` in the capabilities though every WebGPU canvas accepts premultiplied |
| G3 | `LICENSE-APACHE` | The licence text, byte for byte that of `gpui/crates/gpui_web/LICENSE-APACHE`, in place of a symbolic link | The link named `../gpui/LICENSE-APACHE`, which is one line of text naming a path, so the crate had no licence text |
