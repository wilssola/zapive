# Local changes to i-slint-renderer-skia

Copied from slint-ui/slint at rev e492aa76 (same licence, see LICENSES).

Zapive's change (`lib.rs`): `request_surface_rebuild()` makes every renderer
replace its surface and graphics context, on the same window, before the next
frame. After a display change on Windows the OpenGL context can stop presenting
without reporting an error, leaving the last frame stretched over the window.

Second change (`itemrenderer.rs`): on Windows, glyphs of 18 physical pixels or
more are drawn without hinting. Hinted DirectWrite glyphs are antialiased in one
direction only, which shows as stair steps on curves on high-density screens.

Update this copy together with the Slint revision, and drop it once upstream
recovers from a lost context.
