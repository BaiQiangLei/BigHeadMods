use larp_overlay::settings::{Control, Info, Row, Setting, SettingsView, Status, Tag};
use larp_overlay::{KeyHint, Limiter, Pool, Theme, Vram};

fn main() {
    let view = SettingsView {
        version: "1.1.2-beta.2".into(),
        tabs: ["Graphics", "Display", "Controls", "Key bindings", "Controller", "DualSense", "Advanced"]
            .iter().map(|s| s.to_string()).collect(),
        tab: 0,
        limiter: Some(Limiter {
            headline: "GPU is the limit".into(),
            figure: Some("97% busy".into()),
            tip: Some("Turn on frame generation or lower the upscaling mode".into()),
            urgent: false,
        }),
        fps: Some(98.0),
        vram: Some(Vram {
            used: 15_500_000_000,
            target: None,
            budget: 17_179_869_184,
            pools: vec![
                Pool { name: "Textures".into(), bytes: 5_000_000_000 },
                Pool { name: "Ray Reconstruction".into(), bytes: 3_000_000_000 },
                Pool { name: "Frame generation".into(), bytes: 2_000_000_000 },
            ],
        }),
        rows: vec![
            Row::Heading { title: "Image quality".into(), note: Some("Rebuilds a sharp image from fewer pixels.".into()), major: true },
            Row::Setting(Setting { label: "Upscaling mode".into(), control: Control::Stepper { value: "Quality".into(), index: 2, count: 5 }, tag: None, changed: true }),
            Row::Setting(Setting { label: "Ray Reconstruction".into(), control: Control::Switch(true), tag: Some(Tag { text: "Next start".into(), warn: false }), changed: true }),
            Row::Setting(Setting { label: "Sharpening".into(), control: Control::Slider { value: "0.65".into(), fraction: 0.65 }, tag: None, changed: false }),
            Row::Heading { title: "Performance".into(), note: None, major: false },
            Row::Setting(Setting { label: "Frame generation".into(), control: Control::Stepper { value: "Auto".into(), index: 0, count: 3 }, tag: None, changed: false }),
            Row::Setting(Setting { label: "Frame rate limit".into(), control: Control::Slider { value: "144".into(), fraction: 0.5 }, tag: None, changed: false }),
            Row::Setting(Setting { label: "Settings menu key".into(), control: Control::Key { text: "F10".into(), listening: false }, tag: None, changed: false }),
            Row::Setting(Setting { label: "Reset to default".into(), control: Control::Button("Reset".into()), tag: None, changed: false }),
        ],
        selected: 2,
        scroll: 0.0,
        info: Info {
            title: "Ray Reconstruction".into(),
            notice: Some("Frame generation is not running.".into()),
            about: "Uses DLSS to clean up noise in ray-traced reflections and shadows. Uses more VRAM.".into(),
            facts: vec![("Applies".into(), "Now".into()), ("Default".into(), "Off".into())],
            reset: true,
        },
        status: Some(Status { text: "Frame generation is not running.".into(), problem: true }),
        hints: vec![
            KeyHint { keys: vec!["↑".into(), "↓".into()], action: "Move".into() },
            KeyHint { keys: vec!["←".into(), "→".into()], action: "Change".into() },
            KeyHint { keys: vec!["Tab".into()], action: "Next tab".into() },
            KeyHint { keys: vec!["F10".into()], action: "Hide".into() },
        ],
        hover: None,
    };
    let pic = view.draw(&Theme::EMBER, 2.0);
    let w = pic.width;
    let h = pic.height;
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    for i in 0..(w * h) as usize {
        let a = pic.alpha[i] as u32;
        for c in 0..3 {
            let fg = pic.pixels[i][c] as u32;
            let bg: u32 = [30, 18, 40][c];
            let v = fg + bg * (255 - a) / 255;
            out.push(v.min(255) as u8);
        }
    }
    std::fs::write(r"C:\work\preview_f10_zh.ppm", out).unwrap();
    println!("wrote preview {}x{}", w, h);
}
