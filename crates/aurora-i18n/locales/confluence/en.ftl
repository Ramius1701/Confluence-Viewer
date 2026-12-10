# Confluence Viewer's own messages, appended to en.ftl at build time
# (crates/aurora-i18n/build.rs). Upstream merges never touch this folder.

## Region weather (OpenSim only, weather/confluence_region.rs)
ui-weather-follow-region = Follow the region's weather
ui-weather-follow-region-tip = This region shares its weather: everyone here using Confluence Viewer sees the same rain, snow, wind and storms at the same time. Off, you set your own weather, seen by you alone.
ui-weather-set-by-region = Set by the region: everyone here using Confluence Viewer sees this weather. What it leaves on the ground stays yours to choose.
ui-weather-region-sets-none = The region sets no weather now: your own is drawn.
ui-weather-region-not-followed = Your own weather is drawn, seen by you alone.

## Login (OpenSim grids given an https:// address on an http port, aurora-net login.rs)
login-not-https = This server does not use https on that port, so nothing was sent. Use the login URI exactly as the grid gives it: its http:// address with the port (often :8002), or its https:// address, which usually has no port.
