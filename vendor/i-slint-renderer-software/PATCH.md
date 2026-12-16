# Local changes to i-slint-renderer-software

Copied from slint-ui/slint at rev e492aa76 (same licence, see LICENSES).

Zapive's change: vector glyphs may be colour glyphs (COLR version 0 outlines or
colour bitmaps), drawn with their own colours. Upstream renders outlines only,
so colour emoji were invisible with the software renderer.

Update this copy together with the Slint revision, and drop it once upstream
draws colour glyphs.
