# Photon's changes to gpui_web

What [Photon](https://github.com/accreleus/photon) changed in this crate since
`pierreaubert/sotf-3rdparties` at `233ef4e2dccd42e50ed1d5d63c729cbfe8506722`. Each row is one commit of
this branch. The source has a `PHOTON` mark where a change added or altered lines; W1 only removes
lines and has none. Drop a change once upstream carries it. `VENDORED.md` is upstream's own record
against Zed.

There is no W4: it was about the manifest of a copy outside this repository.

| # | File | Change | Why |
|---|---|---|---|
| W1 | `src/events.rs`, `src/window.rs` | The `active_pointer` filters in `pointerup`/`pointermove` and the field are removed (byte-identical to Zed v1.25.2's `events.rs`) | `pointerdown` never set `active_pointer`, so every mouse-up was dropped and no click completed |
| W2 | `src/window.rs` | `set_background_appearance` switches the renderer's transparency; `background_appearance` reports it | It was a no-op, so the canvas was always opaque and the session's `<video>` under it could not show through |
| W3 | `src/platform.rs`, `Cargo.toml` (two `web-sys` features) | `gpui:graphics-ready` (detail: the backend) and `gpui:graphics-unavailable` (detail: the error) `CustomEvent`s on `document` | The page falls back to the classic web app when graphics cannot start; before, the only sign was a `<p>` appended to the body |
| W5 | `src/platform.rs` | Once graphics start, a half-second watch of the context's `device_lost()`; the first time it is set, a `gpui:device-lost` `CustomEvent` on `document` | A lost device was only logged: the renderer's `recover` needs a blocking adapter request a browser cannot make, so the canvas froze with no sign to the page |
