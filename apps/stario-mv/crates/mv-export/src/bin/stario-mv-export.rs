//! 画面なしで書き出す（γ0.1 の段階④）。
//!
//! 使い方：`stario-mv-export <動画のフォルダ> --out <出力.mp4> [--fonts <フォントのフォルダ>] [--ffmpeg <ffmpeg.exe>] [--composition <id>] [--encoder <名前>] [--loudness <LUFS>] [--true-peak <dBTP>] [--no-loudness]`
//! 全体の音の大きさは既定で -14 LUFS・尖りは -1 dBTP までにそろえる（`--loudness`・`--true-peak` で変える・`--no-loudness` で切る＝MV-0022 決定4）。
//! フォントは `--fonts` か環境変数 `STARIO_MV_FONTS`。終わりのコード：0＝できた／1＝動画や環境の問題／2＝使い方の誤り。

use mv_export::{export, locate_ffmpeg, ExportOptions, DEFAULT_LOUDNESS};
use mv_render::text::Fonts;
use mv_render::{Gpu, Renderer};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn usage() -> ! {
    eprintln!("使い方：stario-mv-export <動画のフォルダ> --out <出力.mp4> [--fonts <フォントのフォルダ>] [--ffmpeg <ffmpeg.exe>] [--composition <id>] [--encoder <名前>] [--loudness <LUFS>] [--true-peak <dBTP>] [--no-loudness]");
    std::process::exit(2)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut dir: Option<PathBuf> = None;
    let (mut out, mut fonts, mut ffmpeg, mut comp, mut encoder) = (
        None,
        std::env::var_os("STARIO_MV_FONTS").map(PathBuf::from),
        None,
        None,
        None,
    );
    let mut loudness = Some(DEFAULT_LOUDNESS);
    let num =
        |v: Option<String>| -> f64 { v.and_then(|s| s.parse().ok()).unwrap_or_else(|| usage()) };
    while let Some(a) = args.next() {
        match a.as_str() {
            "--loudness" => loudness.get_or_insert(DEFAULT_LOUDNESS).target_lufs = num(args.next()),
            "--true-peak" => {
                loudness.get_or_insert(DEFAULT_LOUDNESS).true_peak_db = num(args.next())
            }
            "--no-loudness" => loudness = None,
            "--out" => out = args.next().map(PathBuf::from),
            "--fonts" => fonts = args.next().map(PathBuf::from),
            "--ffmpeg" => ffmpeg = args.next().map(PathBuf::from),
            "--composition" => comp = args.next(),
            "--encoder" => encoder = args.next(),
            s if s.starts_with("--") => usage(),
            _ if dir.is_none() => dir = Some(PathBuf::from(a)),
            _ => usage(),
        }
    }
    let (Some(dir), Some(out)) = (dir, out) else {
        usage()
    };
    let Some(fonts) = fonts else {
        eprintln!("フォントの場所がわかりません。--fonts でフォルダを指定するか、環境変数 STARIO_MV_FONTS を設定してください。");
        std::process::exit(2)
    };
    if let Err(e) = run(dir, out, fonts, ffmpeg, comp, encoder, loudness) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run(
    dir: PathBuf,
    out: PathBuf,
    fonts: PathBuf,
    ffmpeg: Option<PathBuf>,
    comp: Option<String>,
    encoder: Option<String>,
    loudness: Option<mv_export::LoudnessTarget>,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = mv_core::io::load_project(&dir)?;
    let ffmpeg = locate_ffmpeg(ffmpeg.as_deref(), &[])?;
    let gpu = Gpu::new()?;
    eprintln!("GPU：{}", gpu.adapter_name);
    let mut renderer = Renderer::new(gpu, Fonts::load(&[&fonts])?);
    let opts = ExportOptions {
        ffmpeg,
        out,
        composition_id: comp,
        encoder,
        loudness,
    };
    let cancel = AtomicBool::new(false);
    let mut last = 0;
    let report = export(
        &mut renderer,
        &loaded.project,
        &dir,
        &opts,
        |done, total| {
            let pct = done * 100 / total.max(1);
            if pct >= last + 10 || done == total {
                last = pct;
                eprintln!("{pct}%（{done}／{total} コマ）");
            }
        },
        &cancel,
    )?;
    println!("{}", report.out.display());
    eprintln!(
        "書き出しました：{} コマ・{}・音 {} 本",
        report.frames, report.encoder, report.audio_layers
    );
    if let Some(l) = report.loudness {
        match l.gain_db {
            Some(g) => eprintln!(
                "音の大きさ：{:.1} LUFS → {g:+.1} dB{}",
                l.measured.integrated_lufs,
                if l.limited {
                    "・尖りを抑えた"
                } else {
                    ""
                }
            ),
            None => eprintln!("音の大きさ：ほぼ無音なので上げ下げしていません"),
        }
    }
    Ok(())
}
