# Photon's changes to gpui

What [Photon](https://github.com/accreleus/photon) changed in this crate since
`pierreaubert/sotf-3rdparties` at `233ef4e2dccd42e50ed1d5d63c729cbfe8506722`. Each row is one commit of
this branch. The source has a `PHOTON` mark where a change added or altered lines. Drop a change once
upstream carries it. `VENDORED.md` and `PATCHES.md` are upstream's own records against Zed.

| # | File | Change | Why |
|---|---|---|---|
| A1 | `src/window.rs` | On wasm too, a window gives its platform the accessibility callbacks (`a11y_init`) and handles the actions that come back. The three channels are written with `try_send` in place of `send_blocking`; they have no limit, so `try_send` never finds one full | Both were compiled out for wasm, so no tree was ever built there and a browser backend had nothing to show a screen reader. `send_blocking` does not exist on wasm |
