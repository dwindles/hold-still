//! Layer › Looks: ready-made colour looks. A look is a group of ordinary adjustment layers above
//! the active layer, added in one undo step, so every part of it can be edited, masked or switched
//! off afterwards, and its strength is the group's opacity.

use photocraft_doc::{BlendMode, Group, Layer, LayerContent};
use serde_json::{Value, json};

use super::layer_params::mask_new_layer;
use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session};
use photocraft_color::ColorMode;

/// A look: its id, its name and its adjustments from the bottom up, each a kind and the settings
/// its `layer.newAdjustmentLayer.<kind>` command takes.
struct Look {
    id: &'static str,
    name: &'static str,
    layers: &'static [(&'static str, &'static str)],
}

const LOOKS: &[Look] = &[
    Look {
        id: "goldenHour",
        name: "Golden Hour",
        layers: &[
            ("vibrance", r#"{"vibrance":20,"temperature":28,"tint":4}"#),
            ("colorBalance", r#"{"shadows":[6,0,-8],"midtones":[8,2,-10],"highlights":[10,4,-18]}"#),
            ("curves", r#"{"points":[[0,8],[64,66],[190,204],[255,255]]}"#),
        ],
    },
    Look {
        id: "tealAndOrange",
        name: "Teal and Orange",
        layers: &[
            ("colorBalance", r#"{"shadows":[-22,4,18],"midtones":[4,0,-2],"highlights":[20,4,-22]}"#),
            ("curves", r#"{"points":[[0,0],[64,54],[190,202],[255,255]]}"#),
            ("vibrance", r#"{"vibrance":22}"#),
        ],
    },
    Look {
        id: "moodyFilm",
        name: "Moody Film",
        layers: &[
            ("vibrance", r#"{"vibrance":-18,"saturation":-12}"#),
            ("curves", r#"{"points":[[0,18],[70,58],[180,176],[255,238]]}"#),
            ("colorBalance", r#"{"shadows":[-8,2,8],"highlights":[8,2,-8]}"#),
            ("grain", r#"{"amount":22,"size":22}"#),
        ],
    },
    Look {
        id: "vintageFade",
        name: "Vintage Fade",
        layers: &[
            ("curves", r#"{"points":[[0,56],[70,96],[185,184],[255,222]]}"#),
            ("photoFilter", r##"{"color":"#e8a860","density":32}"##),
            ("vibrance", r#"{"saturation":-28}"#),
        ],
    },
    Look {
        id: "nightCity",
        name: "Night City",
        layers: &[
            ("exposure", r#"{"exposure":-1.0}"#),
            ("colorBalance", r#"{"shadows":[-18,-4,34],"midtones":[-22,-6,30],"highlights":[10,0,-6]}"#),
            ("curves", r#"{"points":[[0,0],[60,44],[190,206],[255,255]]}"#),
        ],
    },
    Look {
        id: "noir",
        name: "Noir",
        layers: &[("blackWhite", "{}"), ("curves", r#"{"points":[[0,0],[72,40],[182,214],[255,255]]}"#), ("grain", r#"{"amount":18,"size":20}"#)],
    },
    Look {
        id: "softPastel",
        name: "Soft Pastel",
        layers: &[
            ("curves", r#"{"points":[[0,34],[90,122],[190,212],[255,250]]}"#),
            ("vibrance", r#"{"vibrance":14,"saturation":-14}"#),
            ("colorBalance", r#"{"shadows":[6,-2,8],"highlights":[4,0,4]}"#),
        ],
    },
    Look {
        id: "neonGlow",
        name: "Neon Glow",
        layers: &[
            ("vibrance", r#"{"vibrance":45,"saturation":18}"#),
            ("colorBalance", r#"{"shadows":[8,-18,28],"midtones":[8,-10,12],"highlights":[-6,4,12]}"#),
            ("curves", r#"{"points":[[0,0],[66,48],[180,206],[255,255]]}"#),
        ],
    },
    Look {
        id: "thumbnailPop",
        name: "Thumbnail Pop",
        layers: &[
            ("curves", r#"{"points":[[0,0],[58,46],[128,138],[196,216],[255,255]]}"#),
            ("vibrance", r#"{"vibrance":42,"saturation":10}"#),
            ("brightnessContrast", r#"{"brightness":8,"contrast":16}"#),
        ],
    },
    Look { id: "cleanProduct", name: "Clean Product", layers: &[("levels", r#"{"inBlack":4,"inWhite":238}"#), ("vibrance", r#"{"vibrance":12}"#)] },
    Look {
        id: "desertHeat",
        name: "Desert Heat",
        layers: &[
            ("photoFilter", r##"{"color":"#ff7a1a","density":30}"##),
            ("curves", r#"{"points":[[0,10],[70,68],[185,200],[255,252]]}"#),
            ("vibrance", r#"{"vibrance":10,"saturation":-6}"#),
        ],
    },
    Look {
        id: "coldWinter",
        name: "Cold Winter",
        layers: &[
            ("vibrance", r#"{"vibrance":-10,"saturation":-16,"temperature":-26}"#),
            ("colorBalance", r#"{"shadows":[-8,0,12],"highlights":[-6,2,10]}"#),
            ("curves", r#"{"points":[[0,6],[70,72],[185,202],[255,255]]}"#),
        ],
    },
];

const CHOOSE: &str = "layer.looks.choose";

fn enabled(s: &Session) -> std::result::Result<(), String> {
    match s.active() {
        None => Err("no document open".into()),
        Some(d) if d.doc.mode != ColorMode::Rgb => Err("looks need an RGB document".into()),
        Some(_) => Ok(()),
    }
}

/// The look `id` as a layer group; `strength` (0..100) becomes the group's opacity.
pub(crate) fn look_group(id: &str, strength: f64) -> Result<Layer> {
    let look = LOOKS.iter().find(|l| l.id == id).ok_or_else(|| EngineError::Other(format!("unknown look `{id}`")))?;
    let mut children = Vec::with_capacity(look.layers.len());
    for (kind, params) in look.layers {
        let params: Value = serde_json::from_str(params).map_err(|e| EngineError::Other(format!("{}: {e}", look.name)))?;
        let adjustment = crate::adjust_params::from_params(kind, &params, None, ColorMode::Rgb)?;
        let mut layer = Layer::new(adjustment.layer_label().to_string(), LayerContent::Adjustment(adjustment));
        if let LayerContent::Adjustment(a) = &mut layer.content {
            crate::adjust_params::assign_grain_seed(a, layer.id);
        }
        children.push(layer);
    }
    let mut group = Layer::new(look.name, LayerContent::Group(Group { children, expanded: false, artboard: None, frame_stroke: None }));
    group.blend = BlendMode::PassThrough;
    group.opacity = (strength / 100.0) as f32;
    Ok(group)
}

/// Adds the look `id`; `strength` (0..100) becomes the group's opacity.
fn apply(s: &mut Session, cmd: &str, id: &str, p: &Value) -> Result<Value> {
    enabled(s).map_err(EngineError::Other)?;
    let bad = |msg: String| EngineError::BadParams { cmd: cmd.into(), msg };
    let look = LOOKS.iter().find(|l| l.id == id).ok_or_else(|| bad(format!("unknown look `{id}`")))?;
    let strength = match p.get("strength") {
        None | Some(Value::Null) => 100.0,
        Some(v) => v.as_f64().filter(|v| (0.0..=100.0).contains(v)).ok_or_else(|| bad("strength must be a number in 0..100".into()))?,
    };
    let mut group = look_group(id, strength)?;
    let group = s.edit(&format!("{} Look", look.name), |doc, active| {
        // A selection limits the look to itself, as it does for a new adjustment layer.
        mask_new_layer(doc, &mut group, &Value::Null, cmd, false)?;
        let id = crate::layer_place::insert_new(doc, *active, group, crate::layer_place::Place::Adjustment);
        *active = Some(id);
        Ok(id)
    })?;
    Ok(json!({"layer": group.0}))
}

macro_rules! look {
    ($id:literal, $label:literal) => {
        CommandSpec {
            id: concat!("layer.looks.", $id),
            label: $label,
            menu: &["Layer", "Looks"],
            shortcut: None,
            params: r##"{"strength":0..100?}"##,
            enabled,
            run: |s, p| apply(s, concat!("layer.looks.", $id), $id, p),
            journal: true,
        }
    };
}

/// The command specs: the dialog with every look and a live preview, then one command per look.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: CHOOSE,
            label: "Choose a Look…",
            menu: &["Layer", "Looks"],
            shortcut: None,
            params: r##"{"look":"goldenHour|tealAndOrange|moodyFilm|vintageFade|nightCity|noir|softPastel|neonGlow|thumbnailPop|cleanProduct|desertHeat|coldWinter","strength":0..100=100}"##,
            enabled,
            run: |s, p| apply(s, CHOOSE, p.get("look").and_then(Value::as_str).unwrap_or("goldenHour"), p),
            journal: true,
        },
        look!("goldenHour", "Golden Hour"),
        look!("tealAndOrange", "Teal and Orange"),
        look!("moodyFilm", "Moody Film"),
        look!("vintageFade", "Vintage Fade"),
        look!("nightCity", "Night City"),
        look!("noir", "Noir"),
        look!("softPastel", "Soft Pastel"),
        look!("neonGlow", "Neon Glow"),
        look!("thumbnailPop", "Thumbnail Pop"),
        look!("cleanProduct", "Clean Product"),
        look!("desertHeat", "Desert Heat"),
        look!("coldWinter", "Cold Winter"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The parser skips keys it doesn't know, so a misspelt one would leave its layer doing nothing.
    #[test]
    fn every_setting_of_every_look_takes_effect() {
        for look in LOOKS {
            for (kind, params) in look.layers {
                let all: serde_json::Map<String, Value> = serde_json::from_str(params).unwrap();
                let parsed =
                    |p: &serde_json::Map<String, Value>| crate::adjust_params::from_params(kind, &Value::Object(p.clone()), None, ColorMode::Rgb).unwrap();
                for key in all.keys() {
                    let mut without = all.clone();
                    without.remove(key);
                    assert_ne!(parsed(&all), parsed(&without), "{}: {kind} ignores `{key}`", look.name);
                }
            }
        }
    }

    fn session() -> Session {
        let mut s = crate::session();
        s.execute("file.new", json!({"width": 24, "height": 16})).unwrap();
        s.edit("Paint", |doc, _| {
            let surface = doc.layers[0].surface_mut().unwrap();
            surface.fill_rect(photocraft_geom::Rect::new(0, 0, 12, 16), &[0.7, 0.4, 0.3, 1.0]);
            surface.fill_rect(photocraft_geom::Rect::new(12, 0, 24, 16), &[0.2, 0.3, 0.6, 1.0]);
            Ok(())
        })
        .unwrap();
        s
    }

    fn seen(s: &Session, x: i32) -> [f32; 4] {
        let doc = &s.active().unwrap().doc;
        crate::file_cmds::flattened(doc, photocraft_color::PixelFormat::RGBA8).rgba(x, 4)
    }

    fn change(a: [f32; 4], b: [f32; 4]) -> f32 {
        (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn every_look_changes_the_picture_and_one_undo_takes_it_away() {
        // Every look has a menu command, and the chooser lists it.
        let specs = specs();
        for look in LOOKS {
            assert!(specs[0].params.contains(look.id) && specs.iter().any(|c| c.id.strip_prefix("layer.looks.") == Some(look.id)), "{}", look.id);
            let mut s = session();
            let before = (seen(&s, 4), seen(&s, 20));
            s.execute(&format!("layer.looks.{}", look.id), json!({})).unwrap();
            assert!(change(before.0, seen(&s, 4)).max(change(before.1, seen(&s, 20))) > 0.02, "{}", look.id);
            assert_eq!(s.active().unwrap().doc.layers.len(), 2);
            s.execute("edit.undo", json!({})).unwrap();
            assert_eq!((seen(&s, 4), seen(&s, 20)), before, "{}", look.id);
        }
    }

    #[test]
    fn strength_and_a_selection_limit_the_look() {
        let mut full = session();
        let before = seen(&full, 4);
        full.execute(CHOOSE, json!({"look": "noir"})).unwrap();
        let mut half = session();
        half.execute(CHOOSE, json!({"look": "noir", "strength": 40})).unwrap();
        let (full, half) = (change(before, seen(&full, 4)), change(before, seen(&half, 4)));
        assert!(half > 0.01 && half < full * 0.8, "{half} of {full}");

        let mut s = session();
        let outside = seen(&s, 20);
        s.execute("select.rect", json!({"x": 0, "y": 0, "width": 12, "height": 16})).unwrap();
        s.execute(CHOOSE, json!({"look": "noir"})).unwrap();
        assert_eq!(seen(&s, 20), outside);
        assert!(change(before, seen(&s, 4)) > 0.01);
        assert!(s.execute(CHOOSE, json!({"look": "nope"})).is_err());
    }
}
