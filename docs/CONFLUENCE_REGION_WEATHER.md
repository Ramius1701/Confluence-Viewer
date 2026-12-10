# Region weather (Confluence only): design

Status: **viewer phase 1 built, 2026-12-10** (branch `feat/region-weather`), tested in demo mode only; the server
half is not built yet. This is a fork-only feature: Aurora does not take it (see "Why it is fork-only"). The server half belongs to Confluence-OpenSim (`addon-modules/OpenSimWeather`); this
document is the contract between the two.

## What it is for

On a Confluence grid, everyone in a region sees the same weather at the same time, drawn natively by the viewer:
rain, snow, storms, wind, thunder and lightning, the wet ground and the snow that settles. The region decides the
weather and changes it over time. Today the region's weather (OpenSimWeather) reaches viewers as particle prims, a
sky override and thunder sounds, while Confluence's own Aurora Weather is a separate, local setting that nobody else
sees. This feature joins them: the region's weather drives Aurora Weather.

Other viewers keep what they get today (the particle prims, the sky override, the sounds). Nothing changes for them.

## Why it is fork-only

Aurora removed its region weather (#4280, 2026-11-19) because it broke Second Life's shared-experience policy: it
hid weather codes in EEP sky names and in the low bits of sky numbers. That policy binds on Second Life only. On the
Casperia grids the owner sets the rules, and the owner decided on 2026-12-10 that Confluence carries this feature.

Two rules come from that decision, and they are hard requirements:

1. **Never on Second Life.** On a Second Life login (`App::second_life()`, `login_accounts::second_life`) the viewer
   does not read the message, does not show the region-weather controls, and behaves exactly like Aurora.
2. **Nothing hidden in shared data.** No codes in asset names, no marks in numbers, nothing in EEP settings,
   notecards, object names or descriptions. Those travel: through inventory, through hypergrid to other grids, and
   into uploads that can reach Second Life. The weather travels in its own message, which exists only between the
   region and the viewer and is never stored.

## What exists today

**Server: OpenSimWeather 0.7.1** (`G:\Confluence-OpenSim\addon-modules\OpenSimWeather`):

- Weather kinds: Clear, Sunny, Rain, Storm, Snow, Blizzard. Each region's owner turns it on under My Regions >
  Weather in the web portal, chooses whether it changes by itself, and how long each weather lasts (1 hour by
  default). Optional pressure-driven pacing (a simulated barometer, 970 to 1030 hPa) instead of a random pick.
- Rain and snow: particle emitter prims around the avatars present, drifting with the wind.
- Storms: lightning flash prims at computed positions, thunder as a positional sound (`ThunderSound`).
- Wind: direction and variance from the `[Weather]` settings, applied through the region's wind module.
- Sky: a per-avatar EEP override built from the region's own day cycle, fading in and out. Parcels with their own
  environment and avatars given one by a script are left alone.
- Aurora (northern lights): a particle system.
- A `"WEATHER|<Kind>"` chat broadcast on a configurable channel, for scripted objects.

**Viewer: Aurora Weather** (`crates/aurora-viewer/src/weather/mod.rs`, `ui/weather_window.rs`):

- `WeatherSettings` holds everything drawn: precipitation on and kind, amount 0 to 1, wind lulls and gusts 0 to 1,
  wind direction or "follow the region's wind", thunder and its frequency, snow size and settling, the aurora
  (intensity, heading, height, colours), fog (density, height, drift, colour).
- `App::update_weather_now` (`app.rs`) picks the weather drawn each frame: `settings.weather.in_effect()`, then
  RLVa's `setenv` hold (`rlva_hold_weather`). **This is the single hook point.**
- The volumetric clouds already follow the EEP sky, so the region's storm sky already thickens and darkens them in
  Confluence. No cloud work is needed for a first version.

## The design

### 1. The region says it supports it

SimulatorFeatures `OpenSimExtras` gets one key:

```text
"confluence-weather": 1        // the message version the region sends
```

The viewer already reads `OpenSimExtras` (`aurora-net/src/types.rs`). With the key absent, or on Second Life, the
viewer does nothing new.

### 2. The weather message

**Transport: an event-queue message**, `ConfluenceWeather`, sent by the region with `IEventQueue.Enqueue` to one
agent at a time. Why the event queue and not a `GenericMessage`:

- its body is LLSD of any size (a `GenericMessage` parameter holds 255 bytes);
- it is reliable and ordered (TCP), so a transition never arrives before the state it starts from;
- other viewers already ignore an event-queue message they do not know.

**Who gets it:** only agents whose viewer channel (`AgentCircuitData.Channel`) starts with `Confluence Viewer`. Other
viewers would ignore it anyway; not sending it saves the bandwidth.

**When:** on arrival (the agent becomes a root agent in the region: login, teleport, crossing), at every change of
weather, and every 5 minutes as a refresh (a lost viewer state heals by itself). Not every frame: the viewer
animates the transition itself.

**Body** (version 1):

```text
{
  "version": 1,
  "active": true,                    // false: the region sets no weather now (portal off, or Clear with no wind)
  "kind": "Storm",                   // Clear | Sunny | Rain | Storm | Snow | Blizzard
  "from": { ...same fields... },     // the state the fade starts from (absent: no fade, jump to "to")
  "to": {
    "precipitation": "rain",         // "none" | "rain" | "snow"
    "amount": 0.85,                  // 0..1
    "thunder": true,
    "thunder_frequency": 0.6,        // 0..1, 0.5 = the storm's own pace
    "snow_size": 0.5,                // 0..1
    "wind_min": 0.3, "wind_max": 0.7,// 0..1, lulls and gusts
    "wind_from": 70.0,               // degrees from north, compass; absent = follow the region's wind
    "aurora": false, "aurora_intensity": 0.0,
    "fog": 0.0                       // 0..1 density; 0 = none (OpenSimWeather has no fog yet)
  },
  "fade_seconds": 45.0,              // how long the fade from "from" to "to" takes, counted from receipt
  "remaining_seconds": 2410.0,       // until the next change, if known (absent: until further notice)
  "suppress": {
    "objects": [ "<uuid>", ... ],    // the module's emitter and flash prims in this region now
    "sounds":  [ "<uuid>", ... ]     // its thunder sound(s)
  }
}
```

The numbers use the scales of `WeatherSettings`, so the viewer maps them field by field. The server decides what a
"Storm" means in numbers (it owns the profiles); the viewer never maps a kind to numbers itself, except to name the
weather in its window.

**Suppress lists.** A Confluence viewer that draws the weather natively must not also show the module's particle
prims, its lightning flash prims or its thunder sound, or everything shows twice. The region lists them, and the
viewer hides exactly those objects and mutes exactly those sounds, in that region, for as long as it follows the
region's weather. Emitters come and go as avatars move, so a second, small message keeps the list current:

```text
ConfluenceWeatherObjects { "version": 1, "add": [ "<uuid>", ... ], "remove": [ "<uuid>", ... ] }
```

This hides only the module's own objects, never a resident's rain or a store's snow globe.

### 3. Lightning, shared (phase 3)

In phase 1 the viewer makes its own strikes from `thunder` and `thunder_frequency`, as Aurora Weather does now: the
same storm for everyone, but not the same bolt at the same instant. In phase 3 the region sends each strike it
makes:

```text
ConfluenceWeatherStrike { "version": 1, "position": [x, y, z], "seed": 12345 }
```

and the viewer draws that bolt (the seed shapes it) and times the thunder from the distance. Everyone in the region
then sees and hears the same bolt.

### 4. The viewer

**Network** (`aurora-net`): a parser for the three messages, `NetEvent::RegionWeather`,
`NetEvent::RegionWeatherObjects` and `NetEvent::RegionWeatherStrike`, dispatched from the event queue
(`session.rs`, next to `on_experience_eq`). It ignores unknown fields and refuses a version it does not know, so the
server can add fields without breaking old viewers.

**State** (`aurora-viewer/src/weather/confluence_region.rs`, a new fork-only file): the last region weather, the fade
in progress, and the suppress sets. It clears on leaving the region (teleport, crossing, logout) and when the region
sends `"active": false`. A crossing into a neighbouring region with the same weather gets that region's message on
arrival and fades from what is drawn now, so there is no jump.

**The hook** (`App::update_weather_now`):

```text
chosen = if following the region and region weather is active:
             region weather at this instant of its fade, with the user's own quality and cost choices kept
         else:
             settings.weather.in_effect()        // unchanged Aurora behaviour
rlva_hold_weather(&mut weather_now, chosen, ...)  // RLVa still wins
```

What the region sets: what falls and how much, wind, thunder, aurora, fog. What stays the user's own: everything
about cost and taste (quality, puddles and their distance, snow settling, footprints, snow on avatars, ice, deep
snow, draw distances, the aurora's colours). The region decides the weather; the user decides how much of it their
PC draws.

**Hiding** the suppress lists: objects in the list are not drawn and their particle systems are not emitted (the
same path as a derendered object, kept separate from the user's own derender list and never saved); sounds whose
asset id is in the list are not played. Both apply only while the region weather is followed.

**Interface** (Aurora Weather window, shown only off Second Life and only when the region advertises
`confluence-weather`):

- a switch at the top, **Follow the region's weather**, on by default;
- while it is on and the region sets weather, the summary says "Set by the region" with the weather's name, and the
  cards for what the region sets are greyed (the cost and taste cards stay live);
- off, the window works exactly as today: the user's own weather, drawn for them alone, and the region's particle
  prims and sounds show again;
- in a region without the feature, the switch is hidden and nothing changes.

New interface text goes through `tr!` with English, French and Japanese, plus `en-GB` and `en-AU` where the
spelling differs, as for any key.

**Settings:** one new field, `WeatherSettings::confluence_follow_region` (default `true`), Confluence-only.

**Translations:** the fork's own messages live in `crates/aurora-i18n/locales/confluence/<lang>.ftl` (English,
French, Japanese), which the catalogue build appends to each language (`crates/aurora-i18n/build.rs`). Upstream
merges replace the main catalogues with Aurora's and never touch that folder, so these keys survive every merge.

**Demo:** `AURORA_DEMO_REGION_WEATHER=clear|sunny|rain|storm|snow|blizzard|cycle` (`demo_region_weather.rs`). The
demo plays an OpenSim region that advertises the feature and sends that weather a moment after arrival; `cycle` goes
through all six, one every 30 seconds, each fading in over 10 seconds as the region sends it. The numbers per weather
are OpenSimWeather's built-in profiles. It is described here rather than in Aurora's `docs/TESTING.md`, to keep
upstream merges free of conflicts. The suppress lists are not exercised by the demo (it has no module prims).

**Where the code is:**

- `crates/aurora-net/src/confluence_weather.rs`: the messages, parsed and clamped; the "OpenSimExtras" key.
- `crates/aurora-net/src/session/confluence_weather_eq.rs`: the event-queue dispatch.
- `crates/aurora-viewer/src/weather/confluence_region.rs`: the region's state, the fades, the mapping to Aurora
  Weather, the hidden lists, and the window's view.
- One-line hooks, each marked `Confluence:`, in `aurora-net` (`lib.rs`, `types.rs`, `session.rs`) and `aurora-viewer`
  (`app.rs` `update_weather_now`, `world/mod.rs`, `world/blocking.rs`, `scene/mod.rs`, `scene/particles.rs`,
  `ui/weather_window.rs`, `weather/mod.rs`, `demo.rs`).

### 5. Keeping the fork easy to merge

All the viewer logic sits in new files (`weather/confluence_region.rs`, `aurora-net/src/confluence_weather.rs`). The
edits to Aurora's own files are a few lines each: the hook in `update_weather_now`, the dispatch in `session.rs`,
the `NetEvent` variants, the window's switch, the settings field. Each carries a `// Confluence:` comment so a merge
conflict there is easy to spot and keep.

## The server's base: OpenSimWeather, reshaped

OpenSimWeather predates Aurora Viewer: it came into Confluence-OpenSim on 2026-08-01 with the add-ons imported from
OpenSim-Continuum (it had replaced the "OpenSim Enhanced Weather" add-on there), and Aurora's first commit is from
2026-10-08. It was designed for viewers that cannot draw weather themselves, so everything had to reach them as
particle prims, flash prims, sounds and an EEP sky, and a few fixed kinds of weather fit that well. It has been
reworked in Confluence-OpenSim since (0.3.3 to 0.7.1). Its roadmap already planned a better weather model (tabled
on 2026-10-19). The question is whether to build on it or write a new module, now that one viewer can draw the
weather natively.

**Recommendation: keep it as the base, but split it and replace its model.**

What it has that a new module would have to redo, and that this design needs:

- each region owner's controls in the web portal (on or off, changes by itself, how long each weather lasts), read
  live with no restart (`WebInterfaceServiceConnector.Weather.cs`, `RegionWeatherSettings.cs`);
- the per-avatar weather sky built from the region's own day cycle, fading in and out, never stored on the region.
  Every viewer gets it, and in Confluence it also thickens and darkens the volumetric clouds;
- safe start, stop and clean-up of its temporary objects, serialized state changes, and region-owner config with safe
  defaults;
- the paths for other viewers (particles, flashes, thunder) and the `WEATHER|<Kind>` broadcast for scripts.

What native drawing needs that it was not built for, and what changes:

1. **One class of about 3,000 lines** (`WeatherModule.cs`) mixes the model, the timers, the outputs and the config.
   Split it: a **weather model** (state, transitions, timing), and **outputs** that read the model (the sky, the
   particles and flashes, thunder, the broadcast, and the new `ConfluenceWeather` message). The message must not be a
   sixth set of hooks tangled into the old code.
2. **Six fixed kinds** (Clear, Sunny, Rain, Storm, Snow, Blizzard) with a jump between them, each with set numbers. A
   natively drawn weather wants **continuous values**: cloud cover, precipitation intensity, wind, temperature (rain
   or snow), all moving smoothly. The new model works in those values. A kind becomes a **name for a range** (Storm:
   heavy rain with thunder), used for the broadcast, the portal and other viewers' particles, so nothing outside the
   module changes. This is the roadmap's stage 3, "a weather model".
3. **Each region has its own weather**, picked on its own timer, so crossing into a neighbour can go from sun to
   blizzard. The new model makes the weather a **function of position and time**: a slow pattern of pressure and
   fronts drifting across the grid map, sampled at the region's map coordinates. Neighbouring regions then agree at
   their shared edge without talking to each other, the weather moves across the map like real fronts, and a region
   restart picks up where the pattern is. The region owner's choices stay: weather off, a fixed weather, or "follow
   the grid's weather", with how changeable it is.
4. **The prim particles and flashes** stay as the path for other viewers, so their quality matters less once
   Confluence draws the weather itself. They are not rewritten as part of this.

**Not recommended:**

- *A new, separate module beside OpenSimWeather*: two modules would have to agree on the weather, and the portal
  controls, sky and clean-up would be duplicated.
- *A grid-wide weather service in Robust*: one weather for the whole grid is what point 3 gives without a new
  service, a new port or a dependency of every region on Robust. It can come later if the deterministic pattern is
  not enough (for example to let the grid owner steer a storm).

## The server's part (Confluence-OpenSim)

For OpenSimWeather, roughly in this order:

0. Split the model from the outputs and move the model to continuous values with a grid-wide pattern (the section
   above). The message can ship on the six kinds first, mapped to values, and gain the new model after.
1. Add `"confluence-weather": 1` to `OpenSimExtras` when weather is enabled in the region.
2. Build the message from the module's current state (kind, the profile's numbers on the viewer's scales, wind,
   thunder, aurora, the fade it already does for the sky, time to the next change).
3. Send it to Confluence viewers on arrival, on change and every 5 minutes; send `"active": false` when weather is
   turned off.
4. Track its emitter, flash and thunder ids and send `ConfluenceWeatherObjects` when they change.
5. Phase 3: send `ConfluenceWeatherStrike` for each lightning strike.

No change for other viewers: the particles, the sky override, the sounds and the `WEATHER|<Kind>` broadcast stay as
they are.

## Phases

1. **Phase 1:** the advertisement, the weather message (on the six kinds, mapped to values), the suppress lists, the
   viewer's hook, window switch and demo scenario. The viewer draws its own strikes.
2. **Phase 2:** OpenSimWeather split into model and outputs, the continuous model, and the grid-wide pattern of
   fronts. The message format does not change: its values just move smoothly.
3. **Phase 3:** shared lightning strikes.
4. **Later, open:** fog from the region (OpenSimWeather has none yet); seasons; clouds that grow and fade with the
   weather beyond what the EEP sky gives (a general change that could go to Aurora).

## Open questions for the owner

1. **Default of "Follow the region's weather":** on (proposed), so a Casperia visitor sees the region's weather
   without looking for a switch?
2. **Regions without OpenSimWeather enabled:** keep the user's local Aurora Weather as today (proposed), or force
   clear weather there?
3. **Hypergrid visitors in a Confluence viewer** arriving from another grid that also runs this module: follow it
   too (proposed: yes, the rules above are per region, not per home grid)?
