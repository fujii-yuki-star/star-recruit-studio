//! 音を調べる（MV-0020 決定5）＝外部 AI の `analyzeAudio`。取り込んだ音の素材で通しで確かめる。

use mv_ops::settings::Settings;
use mv_ops::Ops;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

/// 120 BPM のクリック（0.3 秒から・6 秒・2 チャンネル・22050 Hz）。
fn click_wav() -> Vec<u8> {
    let sr = 22050usize;
    let mut pcm = vec![0.0f32; 6 * sr];
    let mut seed: u32 = 7;
    let mut t = 0.3;
    while t < 5.9 {
        let s = (t * sr as f64) as usize;
        for i in 0..800 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let n = ((seed >> 16) as f32 / 32768.0) - 1.0;
            if let Some(p) = pcm.get_mut(s + i) {
                *p += 0.8 * n * (-(i as f32) / 150.0).exp();
            }
        }
        t += 0.5;
    }
    let stereo: Vec<f32> = pcm.iter().flat_map(|x| [*x, *x]).collect();
    mv_export::wav_f32(sr as u32, &stereo)
}

#[test]
fn 取り込んだ音の拍とテンポを返す_二度目はキャッシュ_音でない素材は断る() {
    let root = tempfile::tempdir().unwrap();
    let work = root.path().to_path_buf();
    std::fs::write(work.join("click.wav"), click_wav()).unwrap();
    let ffmpeg = mv_export::locate_ffmpeg(
        None,
        &[repo().join("src-tauri/resources/ffmpeg/bin/ffmpeg.exe")],
    )
    .expect("FFmpeg が見つからない（CI では入れてから回す）");
    let mut ops = Ops::new(
        Settings {
            allowed_folders: vec![work.clone()],
            font_dirs: vec![repo().join("public/fonts")],
            ffmpeg: Some(ffmpeg),
        },
        None,
    );
    let video = work.join("v");
    let p = video.display().to_string();
    let call = |ops: &mut Ops, name: &str, args: Value| ops.call(name, &args);
    call(&mut ops, "createProject", json!({ "dir": p, "name": "拍", "width": 320, "height": 180, "fps": { "num": 30, "den": 1 }, "durationFrames": 90 })).unwrap();
    let out = call(
        &mut ops,
        "applyTransaction",
        json!({ "project": p, "ops": [
            { "op": "importAsset", "path": work.join("click.wav").display().to_string() },
        ]}),
    )
    .unwrap();
    assert_eq!(out.json["applied"], true, "{}", out.json);
    let asset = out.json["created"][0]["id"].as_str().unwrap().to_string();

    let out = call(
        &mut ops,
        "analyzeAudio",
        json!({ "project": p, "assetId": asset }),
    )
    .unwrap();
    let j = &out.json;
    assert!((j["bpm"].as_f64().unwrap() - 120.0).abs() < 1.0, "{j}");
    assert!(
        (j["durationSec"].as_f64().unwrap() - 6.0).abs() < 0.02,
        "{j}"
    );
    assert_eq!(j["cached"], false);
    assert_eq!(j["beatsPerBar"], 4);
    let beats: Vec<f64> = j["beats"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert!(beats.iter().any(|t| (t - 1.3).abs() < 0.03), "{beats:?}");
    assert_eq!(
        j["downbeats"].as_array().unwrap().len(),
        beats.len().div_ceil(4).max(beats.len() / 4)
    );
    assert!(j["bands"]["high"]["max"].as_f64().unwrap() > 0.3, "{j}");
    assert!(j.get("detail").is_none(), "detail が無ければ波形は返さない");
    assert!(j.get("warning").is_none());
    // 解析の結果は cache/ に（素材の指紋で鍵）
    assert!(
        std::fs::read_dir(video.join("cache").join("analysis"))
            .unwrap()
            .count()
            == 1
    );

    // 二度目はキャッシュから・拍子とテンポを渡す・detail で波形とスペクトラム
    let out = call(&mut ops, "analyzeAudio", json!({ "project": p, "assetId": asset, "beatsPerBar": 3, "bpm": 100, "firstBeatSec": 0.5, "detail": true })).unwrap();
    let j = &out.json;
    assert_eq!(j["cached"], true);
    assert_eq!(j["bpm"], 100.0);
    assert_eq!(j["beats"][0], 0.5);
    assert_eq!(j["beats"][1], 1.1);
    let db: Vec<f64> = j["downbeats"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert!(
        db.windows(2).all(|w| (w[1] - w[0] - 1.8).abs() < 1e-6),
        "3 拍（0.6 × 3）ごと: {db:?}"
    );
    let d = &j["detail"];
    assert_eq!(d["wavePerSec"], 100);
    assert_eq!(d["wavePeak"].as_array().unwrap().len(), 600);
    assert_eq!(d["bands24"][0].as_array().unwrap().len(), 24);
    assert_eq!(d["bands3"][0].as_array().unwrap().len(), 3);

    // 無い素材・音でない素材は断る
    let e = call(
        &mut ops,
        "analyzeAudio",
        json!({ "project": p, "assetId": "ast_無い" }),
    )
    .unwrap_err();
    assert_eq!(e.code, "notFound");
    std::fs::write(work.join("dot.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4"/></svg>"#).unwrap();
    let out = call(
        &mut ops,
        "applyTransaction",
        json!({ "project": p, "ops": [
            { "op": "importAsset", "path": work.join("dot.svg").display().to_string() },
        ]}),
    )
    .unwrap();
    let svg = out.json["created"][0]["id"].as_str().unwrap().to_string();
    let e = call(
        &mut ops,
        "analyzeAudio",
        json!({ "project": p, "assetId": svg }),
    )
    .unwrap_err();
    assert_eq!(e.code, "invalidArguments");
    assert!(
        e.message.contains("音の素材ではありません"),
        "{}",
        e.message
    );
}
