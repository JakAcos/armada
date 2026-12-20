use crate::state::{Panel, State};
use rune::Color;
use serde::{Deserialize, Serialize};

mod hex {
    use rune::Color;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(color: &Color, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&color.hex())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Color, D::Error> {
        let value = String::deserialize(d)?;
        rune::hex(&value).ok_or_else(|| D::Error::custom(format!("not a color: {value}")))
    }
}

/// The window colors a theme paints, resolved by the bridge from the shared palette roles.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Colors {
    #[serde(with = "hex")]
    pub bg: Color,
    #[serde(with = "hex")]
    pub side: Color,
    #[serde(with = "hex")]
    pub surface: Color,
    #[serde(with = "hex")]
    pub hover: Color,
    #[serde(with = "hex")]
    pub line: Color,
    #[serde(with = "hex")]
    pub ink: Color,
    #[serde(with = "hex")]
    pub muted: Color,
    #[serde(with = "hex")]
    pub accent: Color,
    #[serde(with = "hex")]
    pub accent_ink: Color,
    #[serde(with = "hex")]
    pub tint: Color,
    #[serde(with = "hex")]
    pub warning: Color,
    #[serde(with = "hex")]
    pub error: Color,
}

#[derive(Deserialize)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub custom: bool,
    pub css: bool,
    light: Option<Colors>,
    dark: Option<Colors>,
}

impl Choice {
    pub fn colors(&self, dark: bool) -> Option<Colors> {
        if dark { self.dark } else { self.light }
    }
}

#[derive(Deserialize)]
pub struct Observed {
    complete: bool,
    themes: Vec<Choice>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Picked {
    pub id: String,
    pub label: String,
    pub colors: Colors,
}

/// The theme picked for each appearance with the colors it last resolved to, so a window paints
/// it before the bridge answers. None is Armada's own look.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Chosen {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<Picked>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark: Option<Picked>,
}

impl Chosen {
    pub fn get(&self, dark: bool) -> Option<&Picked> {
        if dark {
            self.dark.as_ref()
        } else {
            self.light.as_ref()
        }
    }

    pub fn colors(&self, dark: bool) -> Option<Colors> {
        self.get(dark).map(|picked| picked.colors)
    }
}

#[derive(Default)]
pub struct Themes {
    pub chosen: Chosen,
    pub list: Vec<Choice>,
    complete: bool,
    pub(crate) revision: u64,
}

impl Themes {
    fn pick(&self, dark: bool, id: &str) -> Option<Picked> {
        let choice = self.list.iter().find(|choice| choice.id == id)?;
        Some(Picked {
            id: choice.id.clone(),
            label: choice.label.clone(),
            colors: choice.colors(dark)?,
        })
    }

    fn resolve(&mut self) {
        let mut chosen = self.chosen.clone();
        for (dark, slot) in [(false, &mut chosen.light), (true, &mut chosen.dark)] {
            let Some(id) = slot.as_ref().map(|picked| picked.id.clone()) else {
                continue;
            };
            // Until the server says which themes it publishes, a missing custom theme may still come.
            if let Some(picked) = self.pick(dark, &id) {
                *slot = Some(picked);
            } else if self.complete {
                *slot = None;
            }
        }
        if chosen != self.chosen {
            self.chosen = chosen;
            self.revision += 1;
        }
    }
}

impl State {
    pub fn show_themes(&mut self) {
        self.close_panel();
        self.panel = Panel::Themes;
    }

    pub fn themes_observed(&mut self, observed: Observed) {
        self.themes.list = observed.themes;
        self.themes.complete = observed.complete;
        self.themes.resolve();
    }

    pub fn choose_theme(&mut self, dark: bool, id: Option<String>) {
        if let Some(main) = self.windows.main() {
            main.update(move |s, _| s.choose_theme(dark, id));
            return;
        }
        let picked = id.and_then(|id| self.themes.pick(dark, &id));
        let slot = if dark {
            &mut self.themes.chosen.dark
        } else {
            &mut self.themes.chosen.light
        };
        *slot = picked;
        self.themes.revision += 1;
        self.sync_appearance();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn colors(bg: &str) -> serde_json::Value {
        json!({
            "bg": bg, "side": "#000000", "surface": "#000000", "hover": "#000000",
            "line": "#000000", "ink": "#ffffff", "muted": "#888888", "accent": "#3355ff",
            "accentInk": "#ffffff", "tint": "#112244", "warning": "#ffaa00", "error": "#ff4444"
        })
    }

    fn observed(complete: bool, themes: serde_json::Value) -> Observed {
        serde_json::from_value(json!({"complete": complete, "themes": themes})).unwrap()
    }

    #[test]
    fn a_picked_custom_theme_survives_until_the_server_lists_its_themes() {
        let mut s = State::default();
        let saved = Picked {
            id: "nightfall".into(),
            label: "Nightfall".into(),
            colors: serde_json::from_value(colors("#1a1b26")).unwrap(),
        };
        s.themes.chosen.dark = Some(saved.clone());
        let grove = json!([{
            "id": "grove", "label": "Grove", "custom": false, "css": false,
            "light": colors("#f4f8f2"), "dark": colors("#101611")
        }]);
        s.themes_observed(observed(false, grove.clone()));
        assert_eq!(s.themes.chosen.dark, Some(saved));
        s.themes_observed(observed(
            true,
            json!([{
                "id": "nightfall", "label": "Nightfall", "custom": true, "css": true,
                "light": null, "dark": colors("#20212c")
            }]),
        ));
        assert_eq!(
            s.themes.chosen.colors(true).map(|c| c.bg),
            rune::hex("#20212c")
        );
        s.themes_observed(observed(true, grove));
        assert_eq!(s.themes.chosen.dark, None);
    }
}
