//! Confluence only: the region weather messages of the event queue
//! (crate::confluence_weather), handed to the viewer with the handle of the
//! region that sent them. A message from a region this session has no
//! circuit to, or that this viewer cannot read, is dropped.
use super::*;
use crate::confluence_weather::{MESSAGE_OBJECTS, MESSAGE_WEATHER, parse_objects, parse_weather};

impl Session<'_> {
    pub(super) fn on_confluence_weather_eq(&self, event: &EqEvent) -> bool {
        let message = event.message.as_str();
        if message != MESSAGE_WEATHER && message != MESSAGE_OBJECTS {
            return false;
        }
        let Some(handle) = self.sims.get(&event.sim).map(|sim| sim.handle) else {
            return true;
        };
        if message == MESSAGE_WEATHER {
            match parse_weather(&event.body) {
                Some(weather) => emit(
                    self.sh,
                    NetEvent::RegionWeather {
                        handle,
                        weather: Box::new(weather),
                    },
                ),
                None => log::warn!("{MESSAGE_WEATHER} ignored: not a version this viewer reads"),
            }
        } else {
            match parse_objects(&event.body) {
                Some(objects) => emit(self.sh, NetEvent::RegionWeatherObjects { handle, objects }),
                None => log::warn!("{MESSAGE_OBJECTS} ignored: not a version this viewer reads"),
            }
        }
        true
    }
}
