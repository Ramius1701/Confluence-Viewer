//! Confluence only: `AURORA_DEMO_REGION_WEATHER=<weather>|cycle`, the demo
//! region sharing its weather as an OpenSim region running OpenSimWeather
//! does (weather/confluence_region.rs, docs/CONFLUENCE_REGION_WEATHER.md):
//! it advertises "confluence-weather" and sends one weather (clear, sunny,
//! rain, storm, snow, blizzard), or `cycle` goes through them all, one every
//! 30 seconds, each fading in over 10 seconds as the region would send it.
//! The demo plays an OpenSim grid meanwhile (never Second Life). The
//! numbers per weather are the module's built-in profiles (OpenSimWeather
//! 0.7.0's, for rain, storm, snow and blizzard).

use aurora_net::NetEvent;
use aurora_net::confluence_weather::{Fall, RegionWeather, WeatherState};

const ORDER: [&str; 6] = ["clear", "sunny", "rain", "storm", "snow", "blizzard"];
/// Seconds between two weathers of `cycle`, and the fade into each.
const CYCLE_SECONDS: f64 = 30.0;
const FADE_SECONDS: f32 = 10.0;

fn scene() -> Option<String> {
    let v = std::env::var("AURORA_DEMO_REGION_WEATHER").ok()?.trim().to_ascii_lowercase();
    (v == "cycle" || ORDER.contains(&v.as_str())).then_some(v)
}

/// The scenario runs: the demo plays an OpenSim region sharing its weather.
pub fn active() -> bool {
    scene().is_some()
}

/// The weather `kind` in the module's numbers.
fn profile(kind: &str) -> WeatherState {
    let base = WeatherState {
        thunder_frequency: 0.5,
        snow_size: 0.5,
        ..WeatherState::default()
    };
    match kind {
        "sunny" => WeatherState {
            wind_min: 0.05,
            wind_max: 0.15,
            ..base
        },
        "rain" => WeatherState {
            fall: Fall::Rain,
            amount: 0.55,
            wind_min: 0.2,
            wind_max: 0.45,
            ..base
        },
        "storm" => WeatherState {
            fall: Fall::Rain,
            amount: 0.9,
            thunder: true,
            thunder_frequency: 0.6,
            wind_min: 0.45,
            wind_max: 0.85,
            ..base
        },
        "snow" => WeatherState {
            fall: Fall::Snow,
            amount: 0.5,
            wind_min: 0.1,
            wind_max: 0.3,
            ..base
        },
        "blizzard" => WeatherState {
            fall: Fall::Snow,
            amount: 0.95,
            snow_size: 0.3,
            wind_min: 0.6,
            wind_max: 0.95,
            ..base
        },
        _ => base,
    }
}

fn message(kind: &str, from: Option<&str>) -> NetEvent {
    NetEvent::RegionWeather {
        handle: super::HANDLE,
        weather: Box::new(RegionWeather {
            active: true,
            kind: kind.to_owned(),
            from: from.map(profile),
            to: profile(kind),
            fade_seconds: if from.is_some() { FADE_SECONDS } else { 0.0 },
            remaining_seconds: Some(CYCLE_SECONDS as f32),
            ..RegionWeather::default()
        }),
    }
}

/// The region's SimulatorFeatures, advertising its weather.
pub fn simulator_features() -> Option<NetEvent> {
    scene()?;
    Some(NetEvent::SimulatorFeatures {
        handle: super::HANDLE,
        animated_object_max_tris: 0,
        voice_server_type: String::new(),
        stun_servers: String::new(),
        avatar_hover_height: false,
        materials_rate: None,
        materials_max: None,
        lsl_syntax_id: uuid::Uuid::nil(),
        lua_scripts: false,
        grid_status_feed: String::new(),
        grid_status_page: String::new(),
        currency_base_uri: String::new(),
        opensim: aurora_net::OpenSimExtras {
            confluence_weather: Some(aurora_net::confluence_weather::VERSION),
            ..Default::default()
        },
        currency_symbol: String::new(),
        export_supported: false,
        group_chat_post_links: false,
        game_control: false,
    })
}

/// The weather message now due, once each; asked every frame in world.
pub fn tick() -> Option<NetEvent> {
    use std::sync::atomic::{AtomicI64, Ordering};
    static SENT: AtomicI64 = AtomicI64::new(-1);
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let scene = scene()?;
    let secs = START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64();
    // the first a moment after arrival, as the region sends it
    if secs < 2.0 {
        return None;
    }
    let step = if scene == "cycle" {
        ((secs - 2.0) / CYCLE_SECONDS) as i64
    } else {
        0
    };
    if SENT.swap(step, Ordering::Relaxed) == step {
        return None;
    }
    Some(if scene == "cycle" {
        let at = |i: i64| ORDER[i.rem_euclid(ORDER.len() as i64) as usize];
        message(at(step), (step > 0).then(|| at(step - 1)))
    } else {
        message(&scene, None)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profiles_bring_thunder_with_the_storm_only_and_snow_with_the_cold() {
        assert!(profile("storm").thunder);
        assert!(ORDER.iter().filter(|k| **k != "storm").all(|k| !profile(k).thunder));
        assert_eq!(profile("blizzard").fall, Fall::Snow);
        assert_eq!(profile("clear").amount, 0.0);
        for kind in ORDER {
            let p = profile(kind);
            assert!(p.wind_min <= p.wind_max, "{kind}");
        }
    }

    #[test]
    fn a_cycle_message_fades_from_the_weather_before() {
        let NetEvent::RegionWeather { weather, .. } = message("storm", Some("rain")) else {
            panic!("a weather message");
        };
        assert_eq!(weather.from, Some(profile("rain")));
        assert_eq!(weather.fade_seconds, FADE_SECONDS);
        let NetEvent::RegionWeather { weather, .. } = message("snow", None) else {
            panic!("a weather message");
        };
        assert!(weather.from.is_none() && weather.fade_seconds == 0.0);
    }
}
