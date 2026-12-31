# Teleion Rust Node-Layer Cinema Forge (Wave 24)

An offline-first, zero-dependency Rust cinema optics compositor, AP-R16 Anti-Cartoon Guard v2 verifier, SHA-256 WAL multi-agent Kanban engine, and darkroom browser studio.

---

## Core Architecture

Every compiled binary and web surface operates **100% offline** with **zero external CDNs**, **zero external font requests**, and **zero hardcoded home paths**.

```text
wave24-rust-node-layer-cinema-forge/
├── Cargo.toml                              # Rust workspace manifest (edition 2021)
├── build_rust.sh                           # Compiles & unit-tests all release binaries into target/release/
├── crates/
│   ├── teleion-core/                       # Pure Rust AgX, Kodak 2383, OKLab, Guided Filter, Halation, SDF type, SHA-256
│   ├── teleion-audio/                      # 48 kHz ITU-R BS.1770-4 procedural cinema audio DSP (teleion-audio-rs)
│   ├── teleion-guard/                      # AP-R16 6-node Anti-Cartoon Photoreal Guard v2 (teleion-guard-rs)
│   ├── teleion-queue/                      # SHA-256 WAL Kanban & 1-Baton Render Lock (teleion-queue-rs)
│   ├── teleion-nodegraph/                  # OmniNode >> // | DAG image & layer engine (teleion-nodegraph-rs)
│   └── teleion-social-render/              # 9:16 Reels, 16:9 Master & 4:5 Carousel frame forge
├── graphs/                                 # Declarative OmniNode DAG presets (*.json)
├── renders/                                # Rendered Reels, Masters, 4:5 Carousels, Proof Sheets, WAVs & live_preview.png
├── reports/                                # Rust vs. Python Guard v2 speed & parity benchmarks
├── state/                                  # Durable WAL Kanban board snapshots (kanban_board.json)
├── serve_rust_forge.py                     # Stdlib-only ThreadingHTTPServer + HTTP 206 Range streaming + Rust API bridge
└── Teleion-Rust-Node-Layer-Studio.html     # Self-contained Dieter-Rams darkroom interactive workbench UI
```

---

## Quickstart

### 1. Build & Self-Test the Rust Binaries

```bash
./build_rust.sh
```

Release binaries are written into `target/release/`:
- `target/release/libteleion_core.rlib`
- `target/release/teleion-nodegraph-rs`
- `target/release/teleion-guard-rs`
- `target/release/teleion-queue-rs`
- `target/release/teleion-audio-rs`
- `target/release/teleion-social-render-rs`

### 2. Verify the Offline Studio Server

Run the built-in ephemeral self-test (binds to port `0`, checks `/`, `/favicon.ico`, `/api/overview`, `/api/nodes`, `/api/graph/<preset>`, HTTP `206 Partial Content` Range streaming, and path-traversal blocking):

```bash
python3 serve_rust_forge.py --self-test
```

### 3. Launch the Interactive Studio

```bash
python3 serve_rust_forge.py --port 8824
```

Open `http://127.0.0.1:8824/` in any modern browser.

---

## Interactive Studio Tabs

1. **01 · Node-Layer Workbench**
   - **Interactive SVG DAG Canvas**: Renders OmniNode sequential (`>>`), parallel (`//`), and merge (`|`) pipelines with glowing cubic Bezier patch cables, draggable nodes, and a live Node Inspector displaying Rust crate functions and parameters.
   - **Wave 23 Source Optical Plates**: Dynamically discovers source plates from the sibling `../wave23-cross-agent-expansion-20261231/` archive via the read-only `/media-wave23/` mount.
   - **Tactile Layer Controls**: Live faders for Kodak 2383 strength, Guided Detail Restore boost, 35mm Film Halation, 35mm Film Grain, Lens Vignette (clamped `<= 0.25`), Before/After Wipe Split, timecode `t`, and SDF Kinetic Hook Headline.
   - **Optical Wipe Preview & Live Guard v2 Strip**: Drag directly over the preview frame to compare Raw vs. Rust Composite while viewing live `Composite Score`, `OKLab P90`, `Shannon Bits`, `1/f^β Slope`, `Rust / Guard ms`, and copyable `SHA-256` digest.

2. **02 · Social Content Factory (9:16 · 16:9 · 4:5)**
   - **9:16 Vertical Reels Theater**: Mobile device frames streaming MP4 reels via zero-copy HTTP 206 Range requests, paired with downloadable `.srt`/`.vtt` captions and one-click Hook/Caption copy buttons for YouTube Shorts, Instagram Reels, TikTok, and X/LinkedIn.
   - **16:9 Master Showcase**: Full-width cinema screening bay with subtitle track support.
   - **5-Slide 4:5 Editorial Carousel Viewer**: Keyboard/button navigable 4:5 frame viewer with filmstrip selector and full-frame lightbox.
   - **Proof Contact Sheets & Audio Stems**: Zoomable before/after contact sheets and playable 48 kHz `.wav` audio masters.

3. **03 · Guard v2 Speed & Parity Lab**
   - Loads `reports/rust_vs_python_guard_benchmark.json` dynamically.
   - Visual horizontal bar comparison of `teleion-guard-rs` vs. Python `anti_cartoon_guard_graph.py` wall-clock milliseconds, exact speedup multiplier, all 6 AP-R16 DAG node metrics, and a live audit ledger combining benchmarked plates with interactive Tab 1 previews.

4. **04 · Durable WAL Multi-Agent Kanban**
   - 5-column Kanban (`Backlog`, `Claimed`, `Rendering [1-Baton Lock]`, `QA Gate`, `Shipped`) backed live by `teleion-queue-rs` and `state/kanban_board.json`.
   - Displays SHA-256 WAL chain integrity status, head digest, single-baton render lock holder, quick task append form, and lane transitions.

---

## Backend HTTP API Reference (`serve_rust_forge.py`)

| Method & Path | Description |
| --- | --- |
| `GET /` | Serves `Teleion-Rust-Node-Layer-Studio.html` |
| `GET /favicon.ico` | Serves inline darkroom SVG emblem (`200 OK`, zero 404 console errors) |
| `GET /media-wave23/<relpath>` | Read-only virtual mount to `../wave23-cross-agent-expansion-20261231/<relpath>` with strict `.resolve().is_relative_to(...)` containment |
| `GET /renders/<relpath>` | Static media delivery with `Accept-Ranges: bytes` and zero-copy `os.sendfile` HTTP `206 Partial Content` streaming for `.mp4`, `.wav`, and assets |
| `GET /api/overview` | Live discovery of compiled Rust binaries, `graphs/*.json`, Wave 23 stills, `renders/*`, Guard benchmark JSON, and Kanban board |
| `GET /api/nodes` | Queries `target/release/teleion-nodegraph-rs --list-nodes` (with `teleion-core` operator catalog fallback) |
| `GET /api/graph/<filename>` | Safely loads a preset graph JSON from `graphs/` (with core preset fallback) |
| `POST /api/render-preview` | Serialized via `threading.Lock()` (1 concurrent Rust render); runs `teleion-nodegraph-rs` into `renders/live_preview.png` and audits via `teleion-guard-rs --image renders/live_preview.png` |
| `POST /api/kanban/add` | Appends a task through `teleion-queue-rs` and returns the refreshed WAL board |
| `POST /api/kanban/move` | Transitions a task across lanes through `teleion-queue-rs`, preserving the `1-Baton Lock` on `Rendering` |

### `POST /api/render-preview` Request Payload

```json
{
  "source": "wave23a_kinetic_architectural_atrium/renders/p0_hero_cathedral_sunbeam.png",
  "graph": "01_brutalist_kodak_2383.json",
  "t": 0.0,
  "overrides": {
    "kodak_strength": 0.78,
    "halation_strength": 0.32,
    "guided_boost": 0.45,
    "grain_amount": 0.024,
    "vignette": 0.16,
    "split_pos": 0.50,
    "headline": "PURE RUST CINEMA OPTICS"
  }
}
```

---

## Verification & Hygiene Guarantees

- **Server Concurrency**: `ThreadingHTTPServer` with `request_queue_size = 128`, `allow_reuse_address = True`, serialized `RENDER_LOCK` and `KANBAN_LOCK`.
- **Range Streaming**: Full RFC 7233 `bytes=start-end`, `bytes=start-`, and `bytes=-suffix` support returning `206 Partial Content` (or `416 Range Not Satisfiable`) with kernel zero-copy `os.sendfile` and automatic buffered fallback.
- **Path Safety**: Every static and `/media-wave23/` lookup rejects null bytes, `..` segments, and symlink escapes outside the allowed root via `.resolve().is_relative_to(...)`.
- **Zero Hardcoded Paths / Zero CDNs**: All filesystem roots derive from `Path(__file__).resolve().parent`; the HTML studio contains zero remote links, scripts, stylesheets, or font URLs.
