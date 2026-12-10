//! Confluence only: the region weather of an OpenSim region running
//! OpenSimWeather (Confluence-OpenSim), so that this viewer draws the
//! region's weather with its own rain, snow, wind and thunder, the same for
//! everyone in the region. Design and message contract:
//! docs/CONFLUENCE_REGION_WEATHER.md.
//!
//! The region advertises it with `"confluence-weather": <version>` in
//! SimulatorFeatures' "OpenSimExtras" ([`crate::OpenSimExtras`]) and sends
//! two event-queue messages: [`MESSAGE_WEATHER`] (the weather and its fade)
//! and [`MESSAGE_OBJECTS`] (the module's own prims and sounds, which this
//! viewer hides while it draws the weather itself). Nothing of it is stored
//! on the grid or written into any asset. The viewer ignores all of it on
//! Second Life (`aurora-viewer` `weather::confluence_region`).
//!
//! Everything here is the region's word, so every number is clamped to its
//! range and every list capped: a broken or hostile message can only give a
//! weather within the bounds the window's own sliders allow.

use aurora_llsd::Llsd;
use uuid::Uuid;

/// The event-queue message of the region's weather.
pub const MESSAGE_WEATHER: &str = "ConfluenceWeather";
/// The event-queue message adding and removing the module's own objects.
pub const MESSAGE_OBJECTS: &str = "ConfluenceWeatherObjects";
/// The message version this viewer reads. A region sending a newer one is
/// ignored rather than misread; fields a version adds are ignored too.
pub const VERSION: u32 = 1;

/// The most object or sound ids one message may name: the module keeps a
/// few hundred emitters at most on a crowded region.
const MAX_IDS: usize = 4096;
/// The longest fade or forecast taken, in seconds (a day).
const MAX_SECONDS: f32 = 86_400.0;
/// The longest weather name kept, in characters.
const MAX_KIND: usize = 32;

/// What falls from the sky.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fall {
    #[default]
    None,
    Rain,
    Snow,
}

/// One state of the region's weather, on the scales of the viewer's own
/// weather settings (0..1 unless said otherwise).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WeatherState {
    pub fall: Fall,
    /// How much falls: 0 none, 1 a downpour.
    pub amount: f32,
    pub thunder: bool,
    /// How often lightning strikes: 0.5 is the storm's own pace.
    pub thunder_frequency: f32,
    /// Snowflake size: 0 powder, 1 big wet flakes.
    pub snow_size: f32,
    /// The wind in its lulls and its gusts: 0 calm, 1 a gale.
    pub wind_min: f32,
    pub wind_max: f32,
    /// Where the wind comes from, degrees clockwise from north; `None`:
    /// the way the region's own wind blows.
    pub wind_from: Option<f32>,
    pub aurora: bool,
    pub aurora_intensity: f32,
    /// Fog density: 0 none.
    pub fog: f32,
}

/// The region's weather, as its last [`MESSAGE_WEATHER`] gave it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RegionWeather {
    /// False: the region sets no weather now (turned off, or clear and
    /// calm); the viewer goes back to the user's own.
    pub active: bool,
    /// The weather's name ("Storm"), for the window's summary only: never
    /// mapped to numbers here.
    pub kind: String,
    /// The state its fade starts from; `None`: no fade, `to` at once.
    pub from: Option<WeatherState>,
    pub to: WeatherState,
    /// How long the fade from `from` to `to` takes, from receipt.
    pub fade_seconds: f32,
    /// Until the next change, if the region knows it.
    pub remaining_seconds: Option<f32>,
    /// The module's prims (particle emitters, lightning flashes) now in
    /// the region, and its thunder sounds: hidden while the weather is
    /// drawn natively, so that it does not show twice.
    pub suppress_objects: Vec<Uuid>,
    pub suppress_sounds: Vec<Uuid>,
}

/// A change to the module's objects ([`MESSAGE_OBJECTS`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WeatherObjects {
    pub add: Vec<Uuid>,
    pub remove: Vec<Uuid>,
}

/// The version a region advertises in "OpenSimExtras", or `None` when it
/// does not (or names nothing this viewer reads).
pub fn advertised(extras: &Llsd) -> Option<u32> {
    let v = &extras["confluence-weather"];
    match v {
        Llsd::Integer(_) | Llsd::Real(_) | Llsd::String(_) => {
            let n = v.as_f64();
            (n.is_finite() && n >= 1.0).then_some(n.min(u32::MAX as f64) as u32)
        }
        _ => None,
    }
}

/// A [`MESSAGE_WEATHER`] body, or `None` when it is not one this viewer
/// reads (another version, not a map).
pub fn parse_weather(body: &Llsd) -> Option<RegionWeather> {
    if !body.is_map() || body["version"].as_u32() != VERSION {
        return None;
    }
    let to = state(&body["to"])?;
    let from = if body["from"].is_map() { state(&body["from"]) } else { None };
    let suppress = &body["suppress"];
    Some(RegionWeather {
        active: body["active"].as_bool(),
        kind: body["kind"]
            .to_string_value()
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_KIND)
            .collect::<String>()
            .trim()
            .to_owned(),
        from,
        to,
        fade_seconds: seconds(&body["fade_seconds"]).unwrap_or(0.0),
        remaining_seconds: seconds(&body["remaining_seconds"]),
        suppress_objects: ids(&suppress["objects"]),
        suppress_sounds: ids(&suppress["sounds"]),
    })
}

/// A [`MESSAGE_OBJECTS`] body, or `None` when it is not one this viewer
/// reads.
pub fn parse_objects(body: &Llsd) -> Option<WeatherObjects> {
    if !body.is_map() || body["version"].as_u32() != VERSION {
        return None;
    }
    Some(WeatherObjects {
        add: ids(&body["add"]),
        remove: ids(&body["remove"]),
    })
}

fn state(v: &Llsd) -> Option<WeatherState> {
    if !v.is_map() {
        return None;
    }
    let fall = match v["precipitation"].as_str().to_ascii_lowercase().as_str() {
        "rain" => Fall::Rain,
        "snow" => Fall::Snow,
        _ => Fall::None,
    };
    let wind_min = unit(&v["wind_min"], 0.0);
    // gusts never below the lulls
    let wind_max = unit(&v["wind_max"], wind_min).max(wind_min);
    Some(WeatherState {
        fall,
        amount: unit(&v["amount"], 0.0),
        thunder: v["thunder"].as_bool(),
        thunder_frequency: unit(&v["thunder_frequency"], 0.5),
        snow_size: unit(&v["snow_size"], 0.5),
        wind_min,
        wind_max,
        wind_from: v
            .has("wind_from")
            .then(|| v["wind_from"].as_f64() as f32)
            .filter(|d| d.is_finite())
            .map(|d| d.rem_euclid(360.0)),
        aurora: v["aurora"].as_bool(),
        aurora_intensity: unit(&v["aurora_intensity"], 0.0),
        fog: unit(&v["fog"], 0.0),
    })
}

/// A 0..1 figure, `default` when absent or not a number.
fn unit(v: &Llsd, default: f32) -> f32 {
    if v.is_undef() {
        return default;
    }
    let n = v.as_f64() as f32;
    if n.is_finite() { n.clamp(0.0, 1.0) } else { default }
}

fn seconds(v: &Llsd) -> Option<f32> {
    if v.is_undef() {
        return None;
    }
    let n = v.as_f64() as f32;
    n.is_finite().then(|| n.clamp(0.0, MAX_SECONDS))
}

fn ids(v: &Llsd) -> Vec<Uuid> {
    let mut out: Vec<Uuid> = v
        .as_array()
        .iter()
        .take(MAX_IDS)
        .map(Llsd::as_uuid)
        .filter(|id| !id.is_nil())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn llsd(notation: &str) -> Llsd {
        aurora_llsd::from_notation(notation.as_bytes()).expect("test notation")
    }

    #[test]
    fn a_storm_with_its_fade_and_its_objects_is_read() {
        let body = llsd(
            "{'version':i1,'active':1,'kind':'Storm',\
             'from':{'precipitation':'rain','amount':r0.3,'wind_min':r0.1,'wind_max':r0.3},\
             'to':{'precipitation':'rain','amount':r0.85,'thunder':1,'thunder_frequency':r0.6,\
                   'wind_min':r0.3,'wind_max':r0.7,'wind_from':r70},\
             'fade_seconds':r45,'remaining_seconds':r2410,\
             'suppress':{'objects':[u00000000-0000-0000-0000-000000000002,u00000000-0000-0000-0000-000000000001],\
                         'sounds':[u00000000-0000-0000-0000-000000000003]}}",
        );
        let w = parse_weather(&body).expect("a version 1 weather");
        assert!(w.active);
        assert_eq!(w.kind, "Storm");
        assert_eq!(w.to.fall, Fall::Rain);
        assert_eq!(w.to.amount, 0.85);
        assert!(w.to.thunder);
        assert_eq!(w.to.wind_from, Some(70.0));
        assert_eq!(w.from.expect("a fade").amount, 0.3);
        assert_eq!(w.fade_seconds, 45.0);
        assert_eq!(w.remaining_seconds, Some(2410.0));
        assert_eq!(w.suppress_objects, vec![Uuid::from_u128(1), Uuid::from_u128(2)], "sorted");
        assert_eq!(w.suppress_sounds, vec![Uuid::from_u128(3)]);
    }

    #[test]
    fn another_version_or_a_body_without_a_state_is_refused() {
        assert!(parse_weather(&llsd("{'version':i2,'to':{}}")).is_none());
        assert!(parse_weather(&llsd("{'to':{}}")).is_none(), "no version");
        assert!(parse_weather(&llsd("{'version':i1}")).is_none(), "no state");
        assert!(parse_weather(&llsd("[i1]")).is_none());
        assert!(parse_objects(&llsd("{'version':i3,'add':[]}")).is_none());
    }

    #[test]
    fn the_regions_numbers_are_held_to_the_windows_ranges() {
        let body = llsd(
            "{'version':i1,'active':1,'kind':'Wild\\nname that is far longer than any weather name',\
             'to':{'precipitation':'SNOW','amount':r7,'wind_min':r0.8,'wind_max':r0.2,'wind_from':r-90,\
                   'snow_size':r-1,'fog':'nan'},\
             'fade_seconds':r-5,'remaining_seconds':r1e12}",
        );
        let w = parse_weather(&body).expect("read");
        assert_eq!(w.to.fall, Fall::Snow);
        assert_eq!(w.to.amount, 1.0);
        assert_eq!((w.to.wind_min, w.to.wind_max), (0.8, 0.8), "gusts never below the lulls");
        assert_eq!(w.to.wind_from, Some(270.0));
        assert_eq!(w.to.snow_size, 0.0);
        assert_eq!(w.to.fog, 0.0);
        assert_eq!(w.fade_seconds, 0.0);
        assert_eq!(w.remaining_seconds, Some(MAX_SECONDS));
        assert!(!w.kind.contains('\n'));
        assert!(w.kind.chars().count() <= MAX_KIND);
        assert_eq!(w.from, None);
    }

    #[test]
    fn absent_figures_take_calm_defaults() {
        let w = parse_weather(&llsd("{'version':i1,'active':0,'to':{}}")).expect("read");
        assert!(!w.active);
        assert_eq!(
            w.to,
            WeatherState {
                thunder_frequency: 0.5,
                snow_size: 0.5,
                ..WeatherState::default()
            }
        );
        assert!(w.suppress_objects.is_empty() && w.suppress_sounds.is_empty());
    }

    #[test]
    fn object_changes_drop_nil_ids_and_repeats() {
        let o = parse_objects(&llsd(
            "{'version':i1,'add':[u00000000-0000-0000-0000-000000000005,u00000000-0000-0000-0000-000000000005,\
             u00000000-0000-0000-0000-000000000000],'remove':[u00000000-0000-0000-0000-000000000004]}",
        ))
        .expect("read");
        assert_eq!(o.add, vec![Uuid::from_u128(5)]);
        assert_eq!(o.remove, vec![Uuid::from_u128(4)]);
    }

    #[test]
    fn only_a_positive_version_counts_as_advertised() {
        assert_eq!(advertised(&llsd("{'confluence-weather':i1}")), Some(1));
        assert_eq!(advertised(&llsd("{'confluence-weather':'1'}")), Some(1));
        assert_eq!(advertised(&llsd("{'confluence-weather':i0}")), None);
        assert_eq!(advertised(&llsd("{'GridURL':'x'}")), None);
        assert_eq!(advertised(&llsd("{'confluence-weather':[i1]}")), None);
    }
}
