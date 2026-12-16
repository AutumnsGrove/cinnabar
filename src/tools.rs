//! The sprite room's painting tools, and `probe`.
//!
//! A painter hands us a tool name and untyped JSON. `parse` turns that into a typed `Call` or a
//! `Refusal`; `apply` runs a `Call` against the canvas. Nothing here decides anything for the
//! painter (rule 4): every tool covers exactly the cells it was asked to and nothing else, and
//! none of them picks a colour, smooths an edge or tidies up. `undo`, `done` and the other
//! tools that are about the sitting rather than the canvas are handled by the loop.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::canvas::{Canvas, EMPTY};
use crate::palette::Palette;
use crate::render::MAX_ZOOM;
use crate::shapes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Mirror left to right.
    Horizontal,
    /// Mirror top to bottom.
    Vertical,
}

/// A tool call that has been understood.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    Px {
        x: u32,
        y: u32,
        c: String,
    },
    Line {
        x0: u32,
        y0: u32,
        x1: u32,
        y1: u32,
        c: String,
    },
    Rect {
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        c: String,
        fill: bool,
    },
    Ellipse {
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        c: String,
        fill: bool,
    },
    /// Flood fill from a point.
    Fill {
        x: u32,
        y: u32,
        c: String,
    },
    Flip {
        axis: Axis,
    },
    /// Clockwise, by 90, 180 or 270 degrees.
    Rotate {
        deg: u16,
    },
    Clear {
        c: String,
    },
    /// Copy a rectangle of a published sprite onto the canvas. Its empty pixels are left alone,
    /// so a sprite with a transparent background stamps as its shape and not as a box.
    Stamp {
        /// The id of a published asset.
        src: String,
        sx: u32,
        sy: u32,
        sw: u32,
        sh: u32,
        x: u32,
        y: u32,
        flip: Option<Axis>,
    },
    /// Sample one pixel (`w` and `h` of 1) or a rectangle.
    Probe {
        x: u32,
        y: u32,
        w: u32,
        h: u32,
    },
}

impl Call {
    /// Whether this call changes the canvas, which decides whether the log calls it an `op`
    /// or a `read`.
    pub fn mutates(&self) -> bool {
        !matches!(self, Call::Probe { .. })
    }

    /// The published asset this call copies from, if it copies from one. The loop and replay
    /// both need to fetch it before the call can run.
    pub fn stamp_source(&self) -> Option<&str> {
        match self {
            Call::Stamp { src, .. } => Some(src),
            _ => None,
        }
    }
}

fn filled() -> bool {
    true
}

// One args struct per shape of arguments. `deny_unknown_fields` is the point: a painter that
// writes `"colour"` for `"c"` is told so, rather than having the field silently dropped.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PxArgs {
    x: u32,
    y: u32,
    c: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LineArgs {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    c: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BoxArgs {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    c: String,
    /// Filled unless told otherwise, which is what `rect` meant before it had a choice.
    #[serde(default = "filled")]
    fill: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FillArgs {
    x: u32,
    y: u32,
    c: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FlipArgs {
    axis: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RotateArgs {
    deg: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClearArgs {
    c: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbeArgs {
    x: u32,
    y: u32,
    // Both or neither: a probe is a pixel, or a rectangle.
    w: Option<u32>,
    h: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StampArgs {
    src: String,
    sx: u32,
    sy: u32,
    sw: u32,
    sh: u32,
    x: u32,
    y: u32,
    flip: Option<String>,
}

/// A tool call the studio will not perform. Every refusal is logged (K17), with a stable
/// `reason` code the painter and the replay can both rely on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    UnknownTool(String),
    BadArgs(String),
    UnknownColour(String),
    OutOfBounds(String),
    /// A well-formed call that this canvas cannot do, such as rotating a wide canvas by 90.
    Unsupported(String),
    /// What the call would create is already there, such as publishing under a taken name.
    Exists(String),
    /// The call names a published asset that is not in the library, or cannot be read.
    UnknownAsset(String),
}

impl Refusal {
    pub fn reason(&self) -> &'static str {
        match self {
            Refusal::UnknownTool(_) => "unknown_tool",
            Refusal::BadArgs(_) => "bad_args",
            Refusal::UnknownColour(_) => "unknown_colour",
            Refusal::OutOfBounds(_) => "out_of_bounds",
            Refusal::Unsupported(_) => "unsupported",
            Refusal::Exists(_) => "exists",
            Refusal::UnknownAsset(_) => "unknown_asset",
        }
    }

    pub fn detail(&self) -> &str {
        match self {
            Refusal::UnknownTool(d)
            | Refusal::BadArgs(d)
            | Refusal::UnknownColour(d)
            | Refusal::OutOfBounds(d)
            | Refusal::Unsupported(d)
            | Refusal::Exists(d)
            | Refusal::UnknownAsset(d) => d,
        }
    }
}

/// What a successful call did.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The canvas changed. `previous` holds `(position, old value)` for every pixel written,
    /// which is all a one-step undo needs.
    Mutated { previous: Vec<(usize, u8)> },
    /// The canvas did not change. The string is what the painter was shown.
    Observed(String),
}

pub fn parse(tool: &str, args: &Value) -> Result<Call, Refusal> {
    // `from_value` takes ownership, so this clones the (tiny) args. Cheap, and it keeps the
    // caller's copy intact for the log.
    fn args_of<T: for<'de> Deserialize<'de>>(tool: &str, args: &Value) -> Result<T, Refusal> {
        // A call with no arguments arrives as `null`; read it as `{}` so a missing field is
        // reported by name rather than as "invalid type: null".
        let args = if args.is_null() {
            Value::Object(Default::default())
        } else {
            args.clone()
        };
        serde_json::from_value(args)
            .map_err(|e| Refusal::BadArgs(format!("`{tool}` arguments: {e}")))
    }
    fn sized(tool: &str, w: u32, h: u32) -> Result<(), Refusal> {
        if w == 0 || h == 0 {
            return Err(Refusal::BadArgs(format!(
                "`{tool}` needs w and h of at least 1"
            )));
        }
        Ok(())
    }

    match tool {
        "px" => {
            let a: PxArgs = args_of(tool, args)?;
            Ok(Call::Px {
                x: a.x,
                y: a.y,
                c: a.c,
            })
        }
        "line" => {
            let a: LineArgs = args_of(tool, args)?;
            Ok(Call::Line {
                x0: a.x0,
                y0: a.y0,
                x1: a.x1,
                y1: a.y1,
                c: a.c,
            })
        }
        "rect" | "ellipse" => {
            let a: BoxArgs = args_of(tool, args)?;
            sized(tool, a.w, a.h)?;
            let (x, y, w, h, c, fill) = (a.x, a.y, a.w, a.h, a.c, a.fill);
            Ok(if tool == "rect" {
                Call::Rect {
                    x,
                    y,
                    w,
                    h,
                    c,
                    fill,
                }
            } else {
                Call::Ellipse {
                    x,
                    y,
                    w,
                    h,
                    c,
                    fill,
                }
            })
        }
        "fill" => {
            let a: FillArgs = args_of(tool, args)?;
            Ok(Call::Fill {
                x: a.x,
                y: a.y,
                c: a.c,
            })
        }
        "flip" => {
            let a: FlipArgs = args_of(tool, args)?;
            let axis = match a.axis.as_str() {
                "horizontal" => Axis::Horizontal,
                "vertical" => Axis::Vertical,
                other => {
                    return Err(Refusal::BadArgs(format!(
                        "`flip` axis must be `horizontal` or `vertical`, not `{other}`"
                    )));
                }
            };
            Ok(Call::Flip { axis })
        }
        "rotate" => {
            let a: RotateArgs = args_of(tool, args)?;
            if !matches!(a.deg, 90 | 180 | 270) {
                return Err(Refusal::BadArgs(format!(
                    "`rotate` deg must be 90, 180 or 270, not {}",
                    a.deg
                )));
            }
            Ok(Call::Rotate { deg: a.deg })
        }
        "clear" => {
            let a: ClearArgs = args_of(tool, args)?;
            Ok(Call::Clear { c: a.c })
        }
        "stamp" => {
            let a: StampArgs = args_of(tool, args)?;
            sized(tool, a.sw, a.sh)?;
            let flip = match a.flip.as_deref() {
                None => None,
                Some("horizontal") => Some(Axis::Horizontal),
                Some("vertical") => Some(Axis::Vertical),
                Some(other) => {
                    return Err(Refusal::BadArgs(format!(
                        "`stamp` flip must be `horizontal` or `vertical`, not `{other}`"
                    )));
                }
            };
            Ok(Call::Stamp {
                src: a.src,
                sx: a.sx,
                sy: a.sy,
                sw: a.sw,
                sh: a.sh,
                x: a.x,
                y: a.y,
                flip,
            })
        }
        "probe" => {
            let a: ProbeArgs = args_of(tool, args)?;
            let (w, h) = match (a.w, a.h) {
                (None, None) => (1, 1),
                (Some(w), Some(h)) => {
                    sized(tool, w, h)?;
                    (w, h)
                }
                _ => {
                    return Err(Refusal::BadArgs(
                        "`probe` takes both w and h for a rectangle, or neither for a pixel".into(),
                    ));
                }
            };
            Ok(Call::Probe {
                x: a.x,
                y: a.y,
                w,
                h,
            })
        }
        other => Err(Refusal::UnknownTool(format!(
            "there is no tool called `{other}`"
        ))),
    }
}

/// Run a call. Every refusal is decided before the first pixel is touched, so a refused call
/// never leaves a half-painted canvas behind.
pub fn apply(canvas: &mut Canvas, palette: &Palette, call: &Call) -> Result<Outcome, Refusal> {
    apply_with(canvas, palette, call, None)
}

/// Run a call that may need a source canvas: `stamp` copies from one. The caller fetches it by
/// `Call::stamp_source`, which keeps this function free of files, so it can be used the same way
/// by the live loop and by replay.
pub fn apply_with(
    canvas: &mut Canvas,
    palette: &Palette,
    call: &Call,
    source: Option<&Canvas>,
) -> Result<Outcome, Refusal> {
    match call {
        Call::Stamp {
            sx,
            sy,
            sw,
            sh,
            x,
            y,
            flip,
            ..
        } => {
            let source = source.ok_or_else(|| {
                Refusal::Unsupported("`stamp` needs its source asset to be loaded".into())
            })?;
            check_box(source, "stamp source", *sx, *sy, *sw, *sh)?;
            check_box(canvas, "stamp", *x, *y, *sw, *sh)?;
            let mut previous = Vec::new();
            for dy in 0..*sh {
                for dx in 0..*sw {
                    // Which source pixel lands on this destination pixel, after any flip.
                    let from_x = match flip {
                        Some(Axis::Horizontal) => sx + (sw - 1 - dx),
                        _ => sx + dx,
                    };
                    let from_y = match flip {
                        Some(Axis::Vertical) => sy + (sh - 1 - dy),
                        _ => sy + dy,
                    };
                    let value = source.get(from_x, from_y).unwrap_or(EMPTY);
                    if value == EMPTY {
                        continue;
                    }
                    if let Some(index) = canvas.index(x + dx, y + dy) {
                        previous.push((index, canvas.set_index(index, value)));
                    }
                }
            }
            Ok(Outcome::Mutated { previous })
        }
        Call::Px { x, y, c } => {
            let colour = colour_value(palette, c)?;
            check_cell(canvas, *x, *y)?;
            Ok(paint(canvas, [(*x, *y)], colour))
        }
        Call::Line { x0, y0, x1, y1, c } => {
            let colour = colour_value(palette, c)?;
            // A line between two on-canvas points stays on the canvas, so the ends are enough.
            check_cell(canvas, *x0, *y0)?;
            check_cell(canvas, *x1, *y1)?;
            Ok(paint(
                canvas,
                shapes::line_cells(*x0, *y0, *x1, *y1),
                colour,
            ))
        }
        Call::Rect {
            x,
            y,
            w,
            h,
            c,
            fill,
        } => {
            let colour = colour_value(palette, c)?;
            check_box(canvas, "rect", *x, *y, *w, *h)?;
            Ok(paint(
                canvas,
                shapes::rect_cells(*x, *y, *w, *h, *fill),
                colour,
            ))
        }
        Call::Ellipse {
            x,
            y,
            w,
            h,
            c,
            fill,
        } => {
            let colour = colour_value(palette, c)?;
            check_box(canvas, "ellipse", *x, *y, *w, *h)?;
            Ok(paint(
                canvas,
                shapes::ellipse_cells(*x, *y, *w, *h, *fill),
                colour,
            ))
        }
        Call::Fill { x, y, c } => {
            let colour = colour_value(palette, c)?;
            check_cell(canvas, *x, *y)?;
            let region = flood_region(canvas, *x, *y);
            Ok(paint(canvas, region, colour))
        }
        Call::Clear { c } => {
            let colour = colour_value(palette, c)?;
            let new = vec![colour; canvas.pixels().len()];
            Ok(Outcome::Mutated {
                previous: canvas.replace_pixels(&new),
            })
        }
        Call::Flip { axis } => {
            let (w, h) = (canvas.width() as usize, canvas.height() as usize);
            let old = canvas.pixels().to_vec();
            let mut new = old.clone();
            for y in 0..h {
                for x in 0..w {
                    let (nx, ny) = match axis {
                        Axis::Horizontal => (w - 1 - x, y),
                        Axis::Vertical => (x, h - 1 - y),
                    };
                    new[ny * w + nx] = old[y * w + x];
                }
            }
            Ok(Outcome::Mutated {
                previous: canvas.replace_pixels(&new),
            })
        }
        Call::Rotate { deg } => {
            let (w, h) = (canvas.width() as usize, canvas.height() as usize);
            if *deg != 180 && w != h {
                // Rotating a wide canvas a quarter turn would change its size, and a canvas is
                // declared once, at the start. Refuse rather than quietly resize.
                return Err(Refusal::Unsupported(format!(
                    "rotating {w}x{h} by {deg} would change its size; only 180 works on a canvas that is not square"
                )));
            }
            let old = canvas.pixels().to_vec();
            let mut new = old.clone();
            for y in 0..h {
                for x in 0..w {
                    // Clockwise: where does the pixel at (x, y) end up?
                    let (nx, ny) = match deg {
                        90 => (h - 1 - y, x),
                        180 => (w - 1 - x, h - 1 - y),
                        _ => (y, w - 1 - x),
                    };
                    new[ny * w + nx] = old[y * w + x];
                }
            }
            Ok(Outcome::Mutated {
                previous: canvas.replace_pixels(&new),
            })
        }
        Call::Probe { x, y, w, h } => {
            if (*w, *h) == (1, 1) {
                let value = canvas
                    .get(*x, *y)
                    .ok_or_else(|| out_of_bounds(canvas, *x, *y))?;
                return Ok(Outcome::Observed(describe_pixel(palette, *x, *y, value)));
            }
            check_box(canvas, "probe", *x, *y, *w, *h)?;
            Ok(Outcome::Observed(describe_region(
                canvas, palette, *x, *y, *w, *h,
            )))
        }
    }
}

/// Write `value` to each cell and return what was there. The cells are already known to be on
/// the canvas.
fn paint(canvas: &mut Canvas, cells: impl IntoIterator<Item = (u32, u32)>, value: u8) -> Outcome {
    let mut previous = Vec::new();
    for (x, y) in cells {
        if let Some(index) = canvas.index(x, y) {
            previous.push((index, canvas.set_index(index, value)));
        }
    }
    Outcome::Mutated { previous }
}

/// The 4-connected region of identical pixels around `(x, y)`. Iterative, with an explicit
/// stack, because a recursive fill on a big canvas is a stack overflow waiting for a map.
fn flood_region(canvas: &Canvas, x: u32, y: u32) -> Vec<(u32, u32)> {
    let Some(target) = canvas.get(x, y) else {
        return Vec::new();
    };
    let mut seen = vec![false; canvas.pixels().len()];
    let mut region = Vec::new();
    let mut stack = vec![(x, y)];
    while let Some((cx, cy)) = stack.pop() {
        let Some(index) = canvas.index(cx, cy) else {
            continue;
        };
        if seen[index] || canvas.pixels()[index] != target {
            continue;
        }
        seen[index] = true;
        region.push((cx, cy));
        // `checked_sub` and `wrapping` are not needed: `index` already refuses what is off the
        // canvas, and u32 underflow is avoided by skipping the step instead.
        if cx > 0 {
            stack.push((cx - 1, cy));
        }
        if cy > 0 {
            stack.push((cx, cy - 1));
        }
        stack.push((cx + 1, cy));
        stack.push((cx, cy + 1));
    }
    region
}

/// A palette name, or `empty`, which paints the pixel back to nothing: the way to make a
/// transparent background, or to take back a pixel without undoing it.
fn colour_value(palette: &Palette, name: &str) -> Result<u8, Refusal> {
    if name == "empty" {
        return Ok(EMPTY);
    }
    palette.index_of(name).ok_or_else(|| {
        Refusal::UnknownColour(format!("`{name}` is not in the {} palette", palette.name))
    })
}

fn check_cell(canvas: &Canvas, x: u32, y: u32) -> Result<(), Refusal> {
    canvas
        .index(x, y)
        .map(|_| ())
        .ok_or_else(|| out_of_bounds(canvas, x, y))
}

fn check_box(canvas: &Canvas, tool: &str, x: u32, y: u32, w: u32, h: u32) -> Result<(), Refusal> {
    // u64, so a huge `x + w` is a refusal and not an overflow.
    let right = u64::from(x) + u64::from(w);
    let bottom = u64::from(y) + u64::from(h);
    if right > u64::from(canvas.width()) || bottom > u64::from(canvas.height()) {
        return Err(Refusal::OutOfBounds(format!(
            "{tool} {w}x{h} at ({x}, {y}) does not fit a {}x{} canvas",
            canvas.width(),
            canvas.height()
        )));
    }
    Ok(())
}

fn out_of_bounds(canvas: &Canvas, x: u32, y: u32) -> Refusal {
    Refusal::OutOfBounds(format!(
        "({x}, {y}) is off a {}x{} canvas",
        canvas.width(),
        canvas.height()
    ))
}

/// What `probe` tells the painter about one pixel: the colour's name and its numbers. Numbers
/// and no verdict (rule 4): "it looks a bit dark" is not information, `luminance 41` is, and
/// what to do about it is still the painter's call.
fn describe_pixel(palette: &Palette, x: u32, y: u32, value: u8) -> String {
    if value == EMPTY {
        return format!("({x}, {y}) empty");
    }
    match palette.colour(value) {
        Some(c) => format!(
            "({x}, {y}) {} luminance {} hue {} value {}",
            c.name,
            c.luminance(),
            c.hue(),
            c.value()
        ),
        // Only a canvas loaded from a file can hold this, and the gate will say so too.
        None => format!("({x}, {y}) off-palette({value})"),
    }
}

/// A rectangle as a count of each colour, most common first, and the mean luminance of the
/// painted pixels. Ties break by name so the same region always reads the same.
fn describe_region(canvas: &Canvas, palette: &Palette, x: u32, y: u32, w: u32, h: u32) -> String {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    let (mut painted, mut luminance_sum) = (0u64, 0u64);
    for row in y..y + h {
        for col in x..x + w {
            match canvas.get(col, row) {
                Some(EMPTY) | None => *counts.entry("empty".into()).or_default() += 1,
                Some(v) => match palette.colour(v) {
                    Some(c) => {
                        *counts.entry(c.name.clone()).or_default() += 1;
                        painted += 1;
                        luminance_sum += u64::from(c.luminance());
                    }
                    None => *counts.entry(format!("off-palette({v})")).or_default() += 1,
                },
            }
        }
    }
    let mut ordered: Vec<(String, u32)> = counts.into_iter().collect();
    // `BTreeMap` already yields names in order, and a stable sort by count keeps that order
    // among equal counts.
    ordered.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    let list: Vec<String> = ordered
        .iter()
        .map(|(name, n)| format!("{n} {name}"))
        .collect();
    // `checked_div` returns `None` for a zero divisor, so the empty case is the type's job.
    let mean = match (luminance_sum + painted / 2).checked_div(painted) {
        Some(mean) => format!("mean luminance {mean}"),
        None => "no painted pixels".to_string(),
    };
    format!("({x}, {y}) {w}x{h}: {}; {mean}", list.join(", "))
}

/// JSON-schema descriptions of the sprite room's tool surface, for a model provider's tool
/// definitions and for the prompt. They describe what each tool takes and returns and never
/// advise (rule 4): the one exception is the persona, which is the place instructions live.
///
/// Kept beside `parse` so a tool added to the room has to be described in the same file.
pub fn schemas() -> Vec<Value> {
    let colour = || {
        json!({
            "type": "string",
            "description": "a palette colour name, or `empty` to erase the pixel"
        })
    };
    let readonly = || {
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        })
    };
    vec![
        json!({
            "name": "px",
            "description": "Paint one pixel. Returns the number of pixels changed.",
            "parameters": {
                "type": "object",
                "properties": {
                    "x": {"type": "integer", "minimum": 0},
                    "y": {"type": "integer", "minimum": 0},
                    "c": colour()
                },
                "required": ["x", "y", "c"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "line",
            "description": "Paint a line between two on-canvas points. Returns pixels changed.",
            "parameters": {
                "type": "object",
                "properties": {
                    "x0": {"type": "integer", "minimum": 0},
                    "y0": {"type": "integer", "minimum": 0},
                    "x1": {"type": "integer", "minimum": 0},
                    "y1": {"type": "integer", "minimum": 0},
                    "c": colour()
                },
                "required": ["x0", "y0", "x1", "y1", "c"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "rect",
            "description": "Paint a filled rectangle, or its 1px outline when fill is false. Returns pixels changed.",
            "parameters": {
                "type": "object",
                "properties": {
                    "x": {"type": "integer", "minimum": 0},
                    "y": {"type": "integer", "minimum": 0},
                    "w": {"type": "integer", "minimum": 1},
                    "h": {"type": "integer", "minimum": 1},
                    "c": colour(),
                    "fill": {"type": "boolean", "default": true}
                },
                "required": ["x", "y", "w", "h", "c"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "ellipse",
            "description": "Paint a filled ellipse inside the box, or its 1px outline when fill is false. Returns pixels changed.",
            "parameters": {
                "type": "object",
                "properties": {
                    "x": {"type": "integer", "minimum": 0},
                    "y": {"type": "integer", "minimum": 0},
                    "w": {"type": "integer", "minimum": 1},
                    "h": {"type": "integer", "minimum": 1},
                    "c": colour(),
                    "fill": {"type": "boolean", "default": true}
                },
                "required": ["x", "y", "w", "h", "c"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "fill",
            "description": "Flood-fill the connected region of identical pixels at (x, y). Returns pixels changed.",
            "parameters": {
                "type": "object",
                "properties": {
                    "x": {"type": "integer", "minimum": 0},
                    "y": {"type": "integer", "minimum": 0},
                    "c": colour()
                },
                "required": ["x", "y", "c"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "flip",
            "description": "Mirror the whole canvas. Returns pixels changed.",
            "parameters": {
                "type": "object",
                "properties": {
                    "axis": {"type": "string", "enum": ["horizontal", "vertical"]}
                },
                "required": ["axis"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "rotate",
            "description": "Rotate the whole canvas clockwise. 90 and 270 are refused on a non-square canvas. Returns pixels changed.",
            "parameters": {
                "type": "object",
                "properties": {
                    "deg": {"type": "integer", "enum": [90, 180, 270]}
                },
                "required": ["deg"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "clear",
            "description": "Fill the whole canvas with one colour. Returns pixels changed.",
            "parameters": {
                "type": "object",
                "properties": {"c": colour()},
                "required": ["c"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "stamp",
            "description": "Copy a rectangle of a published asset onto the canvas; the source's empty pixels are left alone. Returns pixels changed.",
            "parameters": {
                "type": "object",
                "properties": {
                    "src": {"type": "string", "description": "a published asset id"},
                    "sx": {"type": "integer", "minimum": 0},
                    "sy": {"type": "integer", "minimum": 0},
                    "sw": {"type": "integer", "minimum": 1},
                    "sh": {"type": "integer", "minimum": 1},
                    "x": {"type": "integer", "minimum": 0},
                    "y": {"type": "integer", "minimum": 0},
                    "flip": {"type": "string", "enum": ["horizontal", "vertical"]}
                },
                "required": ["src", "sx", "sy", "sw", "sh", "x", "y"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "probe",
            "description": "Sample one pixel, or a rectangle when w and h are both given, without changing anything. Returns palette names, luminance, hue and value as numbers.",
            "parameters": {
                "type": "object",
                "properties": {
                    "x": {"type": "integer", "minimum": 0},
                    "y": {"type": "integer", "minimum": 0},
                    "w": {"type": "integer", "minimum": 1},
                    "h": {"type": "integer", "minimum": 1}
                },
                "required": ["x", "y"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "canvas",
            "description": "Describe the canvas size and palette. Takes no arguments.",
            "parameters": readonly()
        }),
        json!({
            "name": "look",
            "description": "Render the canvas as two pictures: a zoom for checking pixels and the asset at true size on its ground in the 320x180 screen, plus the gate's current failures. Runs the gate first.",
            "parameters": {
                "type": "object",
                "properties": {
                    "zoom": {"type": "integer", "minimum": 1, "maximum": MAX_ZOOM}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "palette",
            "description": "List every ramp darkest to lightest with each colour's luminance. Takes no arguments.",
            "parameters": readonly()
        }),
        json!({
            "name": "check",
            "description": "Run the gate now and return each check's verdict and number. Takes no arguments.",
            "parameters": readonly()
        }),
        json!({
            "name": "note",
            "description": "Write a line to the sitting's journal, for later steps or later sittings.",
            "parameters": {
                "type": "object",
                "properties": {"text": {"type": "string"}},
                "required": ["text"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "undo",
            "description": "Revert the most recent op, once, until a new op is made. Takes no arguments; may be refused with a reason.",
            "parameters": readonly()
        }),
        json!({
            "name": "read",
            "description": "Read an input of this sitting as plain text.",
            "parameters": {
                "type": "object",
                "properties": {
                    "what": {
                        "type": "string",
                        "enum": ["brief", "assets", "this", "journal", "log"]
                    }
                },
                "required": ["what"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "publish",
            "description": "Name the asset, declare the ground colours or ramps it sits on, and write it to the library with its manifest. Fixes the canvas for the rest of the sitting.",
            "parameters": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "the asset id; a taken name is refused"},
                    "ground": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "ramp or colour names; defaults to the sitting's declared ground"
                    }
                },
                "required": ["name"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "done",
            "description": "End the sitting. The gate still runs after it. Takes no arguments.",
            "parameters": readonly()
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn palette() -> Palette {
        Palette::from_json(
            r##"{"name":"t","version":1,"colours":[
                {"name":"a","hex":"#000000"},{"name":"b","hex":"#111111"},{"name":"c","hex":"#222222"}]}"##,
        )
        .unwrap()
    }

    fn call(tool: &str, args: Value) -> Call {
        parse(tool, &args).expect("should parse")
    }

    fn run(canvas: &mut Canvas, tool: &str, args: Value) -> Outcome {
        apply(canvas, &palette(), &call(tool, args)).expect("should apply")
    }

    /// The canvas as text: `.` empty, otherwise the colour's index as a digit.
    fn show(canvas: &Canvas) -> Vec<String> {
        (0..canvas.height())
            .map(|y| {
                (0..canvas.width())
                    .map(|x| match canvas.get(x, y).unwrap() {
                        EMPTY => '.',
                        v => char::from(b'0' + v),
                    })
                    .collect()
            })
            .collect()
    }

    fn canvas(w: u32, h: u32) -> Canvas {
        Canvas::blank(w, h).unwrap()
    }

    #[test]
    fn px_sets_one_pixel_and_reports_what_was_there() {
        let mut c = canvas(4, 4);
        let outcome = run(&mut c, "px", json!({"x":1,"y":2,"c":"b"}));
        assert_eq!(c.get(1, 2), Some(1));
        assert_eq!(
            outcome,
            Outcome::Mutated {
                previous: vec![(9, EMPTY)]
            }
        );
    }

    #[test]
    fn rect_is_filled_by_default_and_an_outline_on_request() {
        let mut c = canvas(5, 4);
        run(&mut c, "rect", json!({"x":1,"y":1,"w":3,"h":3,"c":"b"}));
        assert_eq!(show(&c), [".....", ".111.", ".111.", ".111."]);

        let mut o = canvas(5, 4);
        run(
            &mut o,
            "rect",
            json!({"x":1,"y":1,"w":3,"h":3,"c":"b","fill":false}),
        );
        assert_eq!(show(&o), [".....", ".111.", ".1.1.", ".111."]);
    }

    #[test]
    fn line_and_ellipse_paint_what_the_shapes_say() {
        let mut c = canvas(6, 3);
        run(&mut c, "line", json!({"x0":0,"y0":0,"x1":5,"y1":2,"c":"c"}));
        assert_eq!(c.get(0, 0), Some(2));
        assert_eq!(c.get(5, 2), Some(2));

        let mut e = canvas(5, 5);
        run(&mut e, "ellipse", json!({"x":0,"y":0,"w":5,"h":5,"c":"a"}));
        assert_eq!(e.get(2, 2), Some(0));
        assert_eq!(
            e.get(0, 0),
            Some(EMPTY),
            "the corner of the box is outside the ellipse"
        );
    }

    #[test]
    fn fill_stops_at_a_wall_and_does_not_leak_diagonally() {
        let mut c = canvas(4, 4);
        // A diagonal wall of `a`: 4-connected fill must not slip between its cells.
        for i in 0..4 {
            run(&mut c, "px", json!({"x":i,"y":i,"c":"a"}));
        }
        run(&mut c, "fill", json!({"x":3,"y":0,"c":"b"}));
        assert_eq!(show(&c), ["0111", ".011", "..01", "...0"]);
    }

    #[test]
    fn filling_with_the_colour_already_there_changes_nothing() {
        let mut c = canvas(3, 3);
        run(&mut c, "rect", json!({"x":0,"y":0,"w":3,"h":3,"c":"a"}));
        let before = c.hash();
        run(&mut c, "fill", json!({"x":1,"y":1,"c":"a"}));
        assert_eq!(c.hash(), before);
    }

    #[test]
    fn clear_and_the_empty_colour_both_erase() {
        let mut c = canvas(3, 2);
        run(&mut c, "clear", json!({"c":"b"}));
        assert!(c.pixels().iter().all(|&p| p == 1));
        run(&mut c, "px", json!({"x":0,"y":0,"c":"empty"}));
        assert_eq!(c.get(0, 0), Some(EMPTY));
        run(&mut c, "clear", json!({"c":"empty"}));
        assert!(c.pixels().iter().all(|&p| p == EMPTY));
    }

    #[test]
    fn flip_mirrors_and_flipping_twice_is_the_identity() {
        let mut c = canvas(3, 2);
        run(&mut c, "px", json!({"x":0,"y":0,"c":"a"}));
        run(&mut c, "px", json!({"x":2,"y":1,"c":"b"}));
        let original = c.hash();

        run(&mut c, "flip", json!({"axis":"horizontal"}));
        assert_eq!(show(&c), ["..0", "1.."]);
        run(&mut c, "flip", json!({"axis":"horizontal"}));
        assert_eq!(c.hash(), original);

        run(&mut c, "flip", json!({"axis":"vertical"}));
        assert_eq!(show(&c), ["..1", "0.."]);
    }

    #[test]
    fn rotate_is_clockwise_and_four_quarter_turns_come_home() {
        let mut c = canvas(3, 3);
        run(&mut c, "px", json!({"x":0,"y":0,"c":"a"}));
        let original = c.hash();

        run(&mut c, "rotate", json!({"deg":90}));
        assert_eq!(
            c.get(2, 0),
            Some(0),
            "top-left goes to top-right when turned clockwise"
        );
        run(&mut c, "rotate", json!({"deg":90}));
        assert_eq!(c.get(2, 2), Some(0));
        run(&mut c, "rotate", json!({"deg":180}));
        assert_eq!(c.hash(), original);
        run(&mut c, "rotate", json!({"deg":270}));
        run(&mut c, "rotate", json!({"deg":90}));
        assert_eq!(c.hash(), original);
    }

    #[test]
    fn a_wide_canvas_only_rotates_by_180() {
        let mut c = canvas(4, 2);
        let before = c.hash();
        let quarter = call("rotate", json!({"deg":90}));
        let refusal = apply(&mut c, &palette(), &quarter).unwrap_err();
        assert_eq!(refusal.reason(), "unsupported");
        assert_eq!(c.hash(), before);
        run(&mut c, "rotate", json!({"deg":180}));
    }

    #[test]
    fn whole_canvas_tools_record_only_the_pixels_they_changed_and_restore_exactly() {
        let mut c = canvas(3, 3);
        run(&mut c, "px", json!({"x":0,"y":0,"c":"a"}));
        let before = c.hash();
        let Outcome::Mutated { previous } = run(&mut c, "rotate", json!({"deg":90})) else {
            panic!("rotate mutates");
        };
        assert_eq!(
            previous.len(),
            2,
            "one pixel left (0,0) and one arrived at (2,0)"
        );
        c.restore(&previous);
        assert_eq!(c.hash(), before);
    }

    #[test]
    fn a_refusal_leaves_the_canvas_untouched() {
        let mut c = canvas(4, 4);
        let before = c.hash();
        let tries = [
            call("rect", json!({"x":2,"y":0,"w":3,"h":1,"c":"a"})),
            call("px", json!({"x":0,"y":0,"c":"nope"})),
            call("line", json!({"x0":0,"y0":0,"x1":9,"y1":0,"c":"a"})),
            call("ellipse", json!({"x":3,"y":3,"w":2,"h":2,"c":"a"})),
            call("fill", json!({"x":4,"y":0,"c":"a"})),
        ];
        for attempt in &tries {
            assert!(apply(&mut c, &palette(), attempt).is_err(), "{attempt:?}");
        }
        assert_eq!(c.hash(), before);
    }

    #[test]
    fn a_huge_box_is_a_refusal_not_an_overflow() {
        let mut c = canvas(4, 4);
        let huge = call(
            "rect",
            json!({"x":u32::MAX,"y":0,"w":u32::MAX,"h":1,"c":"a"}),
        );
        assert_eq!(
            apply(&mut c, &palette(), &huge).unwrap_err().reason(),
            "out_of_bounds"
        );
    }

    #[test]
    fn parse_refuses_unknown_tools_unknown_fields_and_bad_values() {
        let reason = |tool: &str, args: Value| parse(tool, &args).unwrap_err().reason();
        assert_eq!(reason("stroke", json!({})), "unknown_tool");
        assert_eq!(reason("px", json!({"x":0,"y":0,"colour":"a"})), "bad_args");
        assert_eq!(reason("px", json!({"x":-1,"y":0,"c":"a"})), "bad_args");
        assert_eq!(
            reason("rect", json!({"x":0,"y":0,"w":0,"h":1,"c":"a"})),
            "bad_args"
        );
        assert_eq!(
            reason("ellipse", json!({"x":0,"y":0,"w":1,"h":0,"c":"a"})),
            "bad_args"
        );
        assert_eq!(reason("flip", json!({"axis":"diagonal"})), "bad_args");
        assert_eq!(reason("rotate", json!({"deg":45})), "bad_args");
    }

    #[test]
    fn a_call_with_no_arguments_names_the_missing_field_instead_of_blaming_null() {
        let refusal = parse("px", &Value::Null).unwrap_err();
        assert_eq!(refusal.reason(), "bad_args");
        assert!(
            refusal.detail().contains("missing field"),
            "{}",
            refusal.detail()
        );
    }

    #[test]
    fn probe_reads_without_changing_anything() {
        let mut c = canvas(2, 2);
        run(&mut c, "px", json!({"x":0,"y":0,"c":"b"}));
        let before = c.hash();
        assert_eq!(
            run(&mut c, "probe", json!({"x":0,"y":0})),
            Outcome::Observed("(0, 0) b luminance 17 hue 0 value 17".into())
        );
        assert_eq!(
            run(&mut c, "probe", json!({"x":1,"y":1})),
            Outcome::Observed("(1, 1) empty".into())
        );
        assert_eq!(c.hash(), before);
        assert!(!call("probe", json!({"x":0,"y":0})).mutates());
    }

    #[test]
    fn probing_a_rectangle_counts_colours_and_averages_the_painted_ones() {
        let mut c = canvas(3, 2);
        run(&mut c, "rect", json!({"x":0,"y":0,"w":2,"h":2,"c":"b"}));
        run(&mut c, "px", json!({"x":0,"y":0,"c":"c"}));
        let seen = run(&mut c, "probe", json!({"x":0,"y":0,"w":3,"h":2}));
        assert_eq!(
            seen,
            Outcome::Observed("(0, 0) 3x2: 3 b, 2 empty, 1 c; mean luminance 21".into())
        );
        let blank = run(&mut c, "probe", json!({"x":2,"y":0,"w":1,"h":2}));
        assert_eq!(
            blank,
            Outcome::Observed("(2, 0) 1x2: 2 empty; no painted pixels".into())
        );
    }

    #[test]
    fn probe_refuses_half_a_rectangle_and_one_that_runs_off_the_canvas() {
        let reason = |args: Value| parse("probe", &args).unwrap_err().reason();
        assert_eq!(reason(json!({"x":0,"y":0,"w":2})), "bad_args");
        assert_eq!(reason(json!({"x":0,"y":0,"w":0,"h":2})), "bad_args");
        let mut c = canvas(3, 3);
        let off = call("probe", json!({"x":2,"y":2,"w":2,"h":2}));
        assert_eq!(
            apply(&mut c, &palette(), &off).unwrap_err().reason(),
            "out_of_bounds"
        );
    }

    // --- stamp ---------------------------------------------------------------------------

    /// A 3x2 source: `a b .` over `. c a`, where `.` is empty.
    fn source() -> Canvas {
        Canvas::from_pixels(3, 2, vec![0, 1, EMPTY, EMPTY, 2, 0]).unwrap()
    }

    fn stamp(c: &mut Canvas, args: Value) -> Result<Outcome, Refusal> {
        let call = parse("stamp", &args).expect("should parse");
        apply_with(c, &palette(), &call, Some(&source()))
    }

    fn at(x: u32, y: u32) -> Value {
        json!({"src":"s","sx":0,"sy":0,"sw":3,"sh":2,"x":x,"y":y})
    }

    #[test]
    fn a_stamp_copies_the_painted_pixels_and_leaves_the_empty_ones_alone() {
        let mut c = canvas(5, 4);
        run(&mut c, "rect", json!({"x":0,"y":0,"w":5,"h":4,"c":"c"}));
        stamp(&mut c, at(1, 1)).unwrap();
        // The source's two empty pixels did not punch holes: the `c` under them survives.
        assert_eq!(show(&c), ["22222", "20122", "22202", "22222"]);
    }

    #[test]
    fn a_stamp_onto_a_blank_canvas_is_just_the_shape() {
        let mut c = canvas(4, 3);
        stamp(&mut c, at(0, 0)).unwrap();
        assert_eq!(show(&c), ["01..", ".20.", "...."]);
    }

    #[test]
    fn a_stamp_can_copy_part_of_the_source() {
        let mut c = canvas(3, 3);
        stamp(
            &mut c,
            json!({"src":"s","sx":1,"sy":0,"sw":2,"sh":2,"x":0,"y":0}),
        )
        .unwrap();
        assert_eq!(show(&c), ["1..", "20.", "..."]);
    }

    #[test]
    fn a_stamp_can_flip_the_copy_either_way() {
        let mut h = canvas(3, 2);
        let mut args = at(0, 0);
        args["flip"] = json!("horizontal");
        stamp(&mut h, args).unwrap();
        assert_eq!(show(&h), [".10", "02."]);

        let mut v = canvas(3, 2);
        let mut args = at(0, 0);
        args["flip"] = json!("vertical");
        stamp(&mut v, args).unwrap();
        assert_eq!(show(&v), [".20", "01."]);
    }

    #[test]
    fn a_stamp_records_what_it_overwrote_so_undo_can_put_it_back() {
        let mut c = canvas(4, 3);
        run(&mut c, "rect", json!({"x":0,"y":0,"w":4,"h":3,"c":"c"}));
        let before = c.hash();
        let Outcome::Mutated { previous } = stamp(&mut c, at(0, 0)).unwrap() else {
            panic!("a stamp mutates");
        };
        assert_eq!(
            previous.len(),
            4,
            "only the four painted source pixels were written"
        );
        c.restore(&previous);
        assert_eq!(c.hash(), before);
    }

    #[test]
    fn a_stamp_that_does_not_fit_is_refused_and_changes_nothing() {
        let mut c = canvas(4, 3);
        let before = c.hash();
        // Off the destination, then a source rectangle that runs off the source.
        assert_eq!(
            stamp(&mut c, at(2, 0)).unwrap_err().reason(),
            "out_of_bounds"
        );
        let wide = json!({"src":"s","sx":1,"sy":0,"sw":3,"sh":2,"x":0,"y":0});
        assert_eq!(stamp(&mut c, wide).unwrap_err().reason(), "out_of_bounds");
        assert_eq!(c.hash(), before);
    }

    #[test]
    fn a_stamp_with_no_source_loaded_is_unsupported_rather_than_a_panic() {
        let mut c = canvas(4, 3);
        let call = parse("stamp", &at(0, 0)).unwrap();
        let refusal = apply_with(&mut c, &palette(), &call, None).unwrap_err();
        assert_eq!(refusal.reason(), "unsupported");
        assert_eq!(call.stamp_source(), Some("s"));
    }

    #[test]
    fn stamp_arguments_are_checked_like_every_other_tools() {
        let reason = |args: Value| parse("stamp", &args).unwrap_err().reason();
        assert_eq!(
            reason(json!({"src":"s","sx":0,"sy":0,"sw":0,"sh":1,"x":0,"y":0})),
            "bad_args"
        );
        assert_eq!(
            reason(json!({"src":"s","sx":0,"sy":0,"sw":1,"sh":1,"x":0,"y":0,"flip":"sideways"})),
            "bad_args"
        );
        assert_eq!(
            reason(json!({"src":"s","sx":0,"sy":0,"sw":1,"sh":1,"x":0,"y":0,"rotate":90})),
            "bad_args"
        );
        assert_eq!(reason(json!({"src":"s"})), "bad_args");
        assert!(parse("stamp", &at(0, 0)).unwrap().mutates());
    }
    #[test]
    fn every_sprite_room_tool_has_a_json_schema() {
        let schemas = schemas();
        let names: Vec<&str> = schemas
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "px", "line", "rect", "ellipse", "fill", "flip", "rotate", "clear", "stamp",
                "probe", "canvas", "look", "palette", "check", "note", "undo", "read", "publish",
                "done"
            ]
        );
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "a tool is described twice");
        for s in &schemas {
            assert!(
                s["description"].as_str().is_some_and(|d| !d.is_empty()),
                "{s}"
            );
            let params = &s["parameters"];
            assert_eq!(params["type"], "object", "{s}");
            let props = params["properties"].as_object().unwrap();
            for required in params["required"].as_array().into_iter().flatten() {
                let name = required.as_str().unwrap();
                assert!(
                    props.contains_key(name),
                    "{name} is required but undescribed"
                );
            }
        }
    }
}
