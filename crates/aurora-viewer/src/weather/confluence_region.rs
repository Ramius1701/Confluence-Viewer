//! Confluence only: the region's weather, drawn natively. An OpenSim region
//! running OpenSimWeather (Confluence-OpenSim) advertises it in
//! "OpenSimExtras" and sends its weather over the event queue
//! (`aurora_net::confluence_weather`); while the user follows it, it takes
//! the place of the Aurora Weather window's own weather, the same for
//! everyone in the region, and the module's particle prims, flash prims
//! and thunder sounds are hidden so that nothing shows twice. Design:
//! docs/CONFLUENCE_REGION_WEATHER.md.
//!
//! Never on Second Life ([`followed`]): Second Life's shared-experience
//! policy forbids it there, and Aurora removed its own region weather for
//! that reason (#4280). On the Casperia grids the owner decided to carry
//! it (2026-12-10). Nothing is written to the grid or read from any asset:
//! the weather arrives in its own message, which is never stored.
//!
//! What the region sets: what falls and how much, the wind, thunder, the
//! northern lights and fog. What stays the user's own: what it costs and how
//! it looks (quality, puddles, settling snow, footprints, snow on avatars,
//! ice, deep snow, draw distances, the aurora's colours and place).

use super::{Precipitation, WeatherSettings};
use aurora_net::confluence_weather::{Fall, RegionWeather, WeatherObjects, WeatherState};
use std::collections::HashSet;
use std::time::Instant;
use uuid::Uuid;

/// How long the viewer fades on its own from what it draws to a region's
/// weather that comes without a fade of its own: on arrival in a region
/// (a crossing, a teleport) and when "Follow the region's weather" is
/// turned on, so that the weather never jumps.
pub const LOCAL_FADE_SECONDS: f32 = 8.0;
/// The most module objects one region's list holds.
const MAX_OBJECTS: usize = 8192;

/// What a region last said about its weather (kept on its `Region`).
#[derive(Debug, Clone, Default)]
pub struct RegionState {
    weather: Option<RegionWeather>,
    received: Option<Instant>,
    /// Counts the weather messages, so that [`Follower`] sees a new one.
    serial: u64,
    /// The module's objects now in the region: the message's list, then
    /// the changes of `ConfluenceWeatherObjects`.
    objects: HashSet<Uuid>,
}

impl RegionState {
    pub fn receive(&mut self, weather: RegionWeather, now: Instant) {
        self.objects = weather.suppress_objects.iter().copied().take(MAX_OBJECTS).collect();
        self.weather = Some(weather);
        self.received = Some(now);
        self.serial += 1;
    }

    pub fn change_objects(&mut self, change: &WeatherObjects) {
        for id in &change.remove {
            self.objects.remove(id);
        }
        for id in &change.add {
            if self.objects.len() >= MAX_OBJECTS {
                break;
            }
            self.objects.insert(*id);
        }
    }

    /// The region's weather, while it sets one.
    pub fn active(&self) -> Option<&RegionWeather> {
        self.weather.as_ref().filter(|w| w.active)
    }

    /// The state the region's own fade has reached at `now`.
    pub fn state_at(&self, now: Instant) -> Option<WeatherState> {
        let w = self.active()?;
        let elapsed = self.received.map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f32());
        Some(match w.from {
            Some(from) if w.fade_seconds > 0.0 => blend(&from, &w.to, elapsed / w.fade_seconds),
            _ => w.to,
        })
    }
}

/// Whether the region's weather is drawn: never on Second Life, only where
/// the region advertises it, and only while the user follows it.
pub fn followed(second_life: bool, advertised: bool, follow: bool) -> bool {
    !second_life && advertised && follow
}

/// `a` to `b` at `t` (0..1). What falls fades out before another kind fades
/// in, and a switch (thunder) changes halfway.
pub fn blend(a: &WeatherState, b: &WeatherState, t: f32) -> WeatherState {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 1.0 };
    let mix = |x: f32, y: f32| x + (y - x) * t;
    let a_falls = a.fall != Fall::None && a.amount > 0.0;
    let b_falls = b.fall != Fall::None && b.amount > 0.0;
    let (fall, amount) = match (a_falls, b_falls) {
        (true, true) if a.fall != b.fall => {
            // rain to snow: the rain eases off in the first half, the snow
            // builds in the second
            if t < 0.5 {
                (a.fall, a.amount * (1.0 - 2.0 * t))
            } else {
                (b.fall, b.amount * (2.0 * t - 1.0))
            }
        }
        (true, false) => (a.fall, a.amount * (1.0 - t)),
        (false, true) => (b.fall, b.amount * t),
        (true, true) => (b.fall, mix(a.amount, b.amount)),
        (false, false) => (b.fall, 0.0),
    };
    let wind_from = match (a.wind_from, b.wind_from) {
        (Some(x), Some(y)) => {
            // the short way round the compass
            let d = (y - x + 540.0).rem_euclid(360.0) - 180.0;
            Some((x + d * t).rem_euclid(360.0))
        }
        (_, to) => to,
    };
    let aurora_a = if a.aurora { a.aurora_intensity } else { 0.0 };
    let aurora_b = if b.aurora { b.aurora_intensity } else { 0.0 };
    let aurora_intensity = mix(aurora_a, aurora_b);
    let wind_min = mix(a.wind_min, b.wind_min);
    WeatherState {
        fall,
        amount,
        thunder: if t < 0.5 { a.thunder } else { b.thunder },
        thunder_frequency: mix(a.thunder_frequency, b.thunder_frequency),
        snow_size: mix(a.snow_size, b.snow_size),
        wind_min,
        wind_max: mix(a.wind_max, b.wind_max).max(wind_min),
        wind_from,
        aurora: aurora_intensity > 0.0,
        aurora_intensity,
        fog: mix(a.fog, b.fog),
    }
}

/// The weather drawn from the region's `state`, with what stays the user's
/// own taken from `own` (their settings, not what is in effect): ready to
/// draw, as [`WeatherSettings::in_effect`] gives it.
pub fn drawn(own: &WeatherSettings, state: &WeatherState) -> WeatherSettings {
    let mut w = own.clone();
    // the region's word, not the window's switches nor the demo variables
    w.enabled = true;
    w.touched = true;
    w.precipitation_on = state.fall != Fall::None && state.amount > 0.0;
    w.precipitation = match state.fall {
        Fall::Snow => Precipitation::Snow,
        _ => Precipitation::Rain,
    };
    w.amount = state.amount;
    w.thunder = state.thunder && state.fall == Fall::Rain;
    w.thunder_frequency = state.thunder_frequency;
    w.snow_size = state.snow_size;
    w.wind_on = state.wind_max > 0.0;
    w.wind_min = state.wind_min;
    w.wind_max = state.wind_max;
    w.wind_follow_region = state.wind_from.is_none();
    if let Some(from) = state.wind_from {
        w.wind_from = from;
    }
    w.aurora = state.aurora && state.aurora_intensity > 0.0;
    w.aurora_intensity = state.aurora_intensity;
    w.fog_on = state.fog > 0.0;
    if w.fog_on {
        w.fog_density = state.fog;
    }
    w.in_effect()
}

/// Keeps what is drawn from jumping: a region's weather that comes with no
/// fade of its own (on arrival, on a crossing, on following again) is faded
/// to from what was drawn, over [`LOCAL_FADE_SECONDS`].
#[derive(Debug, Clone, Default)]
pub struct Follower {
    /// The region and message drawn: a new one is a new source.
    source: Option<(u64, u64)>,
    drawn: Option<WeatherState>,
    fade: Option<(WeatherState, Instant)>,
}

impl Follower {
    /// What to draw now from the region at `handle` (`None`: no region
    /// weather is followed, the user's own weather is drawn).
    pub fn step(&mut self, region: Option<(u64, &RegionState)>, now: Instant) -> Option<WeatherState> {
        let Some((handle, state)) = region else {
            *self = Self::default();
            return None;
        };
        let Some(target) = state.state_at(now) else {
            *self = Self::default();
            return None;
        };
        let source = (handle, state.serial);
        if self.source != Some(source) {
            let own_fade = state.active().is_some_and(|w| w.from.is_some() && w.fade_seconds > 0.0);
            // a region's own fade starts from its own "from"; else from what
            // is drawn (the previous region's, or the user's own: calm)
            self.fade = if own_fade {
                None
            } else {
                Some((self.drawn.unwrap_or_default(), now))
            };
            self.source = Some(source);
        }
        let out = match self.fade {
            Some((from, start)) => {
                let t = now.saturating_duration_since(start).as_secs_f32() / LOCAL_FADE_SECONDS;
                if t >= 1.0 {
                    self.fade = None;
                    target
                } else {
                    blend(&from, &target, t)
                }
            }
            None => target,
        };
        self.drawn = Some(out);
        Some(out)
    }
}

/// The module's objects and sounds hidden while the region's weather is
/// drawn natively (kept on the `World`): the scene leaves the objects out
/// and their particles unemitted, the sounds unplayed. Never saved, and
/// apart from the user's own derender list.
#[derive(Debug, Clone, Default)]
pub struct Hidden {
    objects: HashSet<Uuid>,
    sounds: HashSet<Uuid>,
    /// Counts the changes, for the scene to look at every object again.
    pub version: u64,
}

impl Hidden {
    /// Hide what `region` lists, or nothing (`None`).
    pub fn set(&mut self, region: Option<&RegionState>) {
        let (objects, sounds): (HashSet<Uuid>, HashSet<Uuid>) = match region.and_then(|r| r.active().map(|w| (r, w))) {
            Some((r, w)) => (r.objects.clone(), w.suppress_sounds.iter().copied().collect()),
            None => Default::default(),
        };
        if objects != self.objects || sounds != self.sounds {
            self.objects = objects;
            self.sounds = sounds;
            self.version += 1;
        }
    }

    pub fn hides_object(&self, id: &Uuid) -> bool {
        !id.is_nil() && self.objects.contains(id)
    }

    pub fn hides_sound(&self, asset: &Uuid) -> bool {
        !asset.is_nil() && self.sounds.contains(asset)
    }
}

/// Whether the object at `index` is one of the module's hidden prims, or a
/// prim of one (the scene and the particles ask).
pub fn hides_index(world: &crate::world::World, index: usize) -> bool {
    let hidden = &world.weather_hidden;
    if hidden.objects.is_empty() {
        return false;
    }
    let id_of = |i: usize| world.objects.get(i).map(|o| o.full_id);
    id_of(index).is_some_and(|id| hidden.hides_object(&id))
        || id_of(crate::build::root_of(world, index)).is_some_and(|id| hidden.hides_object(&id))
}

/// What the Aurora Weather window shows of the region's weather, handed to
/// it beside Aurora's own call chain (egui's frame data, [`WindowView::ID`])
/// so that Aurora's code between the app and the window stays unchanged.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowView {
    /// The region shares its weather (off Second Life only).
    pub offered: bool,
    /// The weather drawn now comes from the region.
    pub set_by_region: bool,
    /// What is drawn, when the region sets it.
    pub drawn: Option<WeatherSettings>,
}

impl WindowView {
    pub fn id() -> egui::Id {
        egui::Id::unique("confluence_region_weather_view")
    }

    pub fn publish(ctx: &egui::Context, view: WindowView) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), view));
    }

    pub fn read(ctx: &egui::Context) -> WindowView {
        ctx.data(|d| d.get_temp::<WindowView>(Self::id())).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn rain(amount: f32) -> WeatherState {
        WeatherState {
            fall: Fall::Rain,
            amount,
            wind_min: 0.2,
            wind_max: 0.4,
            thunder_frequency: 0.5,
            snow_size: 0.5,
            ..WeatherState::default()
        }
    }

    fn snow(amount: f32) -> WeatherState {
        WeatherState {
            fall: Fall::Snow,
            ..rain(amount)
        }
    }

    fn weather(from: Option<WeatherState>, to: WeatherState, fade: f32) -> RegionWeather {
        RegionWeather {
            active: true,
            kind: "Rain".into(),
            from,
            to,
            fade_seconds: fade,
            ..RegionWeather::default()
        }
    }

    #[test]
    fn never_on_second_life_nor_where_the_region_does_not_offer_it() {
        assert!(followed(false, true, true));
        assert!(!followed(true, true, true), "Second Life");
        assert!(!followed(false, false, true), "not advertised");
        assert!(!followed(false, true, false), "the user's own weather");
    }

    #[test]
    fn rain_turning_to_snow_eases_off_before_the_snow_builds() {
        let (a, b) = (rain(0.8), snow(0.6));
        let quarter = blend(&a, &b, 0.25);
        assert_eq!(quarter.fall, Fall::Rain);
        assert!((quarter.amount - 0.4).abs() < 1e-5);
        let half = blend(&a, &b, 0.5);
        assert_eq!((half.fall, half.amount), (Fall::Snow, 0.0));
        let end = blend(&a, &b, 1.0);
        assert_eq!((end.fall, end.amount), (Fall::Snow, 0.6));
    }

    #[test]
    fn the_wind_turns_the_short_way_round_the_compass() {
        let a = WeatherState {
            wind_from: Some(350.0),
            ..rain(0.5)
        };
        let b = WeatherState {
            wind_from: Some(30.0),
            ..rain(0.5)
        };
        let mid = blend(&a, &b, 0.5).wind_from.expect("a direction");
        assert!((mid - 10.0).abs() < 1e-3, "{mid}");
    }

    #[test]
    fn the_regions_own_fade_runs_from_receipt() {
        let now = Instant::now();
        let mut r = RegionState::default();
        r.receive(weather(Some(rain(0.2)), rain(1.0), 10.0), now);
        let half = r.state_at(now + Duration::from_secs(5)).expect("active");
        assert!((half.amount - 0.6).abs() < 1e-4);
        assert_eq!(r.state_at(now + Duration::from_secs(60)).expect("active").amount, 1.0);
    }

    #[test]
    fn an_inactive_region_leaves_the_users_own_weather() {
        let mut r = RegionState::default();
        let mut w = weather(None, rain(1.0), 0.0);
        w.active = false;
        r.receive(w, Instant::now());
        assert!(r.state_at(Instant::now()).is_none());
        let mut f = Follower::default();
        assert!(f.step(Some((1, &r)), Instant::now()).is_none());
    }

    #[test]
    fn arriving_without_a_fade_fades_from_what_was_drawn() {
        let now = Instant::now();
        let mut first = RegionState::default();
        first.receive(weather(None, rain(1.0), 0.0), now);
        let mut f = Follower::default();
        // following from nothing: the weather builds from calm
        let start = f.step(Some((1, &first)), now).expect("drawn");
        assert_eq!(start.amount, 0.0);
        let built = f.step(Some((1, &first)), now + Duration::from_secs(9)).expect("drawn");
        assert_eq!(built.amount, 1.0);
        // a neighbour with lighter rain: no jump on the crossing
        let mut second = RegionState::default();
        second.receive(weather(None, rain(0.2), 0.0), now);
        let crossing = f.step(Some((2, &second)), now + Duration::from_secs(10)).expect("drawn");
        assert_eq!(crossing.amount, 1.0);
        let later = f.step(Some((2, &second)), now + Duration::from_secs(14)).expect("drawn");
        assert!((later.amount - 0.6).abs() < 1e-4, "{}", later.amount);
    }

    #[test]
    fn a_region_fade_is_taken_as_it_is() {
        let now = Instant::now();
        let mut r = RegionState::default();
        r.receive(weather(Some(rain(0.0)), rain(1.0), 4.0), now);
        let mut f = Follower::default();
        f.step(Some((1, &r)), now);
        let half = f.step(Some((1, &r)), now + Duration::from_secs(2)).expect("drawn");
        assert!((half.amount - 0.5).abs() < 1e-4);
    }

    #[test]
    fn the_region_sets_the_weather_and_the_user_keeps_its_cost() {
        let own = WeatherSettings {
            enabled: false,
            puddles: false,
            snow_footprints: false,
            fog_density: 0.9,
            aurora_colours: super::super::AuroraColours::Red,
            ..WeatherSettings::default()
        };
        let state = WeatherState {
            thunder: true,
            thunder_frequency: 0.7,
            wind_from: Some(90.0),
            ..rain(0.9)
        };
        let w = drawn(&own, &state);
        assert!(w.enabled && w.precipitation_on && w.thunder);
        assert_eq!(w.amount, 0.9);
        assert_eq!((w.wind_min, w.wind_max), (0.2, 0.4));
        assert!(!w.wind_follow_region);
        assert_eq!(w.wind_from, 90.0);
        assert!(!w.puddles && !w.snow_footprints, "the user's own choices");
        assert_eq!(w.aurora_colours, super::super::AuroraColours::Red);
        assert!(!w.fog_on, "no fog from the region");
        // snow brings no thunder
        assert!(
            !drawn(
                &own,
                &WeatherState {
                    thunder: true,
                    ..snow(0.9)
                }
            )
            .thunder
        );
    }

    #[test]
    fn the_module_objects_follow_the_changes_and_hide_only_while_active() {
        let now = Instant::now();
        let mut r = RegionState::default();
        let mut w = weather(None, rain(1.0), 0.0);
        w.suppress_objects = vec![Uuid::from_u128(1)];
        w.suppress_sounds = vec![Uuid::from_u128(9)];
        r.receive(w, now);
        r.change_objects(&WeatherObjects {
            add: vec![Uuid::from_u128(2)],
            remove: vec![Uuid::from_u128(1)],
        });
        let mut hidden = Hidden::default();
        hidden.set(Some(&r));
        assert!(hidden.hides_object(&Uuid::from_u128(2)) && !hidden.hides_object(&Uuid::from_u128(1)));
        assert!(hidden.hides_sound(&Uuid::from_u128(9)));
        let version = hidden.version;
        hidden.set(Some(&r));
        assert_eq!(hidden.version, version, "no change, no new version");
        hidden.set(None);
        assert!(!hidden.hides_object(&Uuid::from_u128(2)) && !hidden.hides_sound(&Uuid::from_u128(9)));
        assert_eq!(hidden.version, version + 1);
    }
}
