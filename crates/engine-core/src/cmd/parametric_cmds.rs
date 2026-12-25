//! The parametric filters (Filter › Parametric) and the photo tools that are filters (Filter › Photo): the commands
//! over [`photocraft_algo::parametric`]. They run through [`crate::filters::run_filter`], so selections, smart
//! filters, filter layers, history and Last Filter work as for every other filter.
//!
//! The declared parameters are the only list of settings: [`params_for`] reads ranges and defaults from them, and
//! hands the numbers, colours and mode over in the order they are declared.

use std::sync::OnceLock;

use photocraft_algo::FilterParams;
use photocraft_algo::parametric::{COLOURS, Kind, NUMBERS, Parametric};
use serde_json::Value;

use crate::commands::CommandSpec;
use crate::filters_ext::{colour, f, seed};
use crate::param_schema::{self, DefaultValue, Param, Params, Ty};

/// The filter a command runs.
const KINDS: &[(&str, Kind)] = &[
    ("filter.parametric.bwVintage", Kind::BwVintage),
    ("filter.parametric.blockGlitch", Kind::BlockGlitch),
    ("filter.parametric.chromaticAberration", Kind::ChromaticAberration),
    ("filter.parametric.color", Kind::Color),
    ("filter.parametric.distortion", Kind::Distortion),
    ("filter.parametric.duotone", Kind::Duotone),
    ("filter.parametric.embroidery", Kind::Embroidery),
    ("filter.parametric.emboss", Kind::Emboss),
    ("filter.parametric.glass", Kind::Glass),
    ("filter.parametric.halftone", Kind::Halftone),
    ("filter.parametric.hologram", Kind::Hologram),
    ("filter.parametric.oilPaint", Kind::OilPaint),
    ("filter.parametric.pattern", Kind::Pattern),
    ("filter.parametric.pixelate", Kind::Pixelate),
    ("filter.parametric.rain", Kind::Rain),
    ("filter.parametric.scratchPhoto", Kind::ScratchPhoto),
    ("filter.parametric.snow", Kind::Snow),
    ("filter.parametric.spherify", Kind::Spherify),
    ("filter.parametric.sticker", Kind::Sticker),
    ("filter.parametric.symmetry", Kind::Symmetry),
    ("filter.parametric.vintagePhoto", Kind::VintagePhoto),
    ("filter.photo.blemishes", Kind::Blemishes),
    ("filter.photo.cameraAngle", Kind::CameraTilt),
    ("filter.photo.colorVibrance", Kind::ColorVibrance),
    ("filter.photo.glow", Kind::Glow),
    ("filter.photo.light", Kind::Light),
    ("filter.photo.lightSources", Kind::LightSources),
    ("filter.photo.removeHaze", Kind::RemoveAmbient),
    ("filter.photo.wrap", Kind::Wrap),
];

/// Each command's declared parameters, read once.
fn declared(id: &str) -> Option<&'static Params> {
    static ALL: OnceLock<Vec<(&'static str, Params)>> = OnceLock::new();
    ALL.get_or_init(|| specs().iter().filter_map(|s| Some((s.id, Params::parse(s.params)?))).collect()).iter().find(|(k, _)| *k == id).map(|(_, p)| p)
}

/// The value of a number, held to the range its dialog offers.
fn number(q: &Param, p: &Value) -> f32 {
    let start = match q.default() {
        Some(DefaultValue::Num(v)) => *v as f32,
        _ => 0.0,
    };
    let v = f(p, q.key(), start);
    match q.range() {
        Some((lo, hi)) => v.clamp(lo as f32, hi as f32),
        None => v,
    }
}

/// The filter `id` runs with `p`, or `None` for an id this module does not own.
pub(crate) fn params_for(id: &str, p: &Value) -> Option<FilterParams> {
    let kind = KINDS.iter().find(|(k, _)| *k == id)?.1;
    let mut filter = Parametric { kind, n: [0.0; NUMBERS], c: [[1.0; 4]; COLOURS], mode: 0, seed: seed(p) };
    let (mut numbers, mut colours) = (filter.n.iter_mut(), filter.c.iter_mut());
    for q in declared(id)?.params().filter(|q| q.key() != "seed") {
        match q.kinds.as_slice() {
            [param_schema::Kind::Choice(options)] => {
                let named = p.get(q.key()).and_then(Value::as_str);
                filter.mode = options.iter().position(|o| Some(o.as_str()) == named).unwrap_or(0) as u8;
            }
            [param_schema::Kind::Type { ty: Ty::Color, .. }] => {
                let start = match q.default() {
                    Some(DefaultValue::Str(v) | DefaultValue::Symbol(v)) => colour(&serde_json::json!({ "c": v }), "c", [1.0; 4]),
                    _ => [1.0; 4],
                };
                if let Some(slot) = colours.next() {
                    *slot = colour(p, q.key(), start);
                }
            }
            _ => {
                if let Some(slot) = numbers.next() {
                    *slot = number(q, p);
                }
            }
        }
    }
    Some(FilterParams::Parametric(filter))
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

/// The command specs, in menu order.
pub fn specs() -> Vec<CommandSpec> {
    let mut all = parametric();
    all.extend(photo());
    all
}

fn parametric() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "filter.parametric.bwVintage",
            "Black and White Vintage…",
            "Parametric",
            r##"{"contrast":0..100=40,"fade":0..100=30,"grain":0..100=35,"dust":0..100=25,"vignette":0..100=45,"tint":color=#e8dcc4,"seed":u32=0}"##
        ),
        cmd!(
            "filter.parametric.blockGlitch",
            "Block Glitch…",
            "Parametric",
            r##"{"amount":0..100=40,"blockSize":1..100=18,"colorSplit":0..100=20,"noise":0..100=15,"scanlines":0..100=25,"seed":u32=0}"##
        ),
        cmd!(
            "filter.parametric.chromaticAberration",
            "Chromatic Aberration…",
            "Parametric",
            r##"{"direction":"radial|linear","amount":0..100=30,"angle":-180..180=0,"falloff":0..100=40}"##
        ),
        cmd!(
            "filter.parametric.color",
            "Color…",
            "Parametric",
            r##"{"hue":-180..180=0,"saturation":-100..100=25,"brightness":-100..100=0,"contrast":-100..100=10,"temperature":-100..100=0,"tint":-100..100=0}"##
        ),
        cmd!(
            "filter.parametric.distortion",
            "Distortion…",
            "Parametric",
            r##"{"style":"liquid|waves|ripples","amount":0..100=30,"scale":1..100=25,"detail":0..100=35,"seed":u32=0}"##
        ),
        cmd!(
            "filter.parametric.duotone",
            "Duotone…",
            "Parametric",
            r##"{"shadows":color=#2a0a5e,"highlights":color=#ffcf5c,"contrast":-100..100=15,"amount":0..100=100}"##
        ),
        cmd!(
            "filter.parametric.embroidery",
            "Embroidery…",
            "Parametric",
            r##"{"stitchLength":4..60=20,"thread":1..20=4.5,"angle":-90..90=35,"relief":0..100=65,"variation":0..100=25,"seed":u32=0}"##
        ),
        cmd!(
            "filter.parametric.emboss",
            "Color Emboss…",
            "Parametric",
            r##"{"depth":0..100=45,"angle":-180..180=135,"softness":0..100=12,"color":0..100=100}"##
        ),
        cmd!(
            "filter.parametric.glass",
            "Glass…",
            "Parametric",
            r##"{"style":"ribbed|blocks|bubbles|frosted","size":1..100=15,"refraction":0..100=50,"frost":0..100=8,"shine":0..100=40,"seed":u32=0}"##
        ),
        cmd!(
            "filter.parametric.halftone",
            "Halftone…",
            "Parametric",
            r##"{"shape":"dots|lines|diamonds|cmyk","size":2..60=11,"angle":-90..90=45,"softness":0..100=10,"contrast":-100..100=20,"ink":color=#16130f,"paper":color=#f6f0e2}"##
        ),
        cmd!(
            "filter.parametric.hologram",
            "Hologram…",
            "Parametric",
            r##"{"style":"foil|projection","strength":0..100=80,"scale":1..100=35,"angle":-90..90=30,"scanlines":0..100=15,"sparkle":0..100=30,"tint":color=#8fe9ff,"seed":u32=0}"##
        ),
        cmd!("filter.parametric.oilPaint", "Oil Painting…", "Parametric", r##"{"brush":1..40=9,"relief":0..100=45,"detail":0..100=50,"seed":u32=0}"##),
        cmd!(
            "filter.parametric.pattern",
            "Pattern Generator…",
            "Parametric",
            r##"{"layout":"grid|brick|mirror|scatter","size":4..100=25,"gap":0..100=0,"rotation":-180..180=0,"variation":0..100=0,"background":color=#ffffff,"seed":u32=0}"##
        ),
        cmd!(
            "filter.parametric.pixelate",
            "Pixelate…",
            "Parametric",
            r##"{"shape":"squares|circles|hexagons|diamonds|triangles","size":1..100=12,"gap":0..100=0,"background":color=#000000}"##
        ),
        cmd!(
            "filter.parametric.rain",
            "Rain…",
            "Parametric",
            r##"{"amount":0..100=50,"length":0..100=40,"angle":-60..60=12,"width":0..100=30,"mist":0..100=25,"seed":u32=0}"##
        ),
        cmd!(
            "filter.parametric.scratchPhoto",
            "Scratched Photo…",
            "Parametric",
            r##"{"scratches":0..100=45,"dust":0..100=40,"stains":0..100=25,"fade":0..100=25,"angle":-90..90=4,"seed":u32=0}"##
        ),
        cmd!(
            "filter.parametric.snow",
            "Snow…",
            "Parametric",
            r##"{"amount":0..100=50,"size":0..100=40,"softness":0..100=45,"wind":-100..100=20,"haze":0..100=25,"seed":u32=0}"##
        ),
        cmd!(
            "filter.parametric.spherify",
            "Spherify…",
            "Parametric",
            r##"{"size":5..150=85,"bulge":-100..100=80,"shading":0..100=40,"centerX":0..1=0.5,"centerY":0..1=0.5}"##
        ),
        cmd!(
            "filter.parametric.sticker",
            "Sticker…",
            "Parametric",
            r##"{"border":0..100=25,"shadow":0..100=50,"distance":0..100=20,"gloss":0..100=25,"borderColor":color=#ffffff}"##
        ),
        cmd!(
            "filter.parametric.symmetry",
            "Symmetry…",
            "Parametric",
            r##"{"keep":"left|right|quarters","angle":-180..180=0,"centerX":0..1=0.5,"centerY":0..1=0.5}"##
        ),
        cmd!(
            "filter.parametric.vintagePhoto",
            "Vintage Photo…",
            "Parametric",
            r##"{"fade":0..100=45,"warmth":0..100=40,"grain":0..100=30,"lightLeak":0..100=35,"vignette":0..100=35,"border":0..100=0,"seed":u32=0}"##
        ),
    ]
}

fn photo() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "filter.photo.cameraAngle",
            "Camera Angle…",
            "Photo",
            r##"{"edges":"clear|filled","turn":-75..75=20,"tilt":-75..75=0,"roll":-180..180=0,"zoom":20..300=100,"perspective":0..100=60}"##
        ),
        cmd!(
            "filter.photo.colorVibrance",
            "Color and Vibrance…",
            "Photo",
            r##"{"temperature":-100..100=0,"tint":-100..100=0,"vibrance":-100..100=25,"saturation":-100..100=0}"##
        ),
        cmd!(
            "filter.photo.glow",
            "Glow…",
            "Photo",
            r##"{"style":"bloom|motion|streak","amount":0..100=40,"radius":1..100=35,"threshold":0..100=70,"warmth":-100..100=15,"angle":-180..180=20}"##
        ),
        cmd!(
            "filter.photo.light",
            "Light…",
            "Photo",
            r##"{"exposure":-5..5=0,"contrast":-100..100=0,"highlights":-100..100=0,"shadows":-100..100=0,"whites":-100..100=0,"blacks":-100..100=0}"##
        ),
        cmd!(
            "filter.photo.lightSources",
            "Light Sources…",
            "Photo",
            r##"{"original":0..100=45,"relief":0..100=50,"x1":-0.5..1.5=0.25,"y1":-0.5..1.5=0.3,"power1":0..200=100,"size1":1..100=45,"color1":color=#ffd9a0,"x2":-0.5..1.5=0.85,"y2":-0.5..1.5=0.6,"power2":0..200=0,"size2":1..100=40,"color2":color=#7fb4ff,"x3":-0.5..1.5=0.5,"y3":-0.5..1.5=0.05,"power3":0..200=0,"size3":1..100=40,"color3":color=#ff6fa8}"##
        ),
        cmd!(
            "filter.photo.blemishes",
            "Remove Blemishes…",
            "Photo",
            r##"{"size":1..100=22,"sensitivity":0..100=55,"strength":0..100=100,"keepMarks":0..100=50}"##
        ),
        cmd!("filter.photo.removeHaze", "Remove Haze and Glare…", "Photo", r##"{"fog":0..100=80,"smoke":0..100=30,"glare":0..100=30,"keepSky":0..100=50}"##),
        cmd!(
            "filter.photo.wrap",
            "Wrap Around Object…",
            "Photo",
            r##"{"surface":"upright|sideways|ball|flag","curve":0..100=60,"tilt":-100..100=30,"taper":-100..100=0,"shading":0..100=60}"##
        ),
    ]
}

#[cfg(test)]
#[path = "parametric_cmds_tests.rs"]
mod parametric_cmds_tests;
