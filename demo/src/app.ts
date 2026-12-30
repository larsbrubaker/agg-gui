// agg-gui demo — Phase 8 frontend (WebGL2)
//
// The WASM module renders the full UI via WebGL2 directly to the canvas.
// render() returns void — GL writes to the canvas; we no longer use 2D ctx.
// A requestAnimationFrame loop drives the cube animation continuously.

import { setupScreenShare, tickScreenShare } from "./screen_share";

type RenderFn      = (width: number, height: number, frame_ms: number) => void;
// Mouse events carry the DOM event's modifier keys (shift, ctrl, alt, meta):
// demo-wasm hands them to agg-gui with each move, press and release.
type MouseXYFn     = (x: number, y: number, shift: boolean, ctrl: boolean, alt: boolean, meta: boolean) => void;
type MouseXYBFn    = (x: number, y: number, button: number, shift: boolean, ctrl: boolean, alt: boolean, meta: boolean) => void;
type WheelFn       = (x: number, y: number, delta_y: number) => void;
type KeyFn         = (key: string, shift: boolean, ctrl: boolean, alt: boolean, meta: boolean) => void;
type VoidFn        = () => void;
type ClipGetFn     = () => string | null;
type ClipSetFn     = (text: string) => void;
type BoolFn        = () => boolean;
type StringFn      = () => string;
type OptionalStringFn = () => string | null;
type InstallFontFn = (name: string, primary: Uint8Array, icons: Uint8Array, emoji: Uint8Array) => boolean;
type SetPlatformFn = (platform: string, pointerCoarse: boolean) => void;

let wasmModule: Record<string, unknown> | null = null;
const fontFetchCache = new Map<string, Promise<Uint8Array>>();
let fontDrainRunning = false;

// --- Canvas setup ---
// The WASM module calls getContext("webgl2") on this element internally.
// We must NOT call getContext("2d") here — a canvas can only have one context.

const canvas    = document.getElementById("canvas") as HTMLCanvasElement;
const loadingEl = document.getElementById("loading")!;
const loadingTextEl = document.getElementById("loading-text")!;
const mobileTextInput = document.createElement("textarea");
mobileTextInput.setAttribute("aria-hidden", "true");
mobileTextInput.setAttribute("autocomplete", "off");
mobileTextInput.setAttribute("autocorrect", "off");
mobileTextInput.setAttribute("autocapitalize", "off");
mobileTextInput.setAttribute("spellcheck", "false");
mobileTextInput.inputMode = "text";
Object.assign(mobileTextInput.style, {
  position: "fixed",
  left: "0",
  top: "0",
  width: "1px",
  height: "1px",
  opacity: "0",
  pointerEvents: "none",
  zIndex: "-1",
});
document.body.appendChild(mobileTextInput);

// --- Canvas size helper ---

// Track the last DPR we published into WASM so we only re-set on change.
// `window.devicePixelRatio` can shift when the browser zooms, the OS scale
// changes, or the tab moves to a different-DPI monitor.
let lastDpr = 0;

// Android Chrome measures 100vh with its address bar hidden, so a wrapper
// sized with it (index.html uses 100dvh, but a page embedding this harness may
// not) is taller than the window while the bar shows, and the app's bottom,
// where the on-screen keyboard sits, is under the screen's edge. Cap the
// wrapper at the window's bottom (innerHeight: the layout viewport, which
// follows the bar but not a pinch zoom) so the canvas, and the app's height,
// are what the user sees. agg-gui-web-shell does the same for its apps
// (web/viewport_fit.rs). A max-height only removes the part below the window,
// and the page is never scrolled.
let wrapCap: number | null = null;

function capToVisibleViewport(wrap: HTMLElement): void {
  const room = window.innerHeight - wrap.getBoundingClientRect().top;
  const cap = Number.isFinite(room) && room > 0 ? room : null;
  if (cap === wrapCap) return;
  wrapCap = cap;
  if (cap === null) wrap.style.removeProperty("max-height");
  else wrap.style.maxHeight = `${cap}px`;
}

// The bar showing or hiding (or any window resize) changes the cap: the next
// animation frame renders at the new size even if nothing else wants a draw.
let viewportChanged = false;
window.addEventListener("resize", () => { viewportChanged = true; });

function updateCanvasSize(): boolean {
  const wrap = canvas.parentElement!;
  capToVisibleViewport(wrap);
  const dpr  = window.devicePixelRatio || 1;
  const w    = Math.floor(wrap.clientWidth  * dpr);
  const h    = Math.floor(wrap.clientHeight * dpr);

  if (canvas.width !== w || canvas.height !== h) {
    canvas.width  = w;
    canvas.height = h;
  }
  if (wasmModule && dpr !== lastDpr) {
    lastDpr = dpr;
    const setDpr = wasmModule["set_device_pixel_ratio"] as ((d: number) => void) | undefined;
    if (setDpr) setDpr(dpr);
  }
  return w > 0 && h > 0;
}

function detectClientPlatform(): string {
  // Pass the platform name and the full UA string — both the OS-family
  // detector (Cmd vs. Ctrl) and the input-profile detector (mobile-touch
  // keyboard) live in agg-gui and parse the same string. The UA backs up a
  // platform name they don't know (Chrome reports "iOS" for an iPhone).
  const nav = navigator as Navigator & { userAgentData?: { platform?: string } };
  const hint = [nav.userAgentData?.platform, navigator.userAgent || navigator.platform]
    .filter((s) => s)
    .join(" ");
  return hint || "other";
}

function detectPointerCoarse(): boolean {
  // `(pointer: coarse)` is true on touch-primary devices (phones,
  // tablets), false on mouse / trackpad. iPad-mode Safari hides "iPad"
  // from the UA, so this is the only reliable signal there.
  return typeof window.matchMedia === "function"
    ? window.matchMedia("(pointer: coarse)").matches
    : false;
}

// --- Render ---

// Frame time of the previous render call, displayed in the GL status overlay.
// Using the previous frame's time (like the native path) avoids the overhead
// of the overlay itself appearing in its own measurement.
let lastFrameMs = 0;

function render() {
  if (!wasmModule) return;
  if (!updateCanvasSize()) return;

  const t0 = performance.now();
  (wasmModule["render"] as RenderFn)(canvas.width, canvas.height, lastFrameMs);
  lastFrameMs = performance.now() - t0;
}

// --- Animation loop (reactive) ---
//
// The loop runs every rAF tick but only calls into the WASM render when the
// module reports that a draw is actually needed — an event arrived, the
// cube is animating, a text field is focused, or a screenshot was requested.
// Matches the native harness's Wait / WaitUntil behaviour so idle windows
// don't burn CPU / GPU for no reason.

// Screen-share state and the WebRTC transport live in `./screen_share.ts`.
// `tickScreenShare` runs the receiver's command pump and, in sender-streaming
// mode, owns the throttled render+capture for this tick.

function animationLoop(now: number) {
  if (wasmModule) {
    void drainPendingFontRequests();
    // In sender-streaming mode screen share renders itself (throttled) and
    // returns true; otherwise fall through to the normal reactive render.
    if (!tickScreenShare(now, render)) {
      const needs = (wasmModule["needs_draw"] as (() => boolean) | undefined);
      if (!needs || needs() || viewportChanged) {
        viewportChanged = false;
        render();
      }
    }
  }
  requestAnimationFrame(animationLoop);
}

// --- Canvas coordinate helper ---

function canvasPos(e: MouseEvent): [number, number] {
  const rect = canvas.getBoundingClientRect();
  const dpr  = window.devicePixelRatio || 1;
  return [(e.clientX - rect.left) * dpr, (e.clientY - rect.top) * dpr];
}

// --- Event forwarding ---

canvas.addEventListener("mousemove", (e) => {
  if (!wasmModule) return;
  const [x, y] = canvasPos(e);
  (wasmModule["on_mouse_move"] as MouseXYFn)(x, y, e.shiftKey, e.ctrlKey, e.altKey, e.metaKey);
  // render() will fire on the next rAF tick; no extra call needed.
});

canvas.addEventListener("mousedown", (e) => {
  if (!wasmModule) return;
  e.preventDefault();
  canvas.focus();
  const [x, y] = canvasPos(e);
  (wasmModule["on_mouse_down"] as MouseXYBFn)(x, y, e.button, e.shiftKey, e.ctrlKey, e.altKey, e.metaKey);
  syncMobileKeyboard();
});

canvas.addEventListener("mouseup", (e) => {
  if (!wasmModule) return;
  const [x, y] = canvasPos(e);
  (wasmModule["on_mouse_up"] as MouseXYBFn)(x, y, e.button, e.shiftKey, e.ctrlKey, e.altKey, e.metaKey);
});

canvas.addEventListener("mouseleave", () => {
  if (!wasmModule) return;
  (wasmModule["on_mouse_leave"] as VoidFn)();
});

canvas.addEventListener("wheel", (e) => {
  if (!wasmModule) return;
  e.preventDefault();
  const [x, y] = canvasPos(e);
  // Sign convention: app expects positive delta_y = wheel rotated forward =
  // user wants content ABOVE (matches winit's MouseScrollDelta). Browser
  // WheelEvent.deltaY is the opposite: positive = scroll DOWN. Negate to
  // convert. Do NOT add a sign flip elsewhere "to make scrolling feel right" —
  // OS-level "reverse / natural scroll" preferences (Windows FlipFlopWheel,
  // macOS Natural Scrolling) are applied at the driver level before either
  // browser or winit sees the event, so a single negation here mirrors the
  // OS preference on both old-school and natural-scroll setups.
  const delta_y = -e.deltaY / (e.deltaMode === 0 ? 40.0 : 1.0);
  (wasmModule["on_mouse_wheel"] as WheelFn)(x, y, delta_y);
}, { passive: false });

const IS_APPLE = /mac|iphone|ipad|ios/i.test(detectClientPlatform());

/**
 * The modifiers the app is to see: AltGr on Windows arrives as Ctrl+Alt, which
 * would make a shortcut of the symbol it types. Firefox on macOS calls Option
 * AltGraph, and Ctrl+Option there is the user's own. The same rule as
 * `without_alt_graph` in agg-gui's `web_key_policy.rs`.
 */
function modifiersOf(e: KeyboardEvent) {
  const altGr = !IS_APPLE && e.ctrlKey && e.altKey && e.getModifierState("AltGraph");
  return {
    shift: e.shiftKey,
    ctrl: e.ctrlKey && !altGr,
    alt: e.altKey && !altGr,
    meta: e.metaKey,
  };
}

function forwardKeyDown(e: KeyboardEvent, fromMobileTextInput = false) {
  if (!wasmModule) return;
  const mods = modifiersOf(e);
  if (
    fromMobileTextInput &&
    e.key.length === 1 &&
    !mods.ctrl &&
    !mods.meta &&
    !mods.alt
  ) {
    // Printable key on the hidden textarea: let the browser's DEFAULT text
    // insertion run. Do NOT call preventDefault here — canceling keydown also
    // cancels the very insertion that produces the 'beforeinput'/'input'
    // events, so the character would be lost entirely (only keydown fires, no
    // keypress/beforeinput/input). The swallow-and-preventDefault variant is
    // exactly the regression that shipped once and left every desktop editor
    // dead. By returning without preventDefault, the insertion flows into the
    // textarea, the 'beforeinput' handler intercepts insertText (preventDefaults
    // it, forwards the text via sendTextInput, clears the value), and the
    // 'input' handler stays the fallback for browsers that skip beforeinput.
    // Returning here (instead of forwarding to wasm) also avoids double-insert.
    return;
  }
  // Ctrl+V / Meta+V: don't intercept here — we handle paste via the 'paste'
  // DOM event so we get the system clipboard text synchronously.
  if ((mods.ctrl || mods.meta) && (e.key === "v" || e.key === "V")) return;
  // Plain Ctrl+C / Meta+C and Ctrl+X / Meta+X: forward to the app FIRST so it
  // copies or cuts the current selection into its internal clipboard buffer
  // (on_key_down runs synchronously, ahead of the browser's default action),
  // then return WITHOUT preventDefault so the browser's copy/cut command
  // proceeds and fires the 'copy'/'cut' DOM event — which handleCopy/handleCut
  // intercept to push that buffer to the system clipboard. Canceling the keydown
  // here would cancel the copy/cut command, the DOM event would never fire, and
  // the chord would never reach the system clipboard (mirrors Ctrl+V above).
  //
  // Require !shift && !alt so ONLY the bare copy/cut chords take this
  // no-preventDefault path. Shifted/alt'd variants (e.g. Ctrl+Shift+C =
  // Chrome's Inspect-Element chord, Ctrl+Alt+letter) fall through to the
  // capture-all preventDefault below, exactly as before — otherwise we'd let
  // their browser defaults through and regress that behaviour.
  if (
    (mods.ctrl || mods.meta) &&
    !mods.shift &&
    !mods.alt &&
    (e.key === "c" || e.key === "C" || e.key === "x" || e.key === "X")
  ) {
    (wasmModule["on_key_down"] as KeyFn)(e.key, mods.shift, mods.ctrl, mods.alt, mods.meta);
    return;
  }
  // Capture Tab. The canvas hosts a full application that owns Tab: it is a
  // real editing key (RichTextEdit/TextArea indent) and drives in-app focus
  // traversal. The original code let Tab keep its browser default "so focus
  // cycles" back when the demo was just HTML tab buttons — but now that
  // default yanks DOM focus off the canvas, and every subsequent keydown
  // bypasses this listener until the user re-clicks the canvas (keyboard goes
  // dead). Prevent it. Escape routes out of the canvas remain: Ctrl+Tab is the
  // in-app traversal escape hatch, browser-level Ctrl+Tab tab-switching is
  // OS/browser-reserved (unaffected by preventDefault on plain Tab), and
  // clicking outside the canvas still moves focus away.
  e.preventDefault();
  (wasmModule["on_key_down"] as KeyFn)(e.key, mods.shift, mods.ctrl, mods.alt, mods.meta);
}

canvas.addEventListener("keydown", (e) => forwardKeyDown(e));
mobileTextInput.addEventListener("keydown", (e) => forwardKeyDown(e, true));

function sendTextInput(text: string) {
  if (!wasmModule || text.length === 0) return;
  const keyDown = wasmModule["on_key_down"] as KeyFn;
  for (const ch of Array.from(text)) {
    keyDown(ch, false, false, false, false);
  }
}

mobileTextInput.addEventListener("beforeinput", (e: InputEvent) => {
  if (!wasmModule) return;
  if (e.inputType === "insertText" || e.inputType === "insertCompositionText") {
    e.preventDefault();
    sendTextInput(e.data ?? "");
    mobileTextInput.value = "";
  } else if (e.inputType === "deleteContentBackward") {
    e.preventDefault();
    (wasmModule["on_key_down"] as KeyFn)("Backspace", false, false, false, false);
    mobileTextInput.value = "";
  } else if (e.inputType === "deleteContentForward") {
    e.preventDefault();
    (wasmModule["on_key_down"] as KeyFn)("Delete", false, false, false, false);
    mobileTextInput.value = "";
  } else if (e.inputType === "insertFromPaste") {
    // The paste event below supplies the actual clipboard text.
    e.preventDefault();
  }
});

mobileTextInput.addEventListener("input", () => {
  // Fallback for browsers that skip beforeinput for simple text entry.
  sendTextInput(mobileTextInput.value);
  mobileTextInput.value = "";
});

function syncMobileKeyboard() {
  if (!wasmModule) return;
  // On any device where the agg-gui on-screen keyboard is enabled (i.e.
  // mobile-touch), the emulated keyboard owns ALL text entry and we must
  // NEVER focus the hidden textarea: focusing it is exactly what summons
  // the native iOS / Android keyboard — the terrible experience the
  // emulated keyboard exists to replace.
  //
  // Gate on *enabled*, not *visible*: at the instant a field is tapped the
  // emulated panel has only just been targeted to slide up, so its visible
  // fraction is still ~0. A visibility check would fall through here and
  // race the native keyboard open for a frame. `enabled` is a static
  // device-class flag with no such race.
  const aggKeyboardEnabled =
    (wasmModule["software_keyboard_enabled"] as BoolFn | undefined)?.() ?? false;
  if (aggKeyboardEnabled) {
    if (document.activeElement === mobileTextInput) {
      mobileTextInput.blur();
      canvas.focus();
    }
    return;
  }
  // Desktop only: the hidden textarea backs IME / dead-key composition.
  // Focus it while a text widget is focused so composed input flows
  // through the beforeinput / input handlers; blur it otherwise.
  const textFocused = (wasmModule["text_input_focused"] as BoolFn | undefined)?.() ?? false;
  if (textFocused) {
    mobileTextInput.value = "";
    mobileTextInput.focus({ preventScroll: true });
  } else if (document.activeElement === mobileTextInput) {
    mobileTextInput.blur();
    canvas.focus();
  }
}

// --- Clipboard event bridge ---
// copy: WASM already wrote selected text to the in-process buffer via Ctrl+C
//       keydown; we forward it to the system clipboard here.
function handleCopy(e: Event) {
  if (!wasmModule) return;
  const ce = e as ClipboardEvent;
  const text = (wasmModule["wasm_clipboard_get"] as ClipGetFn)();
  const html = (wasmModule["wasm_clipboard_get_html"] as ClipGetFn | undefined)?.();
  if (text !== null && text !== undefined && text.length > 0) {
    ce.clipboardData?.setData("text/plain", text);
    if (html !== null && html !== undefined && html.length > 0) {
      ce.clipboardData?.setData("text/html", html);
    }
    ce.preventDefault();
  }
}

canvas.addEventListener("copy", handleCopy);
mobileTextInput.addEventListener("copy", handleCopy);

// cut: same as copy — WASM cut the text and stored it in the buffer.
function handleCut(e: Event) {
  if (!wasmModule) return;
  const ce = e as ClipboardEvent;
  const text = (wasmModule["wasm_clipboard_get"] as ClipGetFn)();
  const html = (wasmModule["wasm_clipboard_get_html"] as ClipGetFn | undefined)?.();
  if (text !== null && text !== undefined && text.length > 0) {
    ce.clipboardData?.setData("text/plain", text);
    if (html !== null && html !== undefined && html.length > 0) {
      ce.clipboardData?.setData("text/html", html);
    }
    ce.preventDefault();
  }
}

canvas.addEventListener("cut", handleCut);
mobileTextInput.addEventListener("cut", handleCut);

// paste: get text from the system clipboard, store in the in-process buffer,
//        then synthesise a Ctrl+V key event so Rust's paste handler fires.
function handlePaste(e: Event) {
  if (!wasmModule) return;
  const ce = e as ClipboardEvent;
  const text = ce.clipboardData?.getData("text/plain") ?? "";
  if (text.length > 0) {
    ce.preventDefault();
    (wasmModule["wasm_clipboard_set"] as ClipSetFn)(text);
    (wasmModule["on_key_down"] as KeyFn)("v", false, true, false, false);
  }
  mobileTextInput.value = "";
}

canvas.addEventListener("paste", handlePaste);
mobileTextInput.addEventListener("paste", handlePaste);

canvas.addEventListener("contextmenu", (e) => e.preventDefault());

// --- Touch support ---
//
// Raw touches only: every finger is forwarded to the wasm module, and
// agg-gui core does the rest — the multi-touch recogniser aggregates
// 2+ fingers into pinch / rotate / pan, and `touch_emulation.rs`
// replays the primary finger as mouse events (tap = left click, drag =
// middle-button pan).  This shell must NOT synthesize mouse events
// itself, or they would fire twice.
//
// `touch-action: none` on the canvas (index.html) prevents the browser
// from stealing these events for scrolling or pinch-to-zoom.

type TouchFn = (id: number, x: number, y: number, force: number) => void;
type TouchEndFn = (id: number) => void;

function touchPos(t: Touch): [number, number] {
  const rect = canvas.getBoundingClientRect();
  const dpr  = window.devicePixelRatio || 1;
  return [(t.clientX - rect.left) * dpr, (t.clientY - rect.top) * dpr];
}

canvas.addEventListener("touchstart", (e) => {
  if (!wasmModule) return;
  e.preventDefault();
  canvas.focus();
  for (const t of Array.from(e.changedTouches)) {
    const [x, y] = touchPos(t);
    (wasmModule["on_touch_start"] as TouchFn)(t.identifier, x, y, t.force ?? 0);
  }
}, { passive: false });

canvas.addEventListener("touchmove", (e) => {
  if (!wasmModule) return;
  e.preventDefault();
  for (const t of Array.from(e.changedTouches)) {
    const [x, y] = touchPos(t);
    (wasmModule["on_touch_move"] as TouchFn)(t.identifier, x, y, t.force ?? 0);
  }
}, { passive: false });

canvas.addEventListener("touchend", (e) => {
  if (!wasmModule) return;
  e.preventDefault();
  for (const t of Array.from(e.changedTouches)) {
    (wasmModule["on_touch_end"] as TouchEndFn)(t.identifier);
  }
  // A tap may have focused a text field (core synthesizes the click
  // during on_touch_end above) — sync the hidden-textarea fallback.
  syncMobileKeyboard();
}, { passive: false });

canvas.addEventListener("touchcancel", (e) => {
  if (!wasmModule) return;
  e.preventDefault();
  for (const t of Array.from(e.changedTouches)) {
    (wasmModule["on_touch_cancel"] as TouchEndFn)(t.identifier);
  }
});

// --- Resize observer ---
// Canvas size changes are picked up automatically by the animation loop.
const ro = new ResizeObserver(() => {
  updateCanvasSize();
  // Resize changes the layout — force a render on the next rAF tick.
  if (wasmModule) {
    // on_mouse_move with an out-of-bounds position marks the frame dirty
    // via the shared NEEDS_DRAW flag without side-effects on focus.
    (wasmModule["on_mouse_move"] as MouseXYFn)(-1, -1, false, false, false, false);
  }
});
ro.observe(canvas.parentElement!);

// --- Load WASM ---

function setLoadingText(text: string) {
  loadingTextEl.textContent = text;
}

function parseFontRequest(request: string): [string, string] {
  const tab = request.indexOf("\t");
  if (tab < 0) throw new Error(`Invalid font request: ${request}`);
  return [request.slice(0, tab), request.slice(tab + 1)];
}

function fetchFontBytes(path: string): Promise<Uint8Array> {
  let pending = fontFetchCache.get(path);
  if (!pending) {
    pending = fetch(new URL(path, location.href))
      .then((response) => {
        if (!response.ok) throw new Error(`Font fetch failed for ${path}: ${response.status}`);
        return response.arrayBuffer();
      })
      .then((buffer) => new Uint8Array(buffer));
    fontFetchCache.set(path, pending);
  }
  return pending;
}

function fallbackFontPaths(module: Record<string, unknown>): [string, string] {
  return parseFontRequest((module["fallback_font_paths"] as StringFn)());
}

async function installFontRequest(module: Record<string, unknown>, request: string) {
  const [name, path] = parseFontRequest(request);
  const [iconsPath, emojiPath] = fallbackFontPaths(module);
  const [primary, icons, emoji] = await Promise.all([
    fetchFontBytes(path),
    fetchFontBytes(iconsPath),
    fetchFontBytes(emojiPath),
  ]);
  const ok = (module["install_loaded_font"] as InstallFontFn)(name, primary, icons, emoji);
  if (!ok) throw new Error(`WASM rejected font ${name}`);
}

async function drainPendingFontRequests() {
  if (!wasmModule || fontDrainRunning) return;
  const takeRequest = wasmModule["take_pending_font_request"] as OptionalStringFn | undefined;
  if (!takeRequest) return;

  fontDrainRunning = true;
  try {
    for (;;) {
      const request = takeRequest();
      if (!request) break;
      await installFontRequest(wasmModule, request);
    }
  } catch (e) {
    console.error(e);
  } finally {
    fontDrainRunning = false;
  }
}

async function init() {
  try {
    setLoadingText("Loading WASM…");
    const wasm    = await import("../public/pkg/demo_wasm.js");
    const wasmUrl = new URL("./public/pkg/demo_wasm_bg.wasm", location.href);
    await wasm.default({ module_or_path: wasmUrl });

    const module = wasm as unknown as Record<string, unknown>;
    (module["set_client_platform"] as SetPlatformFn | undefined)?.(
      detectClientPlatform(),
      detectPointerCoarse(),
    );
    setLoadingText("Loading fonts…");
    await installFontRequest(module, (module["default_font_request"] as StringFn)());

    wasmModule = module;
    // Expose on window so Playwright tests can access WASM functions directly.
    (window as unknown as Record<string, unknown>).__wasm = wasmModule;

    // Everything the app needs is loaded — drop the HTML overlay now and let the
    // browser actually paint it gone BEFORE the first wasm render, which can be
    // heavy on a phone.  Otherwise a slow/looping render keeps the main thread
    // busy and the overlay's removal never composites, so the page looks frozen
    // on "loading" even though JS has finished.
    loadingEl.classList.add("hidden");
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));

    render();

    setupScreenShare(module);

    // Start the reactive animation loop.
    requestAnimationFrame(animationLoop);
  } catch (e) {
    setLoadingText(`Error loading WASM: ${e}`);
    console.error(e);
  }
}

init();
