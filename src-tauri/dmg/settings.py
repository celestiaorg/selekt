# dmgbuild settings for the release workflow: background.svg's 680x400 split
# layout, with the icons centred over the label chips drawn on the right side.
# Finder measures icon positions from below its title bar, but the window
# height includes it.
# Defines: app (the .app path), background (.tiff), volume_icon (.icns).
import os.path

app = defines["app"]
w, h = 680, 400
title_bar = 28

format = "UDZO"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = defines["volume_icon"]
background = defines["background"]

window_rect = ((100, 100), (w, h + title_bar))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
icon_size = 96
text_size = 12
icon_locations = {
    os.path.basename(app): (380, 190),
    "Applications": (570, 190),
}
