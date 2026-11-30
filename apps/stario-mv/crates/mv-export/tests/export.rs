//! 画面なしの書き出しを**本物の FFmpeg** に通して確かめる（文字列の一致だけで安心しない）。
//! ⚠️ FFmpeg が無いときは**飛ばさずに落ちる**（環境変数 FFMPEG_PATH・α の同梱・PATH の順に探す）。

use mv_core::id::{new_id, IdKind};
use mv_core::io::{parse_project, save_project};
use mv_core::model::*;
use mv_export::{export, locate_ffmpeg, ExportError, ExportOptions};
use mv_render::text::Fonts;
use mv_render::{Gpu, Renderer};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock};

const MINIMAL: &str =
    include_str!("../../../../../docs/stario_mv_docs/schemas/examples/minimal.json");

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

fn ffmpeg() -> PathBuf {
    locate_ffmpeg(
        None,
        &[repo().join("src-tauri/resources/ffmpeg/bin/ffmpeg.exe")],
    )
    .expect("FFmpeg が見つからない（CI では入れてから回す）")
}

fn renderer() -> std::sync::MutexGuard<'static, Renderer> {
    static R: OnceLock<Mutex<Renderer>> = OnceLock::new();
    R.get_or_init(|| {
        Mutex::new(Renderer::new(
            Gpu::new().expect("GPU"),
            Fonts::load(&[&repo().join("public/fonts")]).expect("フォント"),
        ))
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

fn tmpdir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("mv-export-test-{}", new_id(IdKind::Asset)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn opts(out: &Path) -> ExportOptions {
    ExportOptions {
        ffmpeg: ffmpeg(),
        out: out.to_path_buf(),
        composition_id: None,
        encoder: None,
        // 混ぜ方そのものを確かめる検査が多い＝全体のそろえは切っておく（そろえは専用の検査で）
        loudness: None,
    }
}

/// `ffmpeg -i` の説明（標準エラー）。
fn describe(file: &Path) -> String {
    let o = Command::new(ffmpeg())
        .args(["-hide_banner", "-i"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stderr).to_string()
}

#[test]
fn 見本を書き出すと_h264_の_mp4_になる_色も合う() {
    let p = parse_project(MINIMAL).unwrap();
    let dir = tmpdir();
    let out = dir.join("out.mp4");
    let mut done = 0;
    let report = export(
        &mut renderer(),
        &p,
        &dir,
        &opts(&out),
        |d, _| done = d,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(report.frames, 90);
    assert_eq!(done, 90, "進み具合が最後まで届く");
    assert!(out.is_file());
    assert!(
        !dir.join(".out.mp4.writing").exists(),
        "書きかけが残っていない"
    );
    let info = describe(&out);
    assert!(info.contains("Video: h264"), "{info}");
    assert!(info.contains("1920x1080"), "{info}");
    assert!(
        info.contains("bt709"),
        "色の情報（BT.709）が書いてある: {info}"
    );
    assert!(info.contains("Duration: 00:00:03.0"), "{info}");
    assert!(
        !info.contains("Audio:"),
        "音のレイヤーが無ければ音は無い: {info}"
    );

    // 30 コマ目を取り出して、描画の核の絵と比べる（H.264 の劣化と YUV の往復ぶんだけの差）
    let o = Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(&out)
        .args([
            "-vf",
            "select=eq(n\\,30),scale=in_color_matrix=bt709:in_range=tv,format=rgb24",
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let decoded = o.stdout;
    let rendered = renderer()
        .render(&p, &p.main_composition_id, 30, &dir)
        .unwrap();
    assert_eq!(decoded.len(), (1920 * 1080 * 3) as usize);
    let mut sum = 0u64;
    for (i, px) in decoded.chunks(3).enumerate() {
        for (c, v) in px.iter().enumerate() {
            sum += v.abs_diff(rendered.data[i * 4 + c]) as u64;
        }
    }
    let mean = sum as f64 / (1920.0 * 1080.0 * 3.0);
    assert!(mean < 2.0, "平均のずれ {mean}");
    // 背景（色ずれが出やすい暗い青）
    let bg = &decoded[0..3];
    let want = rendered.pixel(0, 0);
    for c in 0..3 {
        assert!(
            bg[c].abs_diff(want[c]) <= 3,
            "背景の色: 書き出し {bg:?}・描画 {want:?}"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// 音のレイヤーの入った小さな動画（1 秒目〜2 秒目だけ 1 kHz が鳴る）。
fn audio_project(dir: &Path) -> Project {
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let st = Command::new(ffmpeg())
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=5",
        ])
        .arg(dir.join("assets/tone.wav"))
        .status()
        .unwrap();
    assert!(st.success());
    let mut p = parse_project(MINIMAL).unwrap();
    let asset = Asset {
        id: new_id(IdKind::Asset),
        kind: AssetKind::Audio,
        name: "tone".into(),
        source: AssetSource::Copied {
            path: "assets/tone.wav".into(),
        },
        sha256: None,
        meta: None,
    };
    let mut l = p.compositions[0].layers[1].clone();
    l.id = new_id(IdKind::Layer);
    l.name = "音".into();
    l.layer_type = LayerType::Audio;
    l.solid = None;
    l.asset_id = Some(asset.id.clone());
    l.in_frame = 30;
    l.out_frame = 60;
    l.start_frame = 30;
    l.audio = Some(LayerAudio {
        volume_db: Animatable::number(-6.0),
        muted: false,
    });
    p.assets.push(asset);
    p.compositions[0].layers.push(l);
    p
}

#[test]
fn 音は見える範囲の時刻だけ鳴る() {
    let dir = tmpdir();
    let p = audio_project(&dir);
    let out = dir.join("a.mp4");
    let report = export(
        &mut renderer(),
        &p,
        &dir,
        &opts(&out),
        |_, _| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(report.audio_layers, 1);
    let info = describe(&out);
    assert!(info.contains("Audio: aac"), "{info}");
    // 音を取り出して、0.1 秒ごとの大きさを見る
    // 左の音だけを見る（モノラルの素材が左右にそのままの大きさで配られているか）
    let o = Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(&out)
        .args(["-af", "pan=mono|c0=c0", "-ar", "48000", "-f", "s16le", "-"])
        .output()
        .unwrap();
    let samples: Vec<f64> = o
        .stdout
        .chunks(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f64 / 32768.0)
        .collect();
    let rms = |from: f64, to: f64| {
        let s = &samples[(from * 48000.0) as usize..((to * 48000.0) as usize).min(samples.len())];
        (s.iter().map(|x| x * x).sum::<f64>() / s.len() as f64).sqrt()
    };
    assert!(rms(0.1, 0.9) < 0.005, "前は無音: {}", rms(0.1, 0.9));
    assert!(rms(1.1, 1.9) > 0.02, "1〜2 秒は鳴る: {}", rms(1.1, 1.9));
    assert!(rms(2.1, 2.9) < 0.005, "後も無音: {}", rms(2.1, 2.9));
    let len = samples.len() as f64 / 48000.0;
    assert!((len - 3.0).abs() < 0.1, "音の長さは動画の長さ: {len}");
    // −6 dB ＝鳴っているところの大きさが元の半分ほど（モノラルを左右へ配るときに下げていないこと）
    let o2 = Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(dir.join("assets/tone.wav"))
        .args(["-ac", "1", "-f", "s16le", "-"])
        .output()
        .unwrap();
    let src: Vec<f64> = o2
        .stdout
        .chunks(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f64 / 32768.0)
        .collect();
    let src_rms = (src.iter().map(|x| x * x).sum::<f64>() / src.len() as f64).sqrt();
    let ratio = rms(1.1, 1.9) / src_rms;
    assert!((ratio - 0.5).abs() < 0.08, "−6 dB ≒ 半分: {ratio}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 直すところがある動画は書き出さない() {
    let mut p = parse_project(MINIMAL).unwrap();
    p.compositions[0].layers[0].out_frame = 0;
    let dir = tmpdir();
    let out = dir.join("x.mp4");
    match export(
        &mut renderer(),
        &p,
        &dir,
        &opts(&out),
        |_, _| {},
        &AtomicBool::new(false),
    ) {
        Err(ExportError::Invalid(v)) => assert!(!v.is_empty()),
        other => panic!("止まっていない: {other:?}"),
    }
    assert!(!out.exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 止めたら書きかけを残さない() {
    let p = parse_project(MINIMAL).unwrap();
    let dir = tmpdir();
    let out = dir.join("c.mp4");
    let cancel = AtomicBool::new(false);
    let r = export(
        &mut renderer(),
        &p,
        &dir,
        &opts(&out),
        |d, _| {
            if d == 10 {
                cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        },
        &cancel,
    );
    assert!(matches!(r, Err(ExportError::Cancelled)), "{r:?}");
    assert!(!out.exists());
    assert!(!dir.join(".c.mp4.writing").exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 失敗しても前からあるファイルを壊さない() {
    let p = parse_project(MINIMAL).unwrap();
    let dir = tmpdir();
    let out = dir.join("keep.mp4");
    std::fs::write(&out, b"previous").unwrap();
    let mut o = opts(&out);
    o.encoder = Some("no_such_encoder".into());
    let r = export(
        &mut renderer(),
        &p,
        &dir,
        &o,
        |_, _| {},
        &AtomicBool::new(false),
    );
    assert!(matches!(r, Err(ExportError::Ffmpeg(_))), "{r:?}");
    assert_eq!(std::fs::read(&out).unwrap(), b"previous");
    assert!(!dir.join(".keep.mp4.writing").exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn コマンドから書き出せる() {
    let dir = tmpdir();
    let proj = dir.join("proj");
    save_project(&proj, &parse_project(MINIMAL).unwrap()).unwrap();
    let out = dir.join("cli.mp4");
    let o = Command::new(env!("CARGO_BIN_EXE_stario-mv-export"))
        .arg(&proj)
        .arg("--out")
        .arg(&out)
        .arg("--fonts")
        .arg(repo().join("public/fonts"))
        .arg("--ffmpeg")
        .arg(ffmpeg())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(out.is_file());
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim(),
        out.display().to_string(),
        "出力の場所を標準出力に返す（外部 AI が受け取る）"
    );
    // 使い方の誤りは 2
    let bad = Command::new(env!("CARGO_BIN_EXE_stario-mv-export"))
        .arg("--nope")
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    std::fs::remove_dir_all(&dir).ok();
}

/// コマンドは別の工程＝描画の核に FFmpeg を渡すのは export 自身（MV-0006 決定4）。映像のレイヤーで確かめる。
#[test]
fn コマンドで映像のレイヤーも書き出せる() {
    let dir = tmpdir();
    let proj = dir.join("proj");
    let assets = proj.join("assets/v");
    std::fs::create_dir_all(&assets).unwrap();
    let st = Command::new(ffmpeg())
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=64x64:r=30:d=3",
            "-c:v",
            "png",
        ])
        .arg(assets.join("c.mov"))
        .status()
        .unwrap();
    assert!(st.success());
    let mut doc: serde_json::Value = serde_json::from_str(MINIMAL).unwrap();
    doc["assets"] = serde_json::json!([{ "id": "ast_01JDQ0000000000000000000V9", "kind": "video", "name": "赤",
        "source": { "mode": "copied", "path": "assets/v/c.mov" } }]);
    let mut layer = doc["compositions"][0]["layers"][1].clone();
    layer.as_object_mut().unwrap().remove("solid");
    layer["type"] = "video".into();
    layer["assetId"] = "ast_01JDQ0000000000000000000V9".into();
    layer["transform"]["anchor"] = serde_json::json!({ "value": [32, 32] });
    doc["compositions"][0]["layers"] = serde_json::json!([layer]);
    save_project(&proj, &parse_project(&doc.to_string()).unwrap()).unwrap();
    let out = dir.join("video.mp4");
    let o = Command::new(env!("CARGO_BIN_EXE_stario-mv-export"))
        .arg(&proj)
        .arg("--out")
        .arg(&out)
        .arg("--fonts")
        .arg(repo().join("public/fonts"))
        .arg("--ffmpeg")
        .arg(ffmpeg())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let png = dir.join("f.png");
    let st = Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(&out)
        .args(["-frames:v", "1"])
        .arg(&png)
        .status()
        .unwrap();
    assert!(st.success());
    let img = image::open(&png).unwrap().to_rgba8();
    let c = img.get_pixel(960, 540).0;
    assert!(
        c[0] > 230 && c[1] < 25 && c[2] < 25,
        "中央に映像の赤: {c:?}"
    );
    let c = img.get_pixel(100, 100).0;
    assert!(c[0] < 25, "映像の外は背景: {c:?}");
    std::fs::remove_dir_all(&dir).ok();
}

/// プレビューの音＝書き出しと同じ混ぜ方（時刻・−6 dB・モノラルを左右へそのまま）。機器の速さに合わせて出す。
#[test]
fn プレビューの音は書き出しと同じ時刻と大きさ() {
    let dir = tmpdir();
    let p = audio_project(&dir);
    let id = p.main_composition_id.clone();
    let pcm = mv_export::mix_pcm(&p, &id, &dir, &ffmpeg(), 44100)
        .unwrap()
        .expect("音がある");
    assert_eq!(pcm.len() % 2, 0, "左右交互");
    let len = pcm.len() as f64 / 2.0 / 44100.0;
    assert!(
        (len - 3.0).abs() < 0.02,
        "長さはコンポジションと同じ: {len}"
    );
    let rms = |ch: usize, from: f64, to: f64| {
        let s: Vec<f64> = pcm[(from * 44100.0) as usize * 2..(to * 44100.0) as usize * 2]
            .iter()
            .skip(ch)
            .step_by(2)
            .map(|v| f64::from(*v))
            .collect();
        (s.iter().map(|x| x * x).sum::<f64>() / s.len() as f64).sqrt()
    };
    assert!(rms(0, 0.1, 0.9) < 0.005, "前は無音");
    // 元の正弦波（振幅 1/8）の −6 dB＝実効値は 0.125/√2/2 ≒ 0.0442
    for ch in [0, 1] {
        let r = rms(ch, 1.1, 1.9);
        assert!(
            (r - 0.0442).abs() < 0.006,
            "1〜2 秒は −6 dB で左右とも鳴る（ch {ch}）: {r}"
        );
    }
    assert!(rms(0, 2.1, 2.9) < 0.005, "後も無音");
    // 音の無い動画は None
    let silent = parse_project(MINIMAL).unwrap();
    let sid = silent.main_composition_id.clone();
    assert!(mv_export::mix_pcm(&silent, &sid, &dir, &ffmpeg(), 48000)
        .unwrap()
        .is_none());
    std::fs::remove_dir_all(&dir).ok();
}

/// MV-0011 決定4：入れ子の中の音も、外の時刻へずらし、入れ子のレイヤーの見える範囲で切って混ぜる。消音・表示を切った入れ子は鳴らさない。
#[test]
fn 入れ子の中の音も外の時刻で混ぜる() {
    let dir = tmpdir();
    let mut p = audio_project(&dir);
    // 音のレイヤー（中の 30〜60 フレーム＝1〜2 秒）を入れ子へ移す
    let audio_layer = p.compositions[0].layers.pop().unwrap();
    let mut inner = p.compositions[0].clone();
    inner.id = new_id(IdKind::Composition);
    inner.layers = vec![audio_layer];
    let mut pre = p.compositions[0].layers[1].clone();
    pre.id = new_id(IdKind::Layer);
    pre.layer_type = LayerType::Precomp;
    pre.solid = None;
    pre.composition_id = Some(inner.id.clone());
    // 中の 0 秒＝外の 15 フレーム（0.5 秒）。見える範囲は外の 0〜60 フレーム（2 秒まで）
    pre.start_frame = 15;
    pre.in_frame = 0;
    pre.out_frame = 60;
    p.compositions[0].layers.push(pre);
    p.compositions.push(inner);
    let comp = &p.compositions[0];
    let fps = f64::from(comp.fps.num) / f64::from(comp.fps.den);
    let v = mv_export::audio_inputs(&p, comp, &dir, fps, &ffmpeg()).unwrap();
    assert_eq!(v.len(), 1, "{v:?}");
    // 中の 1〜2 秒 → 外の 1.5〜2.5 秒 → 見える範囲（2 秒まで）で切る＝1.5〜2.0
    assert!((v[0].at_sec - 1.5).abs() < 1e-6, "{v:?}");
    assert!((v[0].duration_sec - 0.5).abs() < 1e-6, "{v:?}");
    assert!((v[0].volume_db - (-6.0)).abs() < 1e-9);
    // 入れ子を消音・表示を切ると鳴らさない
    let mut q = p.clone();
    q.compositions[0].layers.last_mut().unwrap().audio = Some(LayerAudio {
        volume_db: Animatable::number(0.0),
        muted: true,
    });
    assert!(
        mv_export::audio_inputs(&q, &q.compositions[0], &dir, fps, &ffmpeg())
            .unwrap()
            .is_empty()
    );
    let mut q = p.clone();
    q.compositions[0].layers.last_mut().unwrap().enabled = false;
    assert!(
        mv_export::audio_inputs(&q, &q.compositions[0], &dir, fps, &ffmpeg())
            .unwrap()
            .is_empty()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// 0 をまたぐ回数から、その区間の音の高さ（Hz）を求める（左の音）。
fn pitch(pcm: &[f32], rate: f64, from: f64, to: f64) -> f64 {
    let s: Vec<f32> = pcm[(from * rate) as usize * 2..(to * rate) as usize * 2]
        .iter()
        .step_by(2)
        .copied()
        .collect();
    let crossings = s
        .windows(2)
        .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
        .count();
    crossings as f64 / 2.0 / (to - from)
}

fn remap_keys(keys: &[(i64, f64)]) -> Animatable {
    Animatable {
        keyframes: Some(
            keys.iter()
                .map(|&(frame, v)| Keyframe {
                    frame,
                    value: AnimValue::Number(v),
                    interpolation: Interpolation::Linear,
                    ease_out: None,
                    ease_in: None,
                    spatial_out: None,
                    spatial_in: None,
                })
                .collect(),
        ),
        ..Default::default()
    }
}

/// MV-0012 決定2：タイムリマップの音は、リマップの秒の音（遅くすれば低く・逆向きも鳴る・素材の外は無音）。プレビューと書き出しは同じ。
#[test]
fn タイムリマップの音は素材の秒の音で高さも変わる() {
    let dir = tmpdir();
    let mut p = audio_project(&dir);
    let id = p.main_composition_id.clone();
    // 外の 30〜60 フレーム（1〜2 秒）で素材の 1〜1.5 秒＝半分の速さ＝1000 Hz → 500 Hz
    p.compositions[0].layers.last_mut().unwrap().time_remap =
        Some(remap_keys(&[(30, 1.0), (60, 1.5)]));
    let pcm = mv_export::mix_pcm(&p, &id, &dir, &ffmpeg(), 48000)
        .unwrap()
        .expect("音がある");
    let hz = pitch(&pcm, 48000.0, 1.1, 1.9);
    assert!((hz - 500.0).abs() < 10.0, "半分の速さ＝半分の高さ: {hz}");
    assert!(
        pitch(&pcm, 48000.0, 0.1, 0.9) < 1.0,
        "見える範囲の前は鳴らない"
    );
    // 2 倍の速さ・逆向き（素材の 4 → 2 秒）＝2000 Hz
    p.compositions[0].layers.last_mut().unwrap().time_remap =
        Some(remap_keys(&[(30, 4.0), (60, 2.0)]));
    let pcm = mv_export::mix_pcm(&p, &id, &dir, &ffmpeg(), 48000)
        .unwrap()
        .unwrap();
    let hz = pitch(&pcm, 48000.0, 1.1, 1.9);
    assert!((hz - 2000.0).abs() < 20.0, "逆向き 2 倍: {hz}");
    // 素材の外（10 秒＝素材は 5 秒）は無音
    p.compositions[0].layers.last_mut().unwrap().time_remap = Some(Animatable::number(10.0));
    let pcm = mv_export::mix_pcm(&p, &id, &dir, &ffmpeg(), 48000)
        .unwrap()
        .unwrap();
    let peak = pcm.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak < 1e-4, "素材の外は無音: {peak}");
    std::fs::remove_dir_all(&dir).ok();
}

/// MV-0012 決定2：入れ子のタイムリマップは中の音にも効く（中の時刻で混ぜた音を外の時刻へ並べ直す）。
#[test]
fn 入れ子のタイムリマップは中の音にも効く() {
    let dir = tmpdir();
    let mut p = audio_project(&dir);
    let audio_layer = p.compositions[0].layers.pop().unwrap();
    let mut inner = p.compositions[0].clone();
    inner.id = new_id(IdKind::Composition);
    inner.layers = vec![audio_layer];
    let mut pre = p.compositions[0].layers[1].clone();
    pre.id = new_id(IdKind::Layer);
    pre.layer_type = LayerType::Precomp;
    pre.solid = None;
    pre.composition_id = Some(inner.id.clone());
    pre.in_frame = 0;
    pre.out_frame = 90;
    // 外の 0〜90 フレーム（0〜3 秒）で中の 1〜2.5 秒（中の音は 1〜2 秒）＝半分の速さ → 外の 0〜2 秒で 500 Hz
    pre.time_remap = Some(remap_keys(&[(0, 1.0), (90, 2.5)]));
    p.compositions[0].layers.push(pre);
    p.compositions.push(inner);
    let id = p.main_composition_id.clone();
    let pcm = mv_export::mix_pcm(&p, &id, &dir, &ffmpeg(), 48000)
        .unwrap()
        .unwrap();
    // ⚠️ 区間を2つに分けて見る＝リマップしないと前半は無音・後半は 1000 Hz で、通して数えると平均がたまたま 500 Hz になる（変異チェックで生き残った）
    for (from, to) in [(0.2, 0.9), (1.1, 1.8)] {
        let hz = pitch(&pcm, 48000.0, from, to);
        assert!(
            (hz - 500.0).abs() < 10.0,
            "中の音も半分の高さ（{from}〜{to} 秒）: {hz}"
        );
    }
    // 中の音が終わったあと（中の 2 秒より後＝外の 2 秒より後）は無音
    assert!(pitch(&pcm, 48000.0, 2.2, 2.9) < 1.0);
    std::fs::remove_dir_all(&dir).ok();
}

/// 区間の実効値（ステレオ・左右交互の f32・ch の音）。
fn rms_ch(pcm: &[f32], rate: f64, ch: usize, from: f64, to: f64) -> f64 {
    let s: Vec<f64> = pcm[(from * rate) as usize * 2..(to * rate) as usize * 2]
        .iter()
        .skip(ch)
        .step_by(2)
        .map(|v| f64::from(*v))
        .collect();
    (s.iter().map(|x| x * x).sum::<f64>() / s.len() as f64).sqrt()
}

/// 書き出した MP4 の音（48 kHz・ステレオ・f32）。
fn decoded(out: &Path) -> Vec<f32> {
    let o = Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(out)
        .args(["-ar", "48000", "-ac", "2", "-f", "f32le", "-"])
        .output()
        .unwrap();
    o.stdout
        .chunks(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect()
}

/// 書き出した MP4 の大きさ（統合ラウドネス, 真のピーク）。
fn loudness_of(out: &Path) -> (f64, f64) {
    let o = Command::new(ffmpeg())
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(out)
        .args(["-af", "ebur128=peak=true:framelog=quiet", "-f", "null", "-"])
        .output()
        .unwrap();
    mv_export::args::parse_ebur128(&String::from_utf8_lossy(&o.stderr)).expect("要約")
}

fn db_keys(keys: &[(i64, f64)]) -> Animatable {
    remap_keys(keys)
}

/// MV-0022 決定1：音量のキーフレームで大きさが変わる（時刻はコンポジションのフレーム）。書き出しとプレビューで同じ。固定値があれば固定値が勝つ。
#[test]
fn 音量のキーフレームで大きさが変わる_書き出しもプレビューも() {
    let dir = tmpdir();
    let mut p = audio_project(&dir);
    let id = p.main_composition_id.clone();
    // 1〜1.45 秒は 0 dB・1.55〜2 秒は -20 dB（レイヤーは 30 フレームから＝キーもコンポジションのフレーム）
    p.compositions[0].layers.last_mut().unwrap().audio = Some(LayerAudio {
        volume_db: db_keys(&[(30, 0.0), (44, 0.0), (46, -20.0), (60, -20.0)]),
        muted: false,
    });
    assert!(mv_core::validate::validate(&p).is_empty());
    let pcm = mv_export::mix_pcm(&p, &id, &dir, &ffmpeg(), 48000)
        .unwrap()
        .unwrap();
    // 元の正弦波（振幅 1/8）の実効値 ≒ 0.0884
    let (a, b) = (
        rms_ch(&pcm, 48000.0, 0, 1.05, 1.4),
        rms_ch(&pcm, 48000.0, 0, 1.6, 1.95),
    );
    assert!((a - 0.0884).abs() < 0.006, "0 dB: {a}");
    assert!((b - 0.00884).abs() < 0.0008, "-20 dB: {b}");
    assert!(
        (rms_ch(&pcm, 48000.0, 1, 1.6, 1.95) - b).abs() < 1e-4,
        "左右とも"
    );
    assert!(
        rms_ch(&pcm, 48000.0, 0, 0.1, 0.9) < 0.002,
        "見える範囲の前は鳴らない"
    );
    // 書き出しも同じ
    let out = dir.join("k.mp4");
    export(
        &mut renderer(),
        &p,
        &dir,
        &opts(&out),
        |_, _| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    let enc = decoded(&out);
    let (ea, eb) = (
        rms_ch(&enc, 48000.0, 0, 1.05, 1.4),
        rms_ch(&enc, 48000.0, 0, 1.6, 1.95),
    );
    assert!(
        (ea - a).abs() < 0.004 && (eb - b).abs() < 0.001,
        "書き出し {ea} {eb} / プレビュー {a} {b}"
    );
    // 固定値があれば固定値が勝つ（-6 dB のまま）
    p.compositions[0].layers.last_mut().unwrap().audio = Some(LayerAudio {
        volume_db: Animatable {
            value: Some(AnimValue::Number(-6.0)),
            ..db_keys(&[(30, 0.0), (60, -20.0)])
        },
        muted: false,
    });
    let pcm = mv_export::mix_pcm(&p, &id, &dir, &ffmpeg(), 48000)
        .unwrap()
        .unwrap();
    for (from, to) in [(1.05, 1.4), (1.6, 1.95)] {
        let r = rms_ch(&pcm, 48000.0, 0, from, to);
        assert!((r - 0.0442).abs() < 0.004, "{from}: {r}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// MV-0022 決定1：入れ子のレイヤーの音量のキーフレームも、外のコンポジションのフレームで効く。
#[test]
fn 入れ子の音量のキーフレームも効く() {
    let dir = tmpdir();
    let mut p = audio_project(&dir);
    let mut audio_layer = p.compositions[0].layers.pop().unwrap();
    audio_layer.audio = Some(LayerAudio {
        volume_db: Animatable::number(0.0),
        muted: false,
    });
    let mut inner = p.compositions[0].clone();
    inner.id = new_id(IdKind::Composition);
    inner.layers = vec![audio_layer];
    let mut pre = p.compositions[0].layers[1].clone();
    pre.id = new_id(IdKind::Layer);
    pre.layer_type = LayerType::Precomp;
    pre.solid = None;
    pre.composition_id = Some(inner.id.clone());
    // 中の 1〜2 秒 → 外の 1.5〜2.0 秒（見える範囲は 60 フレームまで）。外の 52 フレームまで 0 dB・53 から -20 dB
    pre.start_frame = 15;
    pre.in_frame = 0;
    pre.out_frame = 60;
    pre.audio = Some(LayerAudio {
        volume_db: db_keys(&[(45, 0.0), (52, 0.0), (53, -20.0)]),
        muted: false,
    });
    p.compositions[0].layers.push(pre);
    p.compositions.push(inner);
    let id = p.main_composition_id.clone();
    let pcm = mv_export::mix_pcm(&p, &id, &dir, &ffmpeg(), 48000)
        .unwrap()
        .unwrap();
    let (a, b) = (
        rms_ch(&pcm, 48000.0, 0, 1.52, 1.72),
        rms_ch(&pcm, 48000.0, 0, 1.79, 1.98),
    );
    assert!((a - 0.0884).abs() < 0.006, "0 dB: {a}");
    assert!((b - 0.00884).abs() < 0.0008, "-20 dB: {b}");
    assert!(
        rms_ch(&pcm, 48000.0, 0, 1.0, 1.45) < 0.002,
        "中の音の前は鳴らない"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// MV-0022 決定4：書き出しで全体を目標の大きさにそろえる（一定の量）。尖りは超えるときだけ抑える。無音は触らない。
#[test]
fn 書き出しで全体の音をそろえる() {
    let dir = tmpdir();
    let p = audio_project(&dir);
    let out = dir.join("l.mp4");
    let mut o = opts(&out);
    o.loudness = Some(mv_export::DEFAULT_LOUDNESS);
    let r = export(
        &mut renderer(),
        &p,
        &dir,
        &o,
        |_, _| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    let l = r.loudness.expect("そろえた");
    let gain = l.gain_db.expect("上げ下げした");
    assert!((gain - (-14.0 - l.measured.integrated_lufs)).abs() < 1e-9);
    assert!(gain > 3.0, "小さい音は上げる: {l:?}");
    assert!(!l.limited, "尖りは上限の内: {l:?}");
    let (i, tp) = loudness_of(&out);
    assert!((i - (-14.0)).abs() < 0.7, "書き出した音は -14 LUFS: {i}");
    assert!(tp < -1.0, "{tp}");
    // 抑揚は変えない＝鳴っている所の大きさが一定の倍率で変わるだけ（そろえない書き出しと比べる）
    let plain = dir.join("p.mp4");
    export(
        &mut renderer(),
        &p,
        &dir,
        &opts(&plain),
        |_, _| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    let (x, y) = (decoded(&out), decoded(&plain));
    let ratio = rms_ch(&x, 48000.0, 0, 1.1, 1.9) / rms_ch(&y, 48000.0, 0, 1.1, 1.9);
    assert!(
        (20.0 * ratio.log10() - gain).abs() < 0.3,
        "{ratio} / {gain}"
    );

    // 目標をとても大きく＝上げると尖りが上限を超える＝抑える
    let loud = dir.join("t.mp4");
    let mut o = opts(&loud);
    o.loudness = Some(mv_export::LoudnessTarget {
        target_lufs: 0.0,
        true_peak_db: -1.0,
    });
    let r = export(
        &mut renderer(),
        &p,
        &dir,
        &o,
        |_, _| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(r.loudness.unwrap().limited, "{:?}", r.loudness);
    // 上限は混ぜた音（AAC に縮める前）で守る＝-1 dBTP は縮めるときのはみ出しの余白（MV-0022 決定4）
    let comp = &p.compositions[0];
    let fps = f64::from(comp.fps.num) / f64::from(comp.fps.den);
    let inputs = mv_export::audio_inputs(&p, comp, &dir, fps, &ffmpeg()).unwrap();
    let dur = f64::from(comp.duration_frames) / fps;
    let t = mv_export::LoudnessTarget {
        target_lufs: 0.0,
        true_peak_db: -1.0,
    };
    let m = mv_export::measure_loudness(&ffmpeg(), &inputs, dur, None).unwrap();
    let master = mv_export::master_for(m, t).unwrap();
    let mastered = mv_export::measure_loudness(&ffmpeg(), &inputs, dur, Some(master)).unwrap();
    assert!(
        mastered.true_peak_db <= -1.0 + 0.05,
        "縮める前の尖りは -1 dBTP まで: {mastered:?}（上げただけなら {}）",
        m.true_peak_db + master.gain_db
    );
    assert!(
        m.true_peak_db + master.gain_db > 0.0,
        "抑えなければ超える大きさで確かめる"
    );
    let (_, tp) = loudness_of(&loud);
    assert!(tp < 0.0, "縮めたあとも割れない: {tp}");
    let enc = decoded(&loud);
    assert!(
        rms_ch(&enc, 48000.0, 0, 0.1, 0.9) < 0.002,
        "抑えても前は無音のまま（遅れを戻す）"
    );

    // 範囲の外の目標は書き出さない
    let mut o = opts(&dir.join("x.mp4"));
    o.loudness = Some(mv_export::LoudnessTarget {
        target_lufs: 5.0,
        true_peak_db: -1.0,
    });
    let e = export(
        &mut renderer(),
        &p,
        &dir,
        &o,
        |_, _| {},
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert!(matches!(e, ExportError::BadOption(_)), "{e}");
    let mut o = opts(&dir.join("x.mp4"));
    o.loudness = Some(mv_export::LoudnessTarget {
        target_lufs: -14.0,
        true_peak_db: -30.0,
    });
    assert!(matches!(
        export(
            &mut renderer(),
            &p,
            &dir,
            &o,
            |_, _| {},
            &AtomicBool::new(false)
        ),
        Err(ExportError::BadOption(_))
    ));

    // ほぼ無音は上げ下げしない
    let mut q = p.clone();
    q.compositions[0].layers.last_mut().unwrap().audio = Some(LayerAudio {
        volume_db: Animatable::number(-120.0),
        muted: false,
    });
    let mut o = opts(&dir.join("s.mp4"));
    o.loudness = Some(mv_export::DEFAULT_LOUDNESS);
    let r = export(
        &mut renderer(),
        &q,
        &dir,
        &o,
        |_, _| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(r.loudness.unwrap().gain_db, None);
    // 音の無い動画は測らない
    let silent = parse_project(MINIMAL).unwrap();
    let mut o = opts(&dir.join("n.mp4"));
    o.loudness = Some(mv_export::DEFAULT_LOUDNESS);
    let r = export(
        &mut renderer(),
        &silent,
        &dir,
        &o,
        |_, _| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(r.loudness.is_none());
    std::fs::remove_dir_all(&dir).ok();
}

/// MV-0022 決定3：1 つのレイヤーの大きさを、今の音量のまま測る。音の無いレイヤーは知らせる。
#[test]
fn レイヤーの音の大きさを測る() {
    let dir = tmpdir();
    let mut p = audio_project(&dir);
    let lid = p.compositions[0].layers.last().unwrap().id.clone();
    let a = mv_export::layer_loudness(&p, &lid, &dir, &ffmpeg()).unwrap();
    p.compositions[0].layers.last_mut().unwrap().audio = Some(LayerAudio {
        volume_db: Animatable::number(0.0),
        muted: false,
    });
    let b = mv_export::layer_loudness(&p, &lid, &dir, &ffmpeg()).unwrap();
    assert!(
        (b.integrated_lufs - a.integrated_lufs - 6.0).abs() < 0.1,
        "-6 dB の差: {a:?} {b:?}"
    );
    // ほかのレイヤーのソロに引きずられない
    p.compositions[0].layers[0].solo = Some(true);
    let c = mv_export::layer_loudness(&p, &lid, &dir, &ffmpeg()).unwrap();
    assert!((c.integrated_lufs - b.integrated_lufs).abs() < 1e-9);
    // 音の無いレイヤー
    let solid = p.compositions[0].layers[1].id.clone();
    assert!(matches!(
        mv_export::layer_loudness(&p, &solid, &dir, &ffmpeg()),
        Err(ExportError::BadOption(_))
    ));
    assert!(mv_export::layer_loudness(&p, "lyr_無い", &dir, &ffmpeg()).is_err());
    std::fs::remove_dir_all(&dir).ok();
}
