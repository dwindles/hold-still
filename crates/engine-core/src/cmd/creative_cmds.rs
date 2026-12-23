//! The creative effects (Filter › Creative) and the game texture filters (Filter › Game Textures):
//! the commands over [`photocraft_algo::creative`]. They run through [`crate::filters::run_filter`],
//! so selections, smart filters, history and Last Filter work as for every other filter.

use photocraft_algo::FilterParams;
use photocraft_algo::creative::{Creative, DitherPattern, RetroPalette};
use serde_json::Value;

use crate::commands::CommandSpec;
use crate::filters_ext::{b, choice, colour, f, seed};

const PATTERNS: &[(&str, DitherPattern)] = &[
    ("bayer4", DitherPattern::Bayer4),
    ("bayer2", DitherPattern::Bayer2),
    ("bayer8", DitherPattern::Bayer8),
    ("noise", DitherPattern::Noise),
    ("none", DitherPattern::None),
];
const PALETTES: &[(&str, RetroPalette)] = &[
    ("handheld", RetroPalette::Handheld),
    ("mono", RetroPalette::Mono),
    ("earlyPc", RetroPalette::EarlyPc),
    ("homeComputer", RetroPalette::HomeComputer),
    ("neon", RetroPalette::Neon),
    ("sepia", RetroPalette::Sepia),
    ("levels", RetroPalette::Levels),
];

/// The filter `id` runs with `p`, or `None` for an id this module does not own.
pub(crate) fn params_for(id: &str, p: &Value) -> Option<FilterParams> {
    // A setting held to the range its dialog offers.
    let n = |k: &str, d: f32, lo: f32, hi: f32| f(p, k, d).clamp(lo, hi);
    let pct = |k: &str, d: f32| n(k, d, 0.0, 100.0);
    let effect = match id {
        "filter.creative.glitch" => Creative::Glitch {
            shift: n("shift", 40.0, 0.0, 1000.0),
            band: n("bandHeight", 12.0, 1.0, 500.0),
            density: pct("density", 35.0),
            split: n("colorSplit", 6.0, 0.0, 200.0),
            scanlines: pct("scanlines", 30.0),
            seed: seed(p),
        },
        "filter.creative.pixelSort" => {
            let (low, high) = (pct("low", 10.0), pct("high", 90.0));
            Creative::PixelSort {
                low: low.min(high),
                high: high.max(low),
                vertical: choice(p, "direction", "horizontal", &[("vertical", true)], false),
                reverse: b(p, "reverse", false),
            }
        }
        "filter.creative.retroDither" => Creative::RetroDither {
            palette: choice(p, "palette", "handheld", PALETTES, RetroPalette::Handheld),
            pattern: choice(p, "pattern", "bayer4", PATTERNS, DitherPattern::Bayer4),
            pixel: n("pixelSize", 4.0, 1.0, 64.0),
            spread: pct("spread", 60.0),
            levels: n("levels", 4.0, 2.0, 32.0),
        },
        "filter.creative.filmLook" => Creative::Film {
            fade: pct("fade", 25.0),
            warmth: n("warmth", 20.0, -100.0, 100.0),
            contrast: n("contrast", 15.0, -100.0, 100.0),
            halation: pct("halation", 35.0),
            radius: n("glowRadius", 18.0, 0.5, 200.0),
            grain: pct("grain", 25.0),
            vignette: pct("vignette", 25.0),
            seed: seed(p),
        },
        "filter.creative.triTone" => Creative::TriTone {
            shadows: colour(p, "shadows", [0.102, 0.039, 0.239, 1.0]),
            midtones: colour(p, "midtones", [0.878, 0.22, 0.431, 1.0]),
            highlights: colour(p, "highlights", [1.0, 0.91, 0.659, 1.0]),
            contrast: n("contrast", 10.0, -100.0, 100.0),
            amount: pct("amount", 100.0),
        },
        "filter.creative.bloom" => Creative::Bloom {
            radius: n("radius", 25.0, 0.5, 300.0),
            threshold: pct("threshold", 60.0),
            intensity: n("intensity", 80.0, 0.0, 300.0),
            tint: colour(p, "tint", [1.0; 4]),
        },
        "filter.creative.colorFringe" => Creative::ColorFringe { amount: n("amount", 8.0, -100.0, 100.0) },
        "filter.creative.tubeScreen" => Creative::TubeScreen {
            spacing: n("lineSpacing", 4.0, 2.0, 40.0),
            lines: pct("lines", 45.0),
            mask: pct("colorMask", 30.0),
            curvature: pct("curvature", 30.0),
            vignette: pct("vignette", 40.0),
        },
        "filter.creative.kaleidoscope" => Creative::Kaleidoscope {
            segments: n("segments", 8.0, 2.0, 48.0),
            angle: n("angle", 0.0, -180.0, 180.0),
            center_x: n("centerX", 0.5, 0.0, 1.0),
            center_y: n("centerY", 0.5, 0.0, 1.0),
            zoom: n("zoom", 100.0, 10.0, 400.0),
        },
        "filter.creative.hexMirror" => Creative::HexMirror {
            radius: n("radius", 80.0, 4.0, 2000.0),
            angle: n("angle", 0.0, -180.0, 180.0),
            center_x: n("centerX", 0.5, 0.0, 1.0),
            center_y: n("centerY", 0.5, 0.0, 1.0),
            blend: pct("blend", 0.0),
        },
        "filter.creative.lightBurst" => Creative::LightBurst {
            center_x: n("centerX", 0.5, 0.0, 1.0),
            center_y: n("centerY", 0.5, 0.0, 1.0),
            length: pct("length", 50.0),
            intensity: n("intensity", 60.0, 0.0, 300.0),
            threshold: pct("threshold", 75.0),
        },
        "filter.creative.vignette" => Creative::Vignette {
            amount: n("amount", 50.0, -100.0, 100.0),
            size: pct("size", 40.0),
            softness: pct("softness", 60.0),
            roundness: pct("roundness", 0.0),
        },
        "filter.game.makeSeamless" => Creative::Seamless { blend: n("blend", 50.0, 2.0, 100.0) },
        "filter.game.normalMap" => Creative::NormalMap {
            strength: n("strength", 50.0, 0.0, 500.0),
            smooth: n("smooth", 1.0, 0.0, 50.0),
            invert_height: b(p, "invertHeight", false),
            flip_green: b(p, "flipGreen", false),
            tileable: b(p, "tileable", true),
        },
        _ => return None,
    };
    Some(FilterParams::Creative(effect))
}

macro_rules! cmd {
    ($id:literal, $label:literal, $menu:literal, $params:literal) => {
        CommandSpec {
            id: $id,
            label: $label,
            menu: &["Filter", $menu],
            shortcut: None,
            params: $params,
            enabled: crate::filters::has_filterable_layer,
            run: |s, p| crate::filters::run_filter(s, $id, p),
            journal: true,
        }
    };
}

/// The command specs, in menu order. Defaults here and in [`params_for`] must agree
/// (`declared_defaults_are_the_ones_used`).
pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!("filter.creative.bloom", "Bloom…", "Creative", r##"{"radius":0.5..300=25,"threshold":0..100=60,"intensity":0..300=80,"tint":color=#ffffff}"##),
        cmd!("filter.creative.colorFringe", "Color Fringe…", "Creative", r##"{"amount":-100..100=8}"##),
        cmd!(
            "filter.creative.filmLook",
            "Film Look…",
            "Creative",
            r##"{"fade":0..100=25,"warmth":-100..100=20,"contrast":-100..100=15,"halation":0..100=35,"glowRadius":0.5..200=18,"grain":0..100=25,"vignette":0..100=25,"seed":u32=0}"##
        ),
        cmd!(
            "filter.creative.glitch",
            "Glitch…",
            "Creative",
            r##"{"shift":0..1000=40,"bandHeight":1..500=12,"density":0..100=35,"colorSplit":0..200=6,"scanlines":0..100=30,"seed":u32=0}"##
        ),
        cmd!(
            "filter.creative.hexMirror",
            "Hex Mirror…",
            "Creative",
            r##"{"radius":4..2000=80,"angle":-180..180=0,"centerX":0..1=0.5,"centerY":0..1=0.5,"blend":0..100=0}"##
        ),
        cmd!(
            "filter.creative.kaleidoscope",
            "Kaleidoscope…",
            "Creative",
            r##"{"segments":2..48=8,"angle":-180..180=0,"centerX":0..1=0.5,"centerY":0..1=0.5,"zoom":10..400=100}"##
        ),
        cmd!(
            "filter.creative.lightBurst",
            "Light Burst…",
            "Creative",
            r##"{"centerX":0..1=0.5,"centerY":0..1=0.5,"length":0..100=50,"intensity":0..300=60,"threshold":0..100=75}"##
        ),
        cmd!(
            "filter.creative.pixelSort",
            "Pixel Sort…",
            "Creative",
            r##"{"low":0..100=10,"high":0..100=90,"direction":"horizontal|vertical","reverse":bool=false}"##
        ),
        cmd!(
            "filter.creative.retroDither",
            "Retro Dither…",
            "Creative",
            r##"{"palette":"handheld|mono|earlyPc|homeComputer|neon|sepia|levels","pattern":"bayer4|bayer2|bayer8|noise|none","pixelSize":1..64=4,"spread":0..100=60,"levels":2..32=4}"##
        ),
        cmd!(
            "filter.creative.triTone",
            "Tri-Tone…",
            "Creative",
            r##"{"shadows":color=#1a0a3d,"midtones":color=#e0386e,"highlights":color=#ffe8a8,"contrast":-100..100=10,"amount":0..100=100}"##
        ),
        cmd!(
            "filter.creative.tubeScreen",
            "Tube Screen…",
            "Creative",
            r##"{"lineSpacing":2..40=4,"lines":0..100=45,"colorMask":0..100=30,"curvature":0..100=30,"vignette":0..100=40}"##
        ),
        cmd!("filter.creative.vignette", "Vignette…", "Creative", r##"{"amount":-100..100=50,"size":0..100=40,"softness":0..100=60,"roundness":0..100=0}"##),
        cmd!("filter.game.makeSeamless", "Make Seamless…", "Game Textures", r##"{"blend":2..100=50}"##),
        cmd!(
            "filter.game.normalMap",
            "Normal Map…",
            "Game Textures",
            r##"{"strength":0..500=50,"smooth":0..50=1,"invertHeight":bool=false,"flipGreen":bool=false,"tileable":bool=true}"##
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param_schema::DefaultValue;
    use serde_json::{Map, json};

    /// The dialog starts from the declared defaults, a script from the ones in `params_for`: both
    /// must give the same picture.
    #[test]
    fn declared_defaults_are_the_ones_used() {
        for spec in specs() {
            let schema = crate::param_schema::Params::parse(spec.params).unwrap();
            let mut declared = Map::new();
            for p in schema.params() {
                let v = match p.default() {
                    Some(DefaultValue::Num(v)) => json!(v),
                    Some(DefaultValue::Bool(v)) => json!(v),
                    Some(DefaultValue::Str(v) | DefaultValue::Symbol(v)) => json!(v),
                    None => continue,
                };
                declared.insert(p.key().into(), v);
            }
            // Colours differ by rounding to 8 bits.
            let round = |p: FilterParams| {
                let mut v = serde_json::to_value(p).unwrap();
                fn walk(v: &mut Value) {
                    match v {
                        Value::Number(n) => *v = json!((n.as_f64().unwrap() * 100.0).round() / 100.0),
                        Value::Array(a) => a.iter_mut().for_each(walk),
                        Value::Object(o) => o.values_mut().for_each(walk),
                        _ => {}
                    }
                }
                walk(&mut v);
                v
            };
            assert_eq!(round(params_for(spec.id, &Value::Object(declared)).unwrap()), round(params_for(spec.id, &json!({})).unwrap()), "{}", spec.id);
        }
    }

    #[test]
    fn an_effect_is_one_undo_step() {
        let mut s = crate::session();
        s.execute("file.new", json!({"width": 64, "height": 48})).unwrap();
        let before = s.active().unwrap().doc.layers[0].surface().unwrap().rgba(1, 1);
        s.execute("filter.creative.vignette", json!({"amount": 100, "size": 0})).unwrap();
        assert!(s.active().unwrap().doc.layers[0].surface().unwrap().rgba(1, 1)[0] < before[0] - 0.2);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.active().unwrap().doc.layers[0].surface().unwrap().rgba(1, 1), before);
    }
}
