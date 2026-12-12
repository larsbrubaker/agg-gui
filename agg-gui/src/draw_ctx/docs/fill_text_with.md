Draw `text` as [`fill_text`](DrawCtx::fill_text) does, shaped under the script and direction
of `hints` instead of those it would take from its own characters.

Use it for a piece of a longer text drawn on its own, such as the part of a long line that is in
view: give every piece the hints of the whole
([`TextShapeHints::of_text`](crate::text::TextShapeHints::of_text)), and each is shaped as it is
in a drawing of the whole, keeping the contextual forms (a code font's `->` ligature) and
direction a piece starting in another script would otherwise lose or change. Measure such pieces
with [`measure_text_with`](DrawCtx::measure_text_with) or
[`measure_advance_with`](crate::text::measure_advance_with) and the same hints.

Default hints draw exactly what `fill_text` draws. The default implementation ignores the hints
and calls `fill_text`, so a context that does not shape text itself keeps working unchanged;
agg-gui's own backends (the software `GfxCtx`, `LcdGfxCtx` and the wgpu renderer) honour them.
