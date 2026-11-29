//! `victory pipelines`: the title's pipelines as runs with
//! `VICTORY_PIPELINE_BOOK=1` wrote them down, one line each, with what tells
//! one effect from another: the shaders' entry points and hashes (the 16
//! digits `VICTORY_LEAVE_OUT` takes), the render targets' formats, depth,
//! blend, whether it is a pass over the screen, and from the console code
//! what the programs read and write ([`victory_shader::survey`]).
//!
//! It reads the cache folder only and prints to stdout. What it prints
//! names the title's own shaders: keep it out of the repository (asset
//! policy), e.g. in the ignored `out/` folder.
//!
//! `--names <folder>`: a folder of the title's shader containers that the
//! user extracted with their names in the file names (`<name>.dxbc`, as
//! shader tools write them) gives each shader that name as well, when the
//! file's bytes are the very container (its hash is the runtime's; on one
//! PC 19,058 of the 19,143 containers the runtime had seen matched, none
//! with another name). `--map <file>` writes the effects map the runtime
//! reads (`VICTORY_EFFECTS_MAP`, `victory_gpu::pipeline::effects`): per
//! guessed effect, the shaders that name its pipelines. Both stay on the
//! user's PC.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Result;
use victory_hle::known_pipelines::{self as known, Listed, ListedGraphics};
use victory_shader::survey::{self, Traits};

/// What `victory pipelines` was asked.
pub struct Ask {
    pub dir: Option<PathBuf>,
    pub used: bool,
    pub names: Vec<String>,
    pub shaders: Vec<String>,
    pub effects: Vec<String>,
    pub tsv: bool,
    pub summary: bool,
    /// Folders of named containers (`--names`).
    pub names_from: Vec<PathBuf>,
    /// Where to write the effects map (`--map`).
    pub map: Option<PathBuf>,
}

/// A name from a shader tool's file name: `<length byte><name>_Wrapped~<n>.dxbc`
/// with the length byte (the name's length plus one, a byte of the title's
/// archive) and the copy number where they are, without them.
pub fn file_name_to_shader_name(stem: &str) -> String {
    let stem = match stem.rsplit_once('~') {
        Some((head, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => stem,
    };
    let mut chars = stem.chars();
    let stem = match chars.next() {
        Some(first) if first as usize == chars.as_str().len() + 1 => chars.as_str(),
        _ => stem,
    };
    stem.strip_suffix("_Wrapped").unwrap_or(stem).to_owned()
}

/// The names of the containers in `folders` (`--names`) by the 16 digits of
/// their hash, as the runtime keys a shader.
fn named_containers(folders: &[PathBuf]) -> HashMap<String, String> {
    let mut names = HashMap::new();
    for folder in folders {
        for entry in walkdir::WalkDir::new(folder)
            .into_iter()
            .filter_map(Result::ok)
        {
            let path = entry.path();
            if !entry.file_type().is_file()
                || entry.metadata().map_or(0, |m| m.len()) > crate::shader::MAX_FILE
            {
                continue;
            }
            let (Some(stem), Ok(data)) = (
                path.file_stem().and_then(|s| s.to_str()),
                std::fs::read(path),
            ) else {
                continue;
            };
            let name = file_name_to_shader_name(stem);
            for source in crate::shader::sources(&data) {
                if let Some(bytes) = source.bytes() {
                    let hash = blake3::hash(&bytes).to_hex()[..16].to_owned();
                    names.entry(hash).or_insert_with(|| name.clone());
                }
            }
        }
    }
    names
}

/// The shader that names a pipeline's pass: its compute or pixel shader,
/// else its last (a depth-only draw's mesh or vertex shader). Shared
/// shaders (one vertex shader of every pass over the screen) never name one.
fn naming(p: &Listed) -> Option<usize> {
    p.shaders
        .iter()
        .rposition(|s| matches!(s.stage, "compute" | "pixel"))
        .or(p.shaders.len().checked_sub(1))
}

/// The effects map (`VICTORY_EFFECTS_MAP`): one line per guessed effect and
/// naming shader, tab-separated: effect, hash, stage, drawn (1 if a pipeline
/// of it was drawn with in earlier runs), entry point, name from `--names`.
fn write_map(
    file: &Path,
    rows: &[(&Listed, Vec<String>, &'static str)],
    used: &HashSet<String>,
    named: &HashMap<String, String>,
) -> Result<usize> {
    let mut lines: BTreeMap<(&str, &str), (&str, bool, &str)> = BTreeMap::new();
    for (p, entries, fx) in rows {
        let Some(at) = naming(p).filter(|_| *fx != "other") else {
            continue;
        };
        let s = &p.shaders[at];
        let line =
            lines
                .entry((fx, s.hash.as_str()))
                .or_insert((s.stage, false, entries[at].as_str()));
        line.1 |= used.contains(&p.key);
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(file)?);
    writeln!(
        out,
        "# victory effects map 1: effect, shader hash, stage, drawn, entry point, name"
    )?;
    writeln!(
        out,
        "# Written by `victory pipelines --map` from this PC's pipeline book; it names the title's shaders: never share it."
    )?;
    for ((fx, hash), (stage, drawn, entry)) in &lines {
        let name = named.get(*hash).map_or("-", String::as_str);
        writeln!(
            out,
            "{fx}\t{hash}\t{stage}\t{}\t{}\t{name}",
            u8::from(*drawn),
            base_name(entry)
        )?;
    }
    out.flush()?;
    Ok(lines.len())
}

/// Effects by words in an entry point's name (lower case), first match
/// wins. A guess for sorting, not a finding: docs/effects-candidates.md says
/// which pipelines were looked at.
const EFFECTS: &[(&str, &[&str])] = &[
    ("heat-haze", &["heathaze"]),
    ("motion-blur", &["motionblur"]),
    ("depth-of-field", &["dof", "bokeh", "autofocus", "andcoc"]),
    ("bloom", &["bloom", "brightpass", "glare"]),
    ("lens", &["lensdistortion", "flare", "lensparam"]),
    (
        "ambient-occlusion",
        &["bentcone", "ssao", "ambientocclusion", "gtao"],
    ),
    ("reflections", &["_ssr", "mirror", "puddle"]),
    ("shadows", &["shadow", "cascade"]),
    ("clouds", &["cloud"]),
    (
        "volumetrics",
        &[
            "volumetric",
            "inscatter",
            "scattering",
            "fog",
            "aerialperspective",
            "lightshaft",
            "godray",
        ],
    ),
    ("particles", &["ptfx", "particle", "vfx"]),
    ("foliage", &["grass", "foliage", "vegetation", "tree_"]),
    ("trails", &["trailmap"]),
    (
        "indirect-light",
        &[
            "irradiance",
            "screenprobe",
            "ambientmap",
            "ambientcube",
            "lightmixer",
        ],
    ),
    ("ray-tracing", &["raytrac", "bvh", "traceray"]),
    ("water", &["water", "ocean"]),
    ("sky", &["sky", "atmosphere"]),
    ("temporal-aa", &["taa", "temporalresolve"]),
    (
        "grading",
        &[
            "lut3d",
            "bakelut",
            "bakeaces",
            "tonemap",
            "composite",
            "luminance",
        ],
    ),
];

/// Effect files (the first part of a name `--names` gives) whose programs
/// belong to an effect whatever their entry points say: the water's own light
/// in its volume is named like the air's (`TransmissionVolumetrics`). Only
/// these: an effect file's name is too broad for the rest (the lighting's
/// main pass sits in the scattering one).
const EFFECT_FILES: &[(&str, &str)] = &[("water_shading_", "water")];

/// [`effect`] of the entry points, unless a name from `--names` puts the
/// pipeline in an effect file of [`EFFECT_FILES`].
pub fn effect_of(entries: &[String], file_names: &[String]) -> &'static str {
    file_names
        .iter()
        .find_map(|n| {
            EFFECT_FILES
                .iter()
                .find(|(f, _)| n.trim_start_matches('_').starts_with(f))
                .map(|(_, e)| *e)
        })
        .unwrap_or_else(|| effect(entries.iter().map(String::as_str)))
}

/// The effect a pipeline's entry points suggest, or `other`.
pub fn effect<'a>(entries: impl IntoIterator<Item = &'a str>) -> &'static str {
    let names: Vec<String> = entries.into_iter().map(str::to_ascii_lowercase).collect();
    EFFECTS
        .iter()
        .find(|(_, words)| names.iter().any(|n| words.iter().any(|w| n.contains(w))))
        .map_or("other", |(e, _)| e)
}

/// An entry point without the `_<8 digits>_Wrapped` the console's compiler
/// adds: the same program in different builds of its effect file.
pub fn base_name(entry: &str) -> &str {
    let e = entry.strip_suffix("_Wrapped").unwrap_or(entry);
    match e.rsplit_once('_') {
        Some((head, tail)) if tail.len() == 8 && tail.bytes().all(|b| b.is_ascii_hexdigit()) => {
            head
        }
        _ => e,
    }
}

pub fn run(ask: Ask) -> Result<()> {
    let dir = match ask.dir {
        Some(d) => d,
        None => victory_core::Config::load()?
            .cache_subdir("shaders")?
            .with_file_name("pipelines"),
    };
    let all = known::list(&dir);
    anyhow::ensure!(
        !all.is_empty(),
        "no pipelines written down in {} (runs with VICTORY_PIPELINE_BOOK=1 write them)",
        dir.display()
    );
    let used: HashSet<String> = std::fs::read_to_string(dir.join("early-pipelines.txt"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(str::to_owned))
        .collect();
    let made_ms: HashMap<String, String> = std::fs::read_to_string(dir.join("slow-pipelines.txt"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            Some((w.next()?.to_owned(), w.next()?.to_owned()))
        })
        .collect();
    let shaders_asked: Vec<String> = ask
        .shaders
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let picked: Vec<&Listed> = all
        .iter()
        .filter(|p| !ask.used || used.contains(&p.key))
        .filter(|p| {
            shaders_asked.is_empty() || p.shaders.iter().any(|s| shaders_asked.contains(&s.hash))
        })
        .collect();
    // The containers of the pipelines left: their names and traits.
    let wanted: HashSet<[u8; 32]> = picked
        .iter()
        .flat_map(|p| p.shaders.iter().map(|s| s.full))
        .collect();
    let mut traits: HashMap<[u8; 32], Traits> = HashMap::new();
    known::containers(&dir, &wanted, |hash, bytes| {
        traits.insert(*hash, survey::traits(bytes));
    });
    let named = named_containers(&ask.names_from);
    if !ask.names_from.is_empty() {
        let asked: HashSet<&str> = picked
            .iter()
            .flat_map(|p| &p.shaders)
            .map(|s| s.hash.as_str())
            .collect();
        let found = asked.iter().filter(|h| named.contains_key(**h)).count();
        eprintln!(
            "{} named containers; {found} of the {} shaders asked about are among them",
            named.len(),
            asked.len()
        );
    }
    let names_asked: Vec<String> = ask.names.iter().map(|n| n.to_ascii_lowercase()).collect();
    let entry = |s: &known::ListedShader| {
        traits
            .get(&s.full)
            .and_then(|t| t.entry.clone())
            .unwrap_or_else(|| "?".into())
    };
    let mut rows = Vec::new();
    for p in picked {
        let entries: Vec<String> = p.shaders.iter().map(entry).collect();
        let file_names: Vec<String> = p
            .shaders
            .iter()
            .filter_map(|s| named.get(&s.hash).cloned())
            .collect();
        let fx = effect_of(&entries, &file_names);
        let mut searched = entries.clone();
        searched.extend(file_names);
        if !names_asked.is_empty()
            && !searched.iter().any(|e| {
                names_asked
                    .iter()
                    .any(|n| e.to_ascii_lowercase().contains(n))
            })
        {
            continue;
        }
        if !ask.effects.is_empty() && !ask.effects.iter().any(|e| e == fx) {
            continue;
        }
        rows.push((p, entries, fx));
    }
    if let Some(file) = &ask.map {
        let n = write_map(file, &rows, &used, &named)?;
        eprintln!(
            "{n} shaders of {} pipelines written to the effects map {}",
            rows.len(),
            file.display()
        );
        return Ok(());
    }
    if ask.summary {
        return summary(&rows, &used, &traits);
    }
    if ask.tsv {
        println!(
            "key\tused\tmade_ms\teffect\tkind\tshaders\ttargets\tdepth\tblend\ttopology\tinputs\tscreen_pass\ttraits"
        );
    }
    for (p, entries, fx) in &rows {
        let shaders: Vec<String> = p
            .shaders
            .iter()
            .zip(entries)
            .map(|(s, e)| match named.get(&s.hash) {
                Some(n) if n.as_str() != e.strip_suffix("_Wrapped").unwrap_or(e) => {
                    format!("{}:{}:{}({n})", s.stage, s.hash, base_name(e))
                }
                _ => format!("{}:{}:{}", s.stage, s.hash, base_name(e)),
            })
            .collect();
        let kind = kind(p);
        let used = if used.contains(&p.key) { "used" } else { "-" };
        let ms = made_ms.get(&p.key).map_or("-", String::as_str);
        let tr: Vec<String> = p
            .shaders
            .iter()
            .filter_map(|s| traits.get(&s.full).map(|t| (s.stage, t)))
            .map(|(stage, t)| describe_traits(stage, t))
            .collect();
        let g = p.graphics.as_ref();
        let cols = [
            p.key.clone(),
            used.into(),
            ms.into(),
            (*fx).into(),
            kind.into(),
            shaders.join(" "),
            g.map_or("-".into(), targets),
            g.map_or("-".into(), depth),
            g.map_or("-".into(), blend),
            g.map_or("-".into(), |g| topology(g.topology).into()),
            g.map_or("-".into(), |g| g.inputs.len().to_string()),
            g.map_or("-".into(), |g| {
                if g.screen_pass {
                    "screen".into()
                } else {
                    "-".into()
                }
            }),
            tr.join(" "),
        ];
        if ask.tsv {
            println!("{}", cols.join("\t"));
        } else {
            println!(
                "{} {:4} {:>5} {:18} {:8} {}\n    targets {} depth {} blend {} {} inputs {} {}\n    {}",
                cols[0],
                cols[1],
                cols[2],
                cols[3],
                cols[4],
                cols[5],
                cols[6],
                cols[7],
                cols[8],
                cols[9],
                cols[10],
                cols[11],
                cols[12]
            );
        }
    }
    eprintln!(
        "{} of {} pipelines ({} drawn with in earlier runs) in {}",
        rows.len(),
        all.len(),
        used.len(),
        dir.display()
    );
    Ok(())
}

/// Per effect: pipelines and those drawn with, then each program (entry
/// point without its build suffix) with its hashes, drawn ones first.
fn summary(
    rows: &[(&Listed, Vec<String>, &'static str)],
    used: &HashSet<String>,
    traits: &HashMap<[u8; 32], Traits>,
) -> Result<()> {
    struct Program {
        pipelines: usize,
        used: usize,
        hashes: BTreeMap<String, bool>,
        tags: Vec<&'static str>,
    }
    let mut by: BTreeMap<&str, (usize, usize, BTreeMap<String, Program>)> = BTreeMap::new();
    for (p, entries, fx) in rows {
        let drawn = used.contains(&p.key);
        let e = by.entry(fx).or_insert((0, 0, BTreeMap::new()));
        e.0 += 1;
        e.1 += usize::from(drawn);
        // The program that names the pass: the compute or pixel shader.
        let Some(at) = naming(p) else { continue };
        let (s, name) = (&p.shaders[at], &entries[at]);
        let prog =
            e.2.entry(format!("{} {}", s.stage, base_name(name)))
                .or_insert(Program {
                    pipelines: 0,
                    used: 0,
                    hashes: BTreeMap::new(),
                    tags: traits.get(&s.full).map(Traits::tags).unwrap_or_default(),
                });
        prog.pipelines += 1;
        prog.used += usize::from(drawn);
        *prog.hashes.entry(s.hash.clone()).or_default() |= drawn;
    }
    for (fx, (n, drawn, programs)) in &by {
        println!("== {fx}: {n} pipelines, {drawn} drawn with");
        let mut list: Vec<_> = programs.iter().collect();
        list.sort_by_key(|(name, p)| (std::cmp::Reverse(p.used), (*name).clone()));
        for (name, p) in list {
            let hashes: Vec<String> = p
                .hashes
                .iter()
                .map(|(h, d)| if *d { format!("{h}*") } else { h.clone() })
                .collect();
            println!(
                "  {name} [{}] {}/{} drawn: {}",
                p.tags.join(" "),
                p.used,
                p.pipelines,
                hashes.join(",")
            );
        }
    }
    Ok(())
}

fn kind(p: &Listed) -> &'static str {
    match &p.graphics {
        None => "compute",
        Some(_) if p.shaders.iter().any(|s| s.stage == "mesh") => "mesh",
        Some(_) => "graphics",
    }
}

fn describe_traits(stage: &str, t: &Traits) -> String {
    let mut s = format!("{}[", &stage[..2]);
    if let Some([x, y, z]) = t.threads {
        s += &format!("group {x}x{y}x{z} ");
    }
    s += &format!("sample {} load {} ", t.samples, t.image_loads);
    if t.image_writes + t.buffer_writes > 0 {
        s += &format!("write {}+{} ", t.image_writes, t.buffer_writes);
    }
    if t.mrt != 0 {
        s += &format!("mrt {:#04b} ", t.mrt);
    }
    s += &t.tags().join(" ");
    s.trim_end().to_owned() + "]"
}

fn targets(g: &ListedGraphics) -> String {
    if g.targets.is_empty() {
        return "none".into();
    }
    g.targets
        .iter()
        .map(|&f| format_name(f))
        .collect::<Vec<_>>()
        .join(",")
}

fn depth(g: &ListedGraphics) -> String {
    if g.depth_format == 0 {
        return "none".into();
    }
    let test = if g.depth_test {
        format!("test({})", g.depth_func)
    } else {
        "no-test".into()
    };
    let write = if g.depth_write { " write" } else { "" };
    let stencil = if g.stencil { " stencil" } else { "" };
    let bias = if g.depth_bias != 0 {
        format!(" bias {}", g.depth_bias)
    } else {
        String::new()
    };
    format!(
        "{} {test}{write}{stencil}{bias}",
        format_name(g.depth_format)
    )
}

fn blend(g: &ListedGraphics) -> String {
    let one = |b: &Option<(u32, u32, u32)>| match *b {
        None => "off".to_owned(),
        Some((2, 2, 1)) => "add".into(),
        Some((5, 6, 1)) => "alpha".into(),
        Some((2, 6, 1)) => "premul".into(),
        Some((9, 1, 1)) | Some((1, 3, 1)) => "mul".into(),
        Some((s, d, o)) => format!("{s}/{d}/{o}"),
    };
    let all: Vec<String> = g.blend.iter().map(one).collect();
    if all.iter().all(|b| b == &all[0]) {
        all[0].clone()
    } else {
        all.join(",")
    }
}

fn topology(t: u32) -> &'static str {
    match t {
        1 => "points",
        2 => "lines",
        3 => "triangles",
        4 => "patches",
        _ => "?",
    }
}

/// DXGI's names for the formats render and depth targets have.
pub fn format_name(f: u32) -> String {
    let name = match f {
        0 => "none",
        2 => "rgba32f",
        3 => "rgba32u",
        10 => "rgba16f",
        11 => "rgba16",
        12 => "rgba16u",
        16 => "rg32f",
        17 => "rg32u",
        20 => "d32s8",
        24 => "rgb10a2",
        25 => "rgb10a2u",
        26 => "r11g11b10f",
        28 => "rgba8",
        29 => "rgba8srgb",
        30 => "rgba8u",
        31 => "rgba8s",
        34 => "rg16f",
        35 => "rg16",
        36 => "rg16u",
        37 => "rg16s",
        40 => "d32",
        41 => "r32f",
        42 => "r32u",
        43 => "r32i",
        45 => "d24s8",
        49 => "rg8",
        50 => "rg8u",
        54 => "r16f",
        55 => "d16",
        56 => "r16",
        57 => "r16u",
        58 => "r16s",
        61 => "r8",
        62 => "r8u",
        63 => "r8s",
        87 => "bgra8",
        _ => return format!("fmt{f}"),
    };
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_are_guessed_from_entry_points() {
        assert_eq!(
            effect(["CS_ApplyDiffusionInScattering_HeatHaze_0_Wrapped"]),
            "heat-haze"
        );
        assert_eq!(
            effect(["MS_VS_CascadeShadows_draw_1", "PS_CascadeShadows_texture_1"]),
            "shadows"
        );
        assert_eq!(effect(["CS_TransmissionVolumetrics_Tiled"]), "volumetrics");
        assert_eq!(effect(["PS_DownsampleColorAndCoC"]), "depth-of-field");
        assert_eq!(effect(["PS_UpSampleBloomFilterBlend"]), "bloom");
        assert_eq!(effect(["CS_Grass_BatchCull"]), "foliage");
        assert_eq!(effect(["ptfx_PS"]), "particles");
        assert_eq!(effect(["CS_Something"]), "other");
        assert_eq!(effect([]), "other");
        let water = ["CS_TransmissionVolumetrics_Tiled_ff333313_Wrapped".to_owned()];
        assert_eq!(effect_of(&water, &[]), "volumetrics");
        assert_eq!(
            effect_of(
                &water,
                &["water_shading_CS_TransmissionVolumetrics_Tiled_ff333313".into()]
            ),
            "water"
        );
        assert_eq!(effect_of(&water, &["_water_shading_CS_X".into()]), "water");
        assert_eq!(
            effect_of(&["CS_Y".into()], &["scattering_system_CS_Y".into()]),
            "other"
        );
    }

    #[test]
    fn shader_tools_file_names_give_the_name() {
        // '%' is 37: the name's 36 characters and one.
        assert_eq!(
            file_name_to_shader_name("%PS_ExampleBlurLowRe_6191104a_Wrapped"),
            "PS_ExampleBlurLowRe_6191104a"
        );
        assert_eq!(
            file_name_to_shader_name("'MS_VS_ExampleTransfrm_eb34a03f_Wrapped~87"),
            "MS_VS_ExampleTransfrm_eb34a03f"
        );
        // A first letter that is not the length stays.
        assert_eq!(
            file_name_to_shader_name("PS_Plain_b2bb4607_Wrapped"),
            "PS_Plain_b2bb4607"
        );
        assert_eq!(file_name_to_shader_name("x~"), "x~");
        assert_eq!(file_name_to_shader_name(""), "");
    }

    #[test]
    fn the_pass_is_named_by_its_compute_or_pixel_shader() {
        let shader = |stage| known::ListedShader {
            stage,
            hash: stage.into(),
            full: [0; 32],
        };
        let of = |stages: &[&'static str]| Listed {
            key: String::new(),
            shaders: stages.iter().map(|s| shader(*s)).collect(),
            graphics: None,
        };
        assert_eq!(naming(&of(&["vertex", "pixel"])), Some(1));
        assert_eq!(naming(&of(&["mesh"])), Some(0));
        assert_eq!(naming(&of(&["compute"])), Some(0));
        assert_eq!(naming(&of(&["pixel", "mesh"])), Some(0));
        assert_eq!(naming(&of(&[])), None);
    }

    #[test]
    fn build_suffixes_are_taken_off() {
        assert_eq!(base_name("PS_HeatHaze_c909c675_Wrapped"), "PS_HeatHaze");
        assert_eq!(base_name("CS_Grass_BatchCull"), "CS_Grass_BatchCull");
        assert_eq!(base_name("CS_Mip_Level2_Wrapped"), "CS_Mip_Level2");
        assert_eq!(base_name("?"), "?");
    }

    #[test]
    fn formats_and_blends_read_plainly() {
        assert_eq!(format_name(26), "r11g11b10f");
        assert_eq!(format_name(999), "fmt999");
        let g = ListedGraphics {
            blend: vec![Some((2, 2, 1)), Some((2, 2, 1))],
            ..Default::default()
        };
        assert_eq!(blend(&g), "add");
        let g = ListedGraphics {
            blend: vec![None, Some((5, 6, 1))],
            ..Default::default()
        };
        assert_eq!(blend(&g), "off,alpha");
        assert_eq!(depth(&ListedGraphics::default()), "none");
        let g = ListedGraphics {
            depth_format: 40,
            depth_test: true,
            depth_func: 4,
            ..Default::default()
        };
        assert_eq!(depth(&g), "d32 test(4)");
    }
}
