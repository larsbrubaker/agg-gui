//! Paint-pipeline hooks of the [`Widget`](super::Widget) trait: backbuffers
//! and compositing layers, overlay and global-overlay painting, child clips
//! and child transforms.
//!
//! A trait's items cannot be spread over several files, so this module holds
//! them as a macro that `widget_trait.rs` expands inside `pub trait Widget`;
//! the methods are ordinary trait methods (overridable, documented, part of
//! the vtable). The names they use resolve at the expansion site, whose
//! imports cover them. Sibling: `layout_hooks.rs`.

/// The paint-pipeline methods of `Widget`; expanded once, inside the trait.
macro_rules! widget_paint_hooks {
    () => {
        /// Paint this widget after every sibling that does not set this, so it
        /// renders above them (C# `GuiWidget.DrawOnTopOfSiblings`). It changes
        /// only paint order, never the child list's order, which flow layout
        /// and hit testing depend on.
        ///
        /// Default: the [`WidgetBase::draw_on_top_of_siblings`] flag of a
        /// widget that embeds a `WidgetBase`, else `false`.
        fn draw_on_top_of_siblings(&self) -> bool {
            self.widget_base()
                .map_or(false, |b| b.draw_on_top_of_siblings)
        }

        /// Whether the paint traversal may skip this widget, and its whole
        /// subtree, while none of it is inside the clip it would paint under
        /// (a card scrolled out of a `ScrollView`, past the window's edge).
        ///
        /// The traversal always visits children a clipping ancestor hides:
        /// their pixels are discarded, but their `paint`, their descendants'
        /// `paint` and the draw commands they record still cost. A repeated
        /// item of a long scrolling list (hundreds of labels each) opts in so
        /// only what is on screen is painted, as C# `GuiWidget.DrawChild`
        /// does for every widget (`CurrentScreenClipping`). The check is
        /// [`is_local_rect_in_paint_clip`](crate::widget::is_local_rect_in_paint_clip)
        /// on the widget's bounds, so it needs a clip to compare against
        /// (none: painted) and is not meaningful below a CPU-backbuffered
        /// ancestor, whose context is bitmap-relative.
        ///
        /// A widget that returns `true` must not need `paint` to run while
        /// hidden: nothing it keeps up to date there (animation state, wakes)
        /// advances until it is on screen again.
        ///
        /// Default: `false` (painted wherever the traversal reaches it).
        fn skip_paint_when_clipped_out(&self) -> bool {
            false
        }

        /// Whether the paint traversal skips this widget and its whole subtree
        /// right now: no `paint`, children, overlay or global overlay (an open
        /// child popup included). Layout, the tree and hit testing are not
        /// affected, so the widget keeps its space; a widget that also wants
        /// no input says so through its own hit-test hooks.
        /// [`Opacity`](crate::widgets::Opacity) at opacity 0 uses it, where a
        /// fade has made the subtree invisible but must not move its
        /// neighbours (which [`is_visible`](Self::is_visible) `false` would, as
        /// containers drop invisible children from layout).
        ///
        /// Default: `false`.
        fn suppresses_paint(&self) -> bool {
            false
        }

        /// Whether this widget renders into its own offscreen buffer before
        /// compositing into the parent.
        ///
        /// When `true`, `paint_subtree` wraps the widget (and all its descendants)
        /// in `ctx.push_layer` / `ctx.pop_layer`.  The widget and its children draw
        /// into a fresh transparent framebuffer; when complete, the buffer is
        /// SrcOver-composited back into the parent render target.  This enables
        /// per-widget alpha compositing, caching, and isolation.
        ///
        /// Default: `false` (pass-through rendering).
        fn has_backbuffer(&self) -> bool {
            false
        }

        /// Request that this widget subtree be painted into a transient
        /// transparent compositing layer before being blended into its parent.
        ///
        /// Renderers that do not implement real layers ignore this hook. The
        /// method is mutable so widgets can advance visibility tweens at the
        /// point where the traversal knows the layer will be painted.
        fn compositing_layer(&mut self) -> Option<CompositingLayer> {
            None
        }

        /// Unified widget-owned backbuffer request.
        fn backbuffer_spec(&mut self) -> BackbufferSpec {
            let mode = self.backbuffer_mode();
            BackbufferSpec::default_for(mode, self.backbuffer_cache_mut().is_some())
        }

        /// Whether this widget's retained `GlFbo` layer, when it is clean
        /// but was rasterised at another scale than the one it is drawn at
        /// now, may be composited stretched to the new size
        /// ([`DrawCtx::composite_retained_layer_scaled`]) rather than
        /// rasterised again. A widget under a zoom gesture (a node editor's
        /// cards) says yes while the zoom moves, so each step of it is a
        /// composite, and no once it settles, invalidating its layer so it
        /// rasterises crisply at the scale it came to rest at.
        ///
        /// Default `false`: a scale change rasterises the layer again.
        fn retained_layer_may_stretch(&self) -> bool {
            false
        }

        /// Mutable retained backbuffer state for widgets that request a
        /// [`BackbufferSpec`] other than [`BackbufferKind::None`].
        fn backbuffer_state_mut(&mut self) -> Option<&mut BackbufferState> {
            None
        }

        /// Mark this widget's own retained surface dirty, if it owns one.
        ///
        /// Invalidates *both* the retained-layer [`BackbufferState`] and the
        /// per-widget bitmap [`BackbufferCache`].  Inspector edits that mutate
        /// a widget's reflected props bypass setters that normally invalidate
        /// the cache (e.g. `Label::set_text`); calling `mark_dirty` after an
        /// edit restores correct re-raster on the next frame.
        fn mark_dirty(&mut self) {
            if let Some(state) = self.backbuffer_state_mut() {
                state.invalidate();
            }
            if let Some(cache) = self.backbuffer_cache_mut() {
                cache.invalidate();
            }
        }

        /// Whether an async-state change ([`crate::animation::async_state_epoch`]
        /// advancing: a worker's result arriving, idle work being queued) can
        /// leave this widget's retained pixels stale right now.
        ///
        /// `true` (the default): `App::paint`'s async-state walk calls
        /// [`mark_dirty`](Self::mark_dirty) on this widget when the epoch has
        /// moved, and its own retained surface
        /// ([`backbuffer_cache_mut`](Self::backbuffer_cache_mut) /
        /// [`backbuffer_state_mut`](Self::backbuffer_state_mut)) rasters again
        /// when it finds the epoch it was rastered at is not the current one.
        /// That is how a result landing in shared state, outside every setter,
        /// reaches the screen through a cache nothing else invalidated.
        ///
        /// Return `false` only while everything drawn into that surface (this
        /// widget's own paint and, for a widget with children, every descendant
        /// painted into it, including widgets it paints that are not in
        /// [`children`](Self::children)) is already invalidated by its setters,
        /// its layout signature, the theme or typography epochs, a size change
        /// or event dispatch: its cache then survives a worker's result or
        /// queued idle work that changed nothing it shows. A child's `false`
        /// never vouches for an ancestor (a child's setter dirties the child's
        /// cache, not the ancestor's), so a container keeps `true`; the walk
        /// still visits the children of a widget that answers `false`. The
        /// answer may change between calls, e.g. `false` only while a layout
        /// signature is current.
        fn depends_on_async_state(&self) -> bool {
            true
        }

        /// Opt into per-widget CPU bitmap caching with a dirty flag.
        ///
        /// Widgets that return `Some(&mut cache)` get their paint +
        /// children cached as a `Vec<u8>` of RGBA8 pixels.  `paint_subtree`
        /// re-rasterises via AGG only when `cache.dirty` is true; otherwise
        /// it blits the existing bitmap.  GL backends key their texture
        /// cache on the `Arc`'s pointer identity so the uploaded GPU
        /// texture is also reused across frames.
        ///
        /// The widget is responsible for calling `cache.invalidate()` (or
        /// setting `cache.dirty = true`) from any mutation that could
        /// change the rendered output — text/color setters, focus/hover
        /// state changes, layout size changes, etc.  The framework clears
        /// the flag after a successful re-raster.
        ///
        /// Default: `None` (no caching — paint every frame directly).
        fn backbuffer_cache_mut(&mut self) -> Option<&mut BackbufferCache> {
            None
        }

        /// Opt into over-scan band caching for a *scrolling* backbuffered widget.
        ///
        /// When this returns `Some`, `paint_subtree_backbuffered` rasters a band
        /// taller than the widget bounds (viewport + over-scan) and composites it at
        /// a blit offset, so scrolling within the band re-blits instead of
        /// re-rasterising. See [`BackbufferBand`] for the full contract (units,
        /// physical-pixel quantization, bounds clipping, invalidation).
        ///
        /// Only consulted when [`backbuffer_cache_mut`](Self::backbuffer_cache_mut)
        /// returns `Some`. Default `None` keeps the byte-identical bounds-sized
        /// raster + 1:1 blit path for every other widget.
        fn backbuffer_band(&self) -> Option<BackbufferBand> {
            None
        }

        /// The widget-local Y-up logical rows `(lo, hi)` the band blit may
        /// show, for a band widget that cannot hide band rows itself.
        ///
        /// The framework always clips the band blit to the widget's bounds.
        /// A widget whose band holds content that must not show in part of
        /// its bounds (a text area's top and bottom padding, which rows of
        /// the band scroll into) hides it there by painting over it in
        /// [`paint_overlay`](Self::paint_overlay), if it paints an opaque
        /// background; one with a transparent background cannot, and returns
        /// the rows here instead. The framework then clips the blit to them
        /// as well, rounded out to whole physical rows (`lo` down, `hi` up,
        /// as the raster's own clip rounds the same edge), so the rows shown
        /// are those a raster clipped to `(lo, hi)` at the live offset would
        /// show. The clip it hands the backend lies a hair inside those row
        /// boundaries, so a backend's own rounding of a clip edge keeps
        /// exactly those rows: an edge off a row boundary could lose one (the
        /// wgpu scissor floors its origin and ceils its height, which drops
        /// the top row an unaligned clip touches). The clip is fixed in the
        /// widget, it does not scroll with the band.
        ///
        /// Only consulted while [`backbuffer_band`](Self::backbuffer_band)
        /// returns `Some`. Default `None`: the blit is clipped to the bounds
        /// alone.
        fn backbuffer_band_clip_y(&self) -> Option<(f64, f64)> {
            None
        }

        /// Logical pixels of ink this widget paints `(below, above)` its bounds:
        /// text on a one-em line box overhangs the box by however far the face's
        /// ascent and descent reach past an em. A backbuffered widget's bitmap
        /// grows by these margins and is blitted without clipping to the widget's
        /// own bounds (its parent's clip still applies), so the overhang shows.
        ///
        /// Only consulted when [`backbuffer_cache_mut`](Self::backbuffer_cache_mut)
        /// returns `Some` and [`backbuffer_band`](Self::backbuffer_band) returns
        /// `None`. Default `None`: the bitmap is exactly the bounds.
        fn backbuffer_ink_outset(&self) -> Option<(f64, f64)> {
            None
        }

        /// Storage format for this widget's backbuffer.  Ignored unless
        /// [`backbuffer_cache_mut`] returns `Some`.  Default
        /// [`BackbufferMode::Rgba`] — correct for any widget.
        /// [`BackbufferMode::LcdCoverage`] keeps LCD subpixel text through
        /// the cache: the buffer holds per-channel coverage, so pixels the
        /// widget leaves unpainted stay transparent and text over them
        /// composites onto whatever the parent painted behind it (a
        /// frameless `TextArea` relies on that).
        fn backbuffer_mode(&self) -> BackbufferMode {
            BackbufferMode::Rgba
        }

        /// Whether the inspector should recurse into this widget's children.
        ///
        /// Returns `false` for widgets that are part of the inspector infrastructure
        /// (e.g. the inspector's own `TreeView`) to prevent the inspector from
        /// showing itself recursively, which would grow the node list every frame.
        ///
        /// The widget itself is still included in the inspector snapshot — only
        /// its subtree is suppressed.
        fn contributes_children_to_inspector(&self) -> bool {
            true
        }

        /// Return `false` to hide this widget (and its subtree) from the inspector
        /// node snapshot entirely.  Intended for zero-size utility widgets such
        /// as layout-time watchers / tickers / invisible composers — they bloat
        /// the inspector tree without providing user-relevant information and,
        /// at scale, can make the inspector's per-frame tree rebuild expensive.
        fn show_in_inspector(&self) -> bool {
            true
        }

        /// Per-widget LCD subpixel preference for backbuffered text rendering.
        ///
        /// - `Some(true)`  — always raster text with LCD subpixel.
        /// - `Some(false)` — always use grayscale AA.
        /// - `None`        — defer to the global `font_settings::lcd_enabled()`.
        ///
        /// Only widgets that raster text into an offscreen backbuffer act on
        /// this flag (today: `Label`).  Defaulting to `None` means every such
        /// widget follows the global toggle unless the instance explicitly
        /// opts in or out.
        fn lcd_preference(&self) -> Option<bool> {
            None
        }

        /// Paint decorations that must appear **on top of all children**.
        ///
        /// Called by [`paint_subtree`] after all children have been painted.
        /// The default implementation is a no-op; override in widgets that need
        /// to draw overlays (e.g. resize handles, drag previews) that must not
        /// be occluded by child content.
        fn paint_overlay(&mut self, _ctx: &mut dyn DrawCtx) {}

        /// Called after `paint`, child painting, and optional overlay painting.
        ///
        /// Most widgets do not need this. It exists for widgets that intentionally
        /// open a backend compositing scope in `paint` and must close it after all
        /// descendants have rendered into that scope.
        fn finish_paint(&mut self, _ctx: &mut dyn DrawCtx) {}

        /// Paint app-level overlays after the entire widget tree has been painted.
        ///
        /// The traversal preserves this widget's local transform but skips ancestor
        /// clips and retained parent redraw requirements. Use this for portal-style
        /// UI that draws outside normal bounds while still participating in the
        /// widget tree's Z order.
        ///
        /// It is also where a widget records its app-absolute position for
        /// use at event time ([`logical_root_transform`](crate::widget::logical_root_transform)
        /// of the local origin): the pass runs every painted frame, even when a
        /// retained ancestor layer (a moved `Window`) is only composited and
        /// `paint` is skipped. It reaches only visible widgets listed in their
        /// parent's `children()`, and only under `App::paint`: a widget a
        /// parent paints by hand (unless the parent forwards this call) or a
        /// host painting with bare `paint_subtree` never records.
        fn paint_global_overlay(&mut self, _ctx: &mut dyn DrawCtx) {}

        /// Opt this widget's *entire subtree* out of the normal inline paint pass so
        /// it renders in [`paint_global_overlay`](Self::paint_global_overlay)
        /// instead — the same clip-escaping global pass used by menus and tooltips.
        ///
        /// When this returns `true` and the widget is visible, [`paint_subtree`]
        /// skips it during the ordinary tree walk (nothing, including children, is
        /// painted inline), and the widget is expected to paint itself in its
        /// `paint_global_overlay` via [`paint_subtree_forced`]. Because the global
        /// overlay walk applies only per-widget translations (never ancestor
        /// clips), the subtree then floats above and outside any ancestor's clip —
        /// which is exactly what a modal dialog nested inside a scrolled/clipped
        /// container needs so it can't be truncated by its host.
        ///
        /// Default `false`: ordinary widgets paint inline as usual.
        ///
        /// # Z-order caveat for deferred hosts
        ///
        /// The global-overlay walk is post-order (a parent's
        /// `paint_global_overlay` runs *after* its descendants'), so a deferred
        /// widget's body — painted in its own `paint_global_overlay` — draws on top
        /// of anything a descendant painted *directly* in an earlier
        /// `paint_global_overlay` (e.g. a `menu`/`PopupMenu` surface, the markdown
        /// link layer, or a nested modal). Descendants that instead submit to a
        /// drained queue (`ComboBox` popups, `Tooltip`) are unaffected — those
        /// queues drain after the whole overlay walk. Today the colour dialog's
        /// content uses only queue-based descendants, so it's safe; a future modal
        /// host embedding a direct-overlay child must account for this occlusion.
        fn defer_paint_to_overlay(&self) -> bool {
            false
        }

        /// Return a clip rectangle (in local coordinates) that constrains all child
        /// painting.  `paint_subtree` applies this clip before recursing into
        /// children, then restores the previous clip state afterward.  The clip does
        /// **not** affect `paint_overlay`, which runs after the clip is removed.
        ///
        /// The default clips children to this widget's own bounds, preventing
        /// overflow.  Override to return a narrower rect (e.g. Window clips to the
        /// content area below the title bar, or an empty rect when collapsed).
        fn clip_children_rect(&self) -> Option<(f64, f64, f64, f64)> {
            let b = self.bounds();
            Some((0.0, 0.0, b.width, b.height))
        }

        /// An extra clip (in the space the children's `bounds()` live in) around
        /// the paint of child `index` — its body, descendants and overlay — on
        /// top of [`clip_children_rect`](Self::clip_children_rect).
        ///
        /// [`FlexRow`](crate::widgets::FlexRow) answers each child's own column
        /// of the row, as agg-sharp clips every widget to its bounds, so a child
        /// that paints past its box can't draw over the sibling beside it.
        /// Default: `None` (children share the parent's clip).
        fn child_paint_clip(&self, _index: usize) -> Option<Rect> {
            None
        }

        /// Affine transform applied between this widget and its children during
        /// inspector traversal.  Mirrors what `paint()` does — e.g. a widget
        /// that pushes pan/zoom in `paint()` and pops it in `finish_paint()`
        /// makes the framework recurse into its children with pan/zoom active,
        /// so `collect_inspector_nodes` must apply the same transform when
        /// accumulating descendant screen bounds.  Without this hook the
        /// inspector hover overlay lands at the un-transformed canvas position
        /// when the widget sits inside a panning/zooming container.
        ///
        /// Default: identity (most widgets translate their children only
        /// through `child.bounds()`, which `collect_inspector_nodes` already
        /// accumulates separately).
        ///
        /// Defaults to [`child_transform`](Self::child_transform) so a widget that
        /// injects a real pan/zoom into pointer + paint (a [`Scene`]) is seen by the
        /// inspector at the same on-screen position without having to implement two
        /// hooks.  Widgets that need an inspector-only transform (rare) override
        /// this directly.
        fn inspector_child_transform(&self) -> crate::TransAffine {
            self.child_transform()
                .unwrap_or_else(crate::TransAffine::new)
        }

        /// Affine transform (child-local → this widget's local space) that the
        /// framework applies to **all** of this widget's children for painting,
        /// hit-testing, and event dispatch alike.
        ///
        /// This is the "scale hook" that lets a container magnify/pan its whole
        /// child subtree (a [`Scene`]) while keeping those children fully
        /// first-class: because they live in [`children`](Self::children), keyboard
        /// focus (Tab + click-to-focus), the inspector, and pointer input all reach
        /// them through the framework's normal traversals, which map coordinates
        /// through this transform when descending.
        ///
        /// The transform is applied to the child group as a whole; per-child
        /// `bounds()` offsets are interpreted **inside** the transform (i.e. in the
        /// child/scene space), so a container that pins its content at the origin
        /// (the common case) needs no further care.  Pointer traversals invert this
        /// transform to map an incoming screen-local point into child space.
        ///
        /// Default: `None` — children are positioned by `bounds()` alone.
        ///
        /// [`Scene`]: crate::widgets::Scene
        fn child_transform(&self) -> Option<crate::TransAffine> {
            None
        }
    };
}
