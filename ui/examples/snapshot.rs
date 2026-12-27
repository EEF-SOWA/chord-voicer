//! Renders the editor to a PNG on the CPU, so screenshots need no window, GPU or display server.
//! cargo run -p chord_voicer_ui --example snapshot -- docs/chord-voicer-ui.png [width height scale [app|plugin|popup]]
use std::{collections::HashMap, fs::File, io::BufWriter};

use chord_voicer_core::{PPQ, Project};
use chord_voicer_ui::Editor;
use egui::{
    Color32, Event, ImageData, Mesh, Modifiers, PointerButton, Pos2, RawInput, Rect, TextureId,
    epaint::Primitive, pos2, vec2,
};

struct Texture {
    size: [usize; 2],
    pixels: Vec<Color32>,
}

impl Texture {
    fn sample(&self, uv: Pos2) -> [f32; 4] {
        let [w, h] = self.size;
        let (x, y) = (uv.x * w as f32 - 0.5, uv.y * h as f32 - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let at = |dx: f32, dy: f32| {
            let px = (x.floor() + dx).clamp(0.0, w as f32 - 1.0) as usize;
            let py = (y.floor() + dy).clamp(0.0, h as f32 - 1.0) as usize;
            self.pixels[py * w + px].to_array().map(f32::from)
        };
        let (a, b, c, d) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), at(1.0, 1.0));
        std::array::from_fn(|i| {
            (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy
        })
    }
}

struct Canvas {
    w: usize,
    h: usize,
    rgb: Vec<[f32; 3]>,
}

impl Canvas {
    /// Premultiplied-alpha blend of every triangle in the mesh, clipped to clip (in points).
    fn mesh(&mut self, mesh: &Mesh, tex: &Texture, clip: Rect, scale: f32) {
        let clip = Rect::from_min_max(
            (clip.min.to_vec2() * scale).round().to_pos2(),
            (clip.max.to_vec2() * scale).round().to_pos2(),
        )
        .intersect(Rect::from_min_size(
            Pos2::ZERO,
            vec2(self.w as f32, self.h as f32),
        ));
        for t in mesh.indices.as_chunks::<3>().0 {
            let mut v = t.map(|i| mesh.vertices[i as usize]);
            let mut p = v.map(|v| v.pos * scale);
            let edge =
                |a: Pos2, b: Pos2, c: Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            let mut area = edge(p[0], p[1], p[2]);
            if area < 0.0 {
                v.swap(1, 2);
                p.swap(1, 2);
                area = -area;
            }
            let bounds = Rect::from_points(&p).intersect(clip);
            if area == 0.0 || !bounds.is_positive() {
                continue;
            }
            // Top-left rule: a pixel center on an edge shared by two triangles is drawn once.
            let owns = |a: Pos2, b: Pos2| (a.y == b.y && b.x > a.x) || b.y < a.y;
            let own = [owns(p[1], p[2]), owns(p[2], p[0]), owns(p[0], p[1])];
            for y in bounds.min.y as usize..bounds.max.y.ceil() as usize {
                for x in bounds.min.x as usize..bounds.max.x.ceil() as usize {
                    let c = pos2(x as f32 + 0.5, y as f32 + 0.5);
                    let e = [
                        edge(p[1], p[2], c),
                        edge(p[2], p[0], c),
                        edge(p[0], p[1], c),
                    ];
                    if !clip.contains(c) || (0..3).any(|i| e[i] < 0.0 || (e[i] == 0.0 && !own[i])) {
                        continue;
                    }
                    let k = e.map(|e| e / area);
                    let uv = v[0].uv.to_vec2() * k[0]
                        + v[1].uv.to_vec2() * k[1]
                        + v[2].uv.to_vec2() * k[2];
                    let texel = tex.sample(uv.to_pos2());
                    let src: [f32; 4] = std::array::from_fn(|i| {
                        let vertex: f32 = (0..3).map(|j| v[j].color[i] as f32 * k[j]).sum();
                        vertex * texel[i] / 255.0
                    });
                    let dst = &mut self.rgb[y * self.w + x];
                    for i in 0..3 {
                        dst[i] = src[i] + dst[i] * (1.0 - src[3] / 255.0);
                    }
                }
            }
        }
    }
}

fn demo(mode: &str) -> Editor {
    let mut project = Project::new();
    project.tempo = 96.0;
    project.set_chart_text(
        "Dm9 | G7(b9) | Cmaj9/E | A7(b13) | Dm11 G13 | Cmaj9 | Fmaj7(#11) | E7(#9)",
    );
    project.revoice_all();
    let mut editor = Editor::new(project);
    if mode == "app" {
        editor.song_import = true;
        editor.sounds = Some(vec!["Built-in".into()]);
    }
    editor.playing = true;
    editor.playhead = Some(PPQ * 5);
    editor
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.first().map_or("docs/chord-voicer-ui.png", |s| s);
    let num = |i: usize, default: f32| args.get(i).map_or(default, |s| s.parse().expect("number"));
    let (w, h, scale) = (num(1, 1280.0), num(2, 820.0), num(3, 1.0));
    let mode = args.get(4).map_or("app", String::as_str);

    let mut editor = demo(mode);
    let ctx = egui::Context::default();
    let mut textures: HashMap<TextureId, Texture> = HashMap::new();
    let mut frame = Vec::new();
    // Several frames, so sizes measured in one frame and popup fades have settled.
    for i in 0..20 {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h))),
            time: Some(i as f64 * 0.1),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .expect("root viewport")
            .native_pixels_per_point = Some(scale);
        if mode == "popup" {
            // Inside the first chord cell at both 1200x760 and 800x500.
            let pos = pos2(150.0, 200.0);
            input.events.push(Event::PointerMoved(pos));
            if i == 3 || i == 4 {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: i == 3,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        let mut out = ctx.run_ui(input, |ui| {
            editor.show(ui);
        });
        for (id, delta) in std::mem::take(&mut out.textures_delta.set)
            .into_iter()
            .flat_map(|(id, deltas)| deltas.into_iter().map(move |d| (id, d)))
        {
            let ImageData::Color(image) = delta.image;
            let [iw, ih] = image.size;
            match delta.pos {
                None => {
                    let pixels = image.pixels.clone();
                    textures.insert(
                        id,
                        Texture {
                            size: image.size,
                            pixels,
                        },
                    );
                }
                Some([x, y]) => {
                    let tex = textures.get_mut(&id).expect("texture exists");
                    for row in 0..ih {
                        let at = (y + row) * tex.size[0] + x;
                        tex.pixels[at..at + iw]
                            .copy_from_slice(&image.pixels[row * iw..(row + 1) * iw]);
                    }
                }
            }
        }
        frame = ctx.tessellate(out.shapes, scale);
    }

    let (pw, ph) = ((w * scale) as usize, (h * scale) as usize);
    let mut canvas = Canvas {
        w: pw,
        h: ph,
        rgb: vec![[0.0; 3]; pw * ph],
    };
    for p in &frame {
        if let Primitive::Mesh(mesh) = &p.primitive {
            canvas.mesh(mesh, &textures[&mesh.texture_id], p.clip_rect, scale);
        }
    }
    let bytes: Vec<u8> = canvas
        .rgb
        .iter()
        .flatten()
        .map(|c| c.round().clamp(0.0, 255.0) as u8)
        .collect();
    let mut png = png::Encoder::new(
        BufWriter::new(File::create(path).expect("create png")),
        pw as u32,
        ph as u32,
    );
    png.set_color(png::ColorType::Rgb);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()
        .and_then(|mut w| w.write_image_data(&bytes))
        .expect("write png");
    println!("{path}: {pw}x{ph}");
}
