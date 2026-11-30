//! 音量（MV-0022）＝フェード・レイヤーごとのそろえ。取り込んだ音で通しで確かめる。

use mv_ops::settings::Settings;
use mv_ops::{read_doc, Ops};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

/// 440 Hz・振幅 0.25・4 秒・ステレオ・48 kHz。
fn tone_wav() -> Vec<u8> {
    let sr = 48_000usize;
    let pcm: Vec<f32> = (0..4 * sr)
        .flat_map(|i| {
            let v = 0.25 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr as f32).sin();
            [v, v]
        })
        .collect();
    mv_export::wav_f32(sr as u32, &pcm)
}

fn layer(dir: &Path, id: &str) -> Value {
    read_doc(dir).unwrap().0["compositions"][0]["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == id)
        .unwrap()
        .clone()
}

fn keys(l: &Value) -> Vec<(i64, f64)> {
    l["audio"]["volumeDb"]["keyframes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| (k["frame"].as_i64().unwrap(), k["value"].as_f64().unwrap()))
        .collect()
}

struct Env {
    ops: Ops,
    video: PathBuf,
    p: String,
    ffmpeg: PathBuf,
    _root: tempfile::TempDir,
}

impl Env {
    fn new() -> (Env, String) {
        let root = tempfile::tempdir().unwrap();
        let work = root.path().to_path_buf();
        std::fs::write(work.join("tone.wav"), tone_wav()).unwrap();
        let ffmpeg = mv_export::locate_ffmpeg(
            None,
            &[repo().join("src-tauri/resources/ffmpeg/bin/ffmpeg.exe")],
        )
        .expect("FFmpeg が見つからない（CI では入れてから回す）");
        let ops = Ops::new(
            Settings {
                allowed_folders: vec![work.clone()],
                font_dirs: vec![repo().join("public/fonts")],
                ffmpeg: Some(ffmpeg.clone()),
            },
            None,
        );
        let video = work.join("v");
        let p = video.display().to_string();
        let mut e = Env {
            ops,
            video,
            p,
            ffmpeg,
            _root: root,
        };
        e.ops
            .call("createProject", &json!({ "dir": e.p, "name": "音", "width": 320, "height": 180, "fps": { "num": 30, "den": 1 }, "durationFrames": 120 }))
            .unwrap();
        let j = e.tx(
            json!([{ "op": "importAsset", "path": work.join("tone.wav").display().to_string() }]),
        );
        let asset = j["created"][0]["id"].as_str().unwrap().to_string();
        let j = e.tx(json!([{ "op": "addLayer", "layer": { "name": "曲", "type": "audio", "assetId": asset, "startFrame": 0, "inFrame": 0, "outFrame": 90, "audio": { "volumeDb": { "value": -6 }, "muted": true } } }]));
        let id = j["created"][0]["id"].as_str().unwrap().to_string();
        (e, id)
    }

    fn tx(&mut self, list: Value) -> Value {
        let out = self
            .ops
            .call(
                "applyTransaction",
                &json!({ "project": self.p, "ops": list }),
            )
            .unwrap();
        assert!(!out.is_error, "{}", out.json);
        out.json
    }

    fn refuse(&mut self, list: Value) -> String {
        self.ops
            .call(
                "applyTransaction",
                &json!({ "project": self.p, "ops": list }),
            )
            .unwrap_err()
            .message
    }

    fn loudness(&self, id: &str) -> f64 {
        let project: mv_core::model::Project =
            serde_json::from_value(read_doc(&self.video).unwrap().0).unwrap();
        mv_export::layer_loudness(&project, id, &self.video, &self.ffmpeg)
            .unwrap()
            .integrated_lufs
    }
}

#[test]
fn フェード_固定値から_キーのあるところへ_断る() {
    let (mut e, id) = Env::new();
    let j = e.tx(json!([{ "op": "fadeAudio", "layerId": id, "inFrames": 15, "outFrames": 20 }]));
    assert_eq!(j["history"]["undo"], "AI：音のフェード");
    let l = layer(&e.video, &id);
    assert_eq!(
        keys(&l),
        vec![(0, -60.0), (15, -6.0), (70, -6.0), (90, -60.0)]
    );
    assert!(
        l["audio"]["volumeDb"].get("value").is_none(),
        "固定値は外す（キーが効くように）"
    );
    assert_eq!(l["audio"]["muted"], true, "消音はそのまま");
    assert!(l["audio"]["volumeDb"]["keyframes"]
        .as_array()
        .unwrap()
        .iter()
        .all(|k| k["interpolation"] == "linear"));

    // キーのあるところへ入りを付け直す＝範囲の中のキー（0・15）は消し、範囲の外（70・90）は残す。元の音量はその時刻の値
    e.tx(json!([{ "op": "fadeAudio", "layerId": id, "inFrames": 30 }]));
    assert_eq!(
        keys(&layer(&e.video, &id)),
        vec![(0, -60.0), (30, -6.0), (70, -6.0), (90, -60.0)]
    );
    // 終わりだけ＝その時刻の値（-60 へ下がる途中の 80 フレーム＝-33）
    e.tx(json!([{ "op": "fadeAudio", "layerId": id, "outFrames": 10 }]));
    assert_eq!(
        keys(&layer(&e.video, &id)),
        vec![(0, -60.0), (30, -6.0), (70, -6.0), (80, -33.0), (90, -60.0)]
    );
    // 終わりの範囲の中のキー（50）と終わりのキー（90＝-6）は消し、終わりに -60 を置く。元の音量は 45 フレームの値（-6 と -12 の間＝-11.4）
    e.tx(json!([{ "op": "updateLayer", "layerId": id, "patch": { "audio": { "volumeDb": { "keyframes": [
        { "frame": 0, "value": -6, "interpolation": "linear" },
        { "frame": 50, "value": -12, "interpolation": "linear" },
        { "frame": 90, "value": -6, "interpolation": "linear" }
    ] } } } }]));
    e.tx(json!([{ "op": "fadeAudio", "layerId": id, "outFrames": 45 }]));
    let k = keys(&layer(&e.video, &id));
    assert_eq!(
        k.iter().map(|k| k.0).collect::<Vec<_>>(),
        vec![0, 45, 90],
        "{k:?}"
    );
    assert!(
        (k[1].1 - (-11.4)).abs() < 1e-9 && k[0].1 == -6.0 && k[2].1 == -60.0,
        "{k:?}"
    );
    // 入りと終わりがちょうど接する＝同じフレームのキーは1つ
    let (mut e2, id2) = Env::new();
    e2.tx(json!([{ "op": "fadeAudio", "layerId": id2, "inFrames": 45, "outFrames": 45 }]));
    assert_eq!(
        keys(&layer(&e2.video, &id2)),
        vec![(0, -60.0), (45, -6.0), (90, -60.0)]
    );

    // 断る：どちらも無い・長すぎる・重なる・時刻を持たないレイヤー
    assert!(e
        .refuse(json!([{ "op": "fadeAudio", "layerId": id }]))
        .contains("どちらか"));
    assert!(e
        .refuse(json!([{ "op": "fadeAudio", "layerId": id, "inFrames": 91 }]))
        .contains("短く"));
    assert!(e
        .refuse(json!([{ "op": "fadeAudio", "layerId": id, "inFrames": 50, "outFrames": 41 }]))
        .contains("重なり"));
    let j = e.tx(json!([{ "op": "addLayer", "layer": { "name": "地", "type": "solid", "solid": { "color": [1, 1, 1, 1] } } }]));
    let solid = j["created"][0]["id"].as_str().unwrap().to_string();
    assert!(e
        .refuse(json!([{ "op": "fadeAudio", "layerId": solid, "inFrames": 5 }]))
        .contains("時刻を持たない"));
    assert!(e
        .refuse(json!([{ "op": "fadeAudio", "layerId": "lyr_無い", "inFrames": 5 }]))
        .contains("見つかりません"));
}

#[test]
fn レイヤーの音の大きさをそろえる_固定値_キー_目標_無音() {
    let (mut e, id) = Env::new();
    // 消音のままでは鳴らない＝測れない
    assert!(e
        .refuse(json!([{ "op": "normalizeLoudness", "layerId": id }]))
        .contains("鳴る音がありません"));
    e.tx(json!([{ "op": "updateLayer", "layerId": id, "patch": { "audio": { "muted": false } } }]));
    let j = e.tx(json!([{ "op": "normalizeLoudness", "layerId": id }]));
    assert_eq!(j["history"]["undo"], "AI：音の大きさをそろえる");
    let after = e.loudness(&id);
    assert!((after - (-14.0)).abs() < 0.1, "-14 LUFS にそろう: {after}");
    let v = layer(&e.video, &id)["audio"]["volumeDb"]["value"]
        .as_f64()
        .unwrap();
    assert!(v != -6.0, "固定値を書き換える: {v}");
    // 目標を変える
    e.tx(json!([{ "op": "normalizeLoudness", "layerId": id, "targetLufs": -20 }]));
    assert!((e.loudness(&id) - (-20.0)).abs() < 0.1);

    // キーフレーム＝全部のキーに同じだけ足す（動きの形は保つ）
    e.tx(json!([{ "op": "fadeAudio", "layerId": id, "inFrames": 15 }]));
    let before = keys(&layer(&e.video, &id));
    e.tx(json!([{ "op": "normalizeLoudness", "layerId": id, "targetLufs": -16 }]));
    let now = keys(&layer(&e.video, &id));
    let d = now[0].1 - before[0].1;
    assert!(d.abs() > 0.5, "{before:?} → {now:?}");
    assert!(
        now.iter()
            .zip(&before)
            .all(|(a, b)| a.0 == b.0 && (a.1 - b.1 - d).abs() < 1e-9),
        "{before:?} → {now:?}"
    );
    assert!((e.loudness(&id) - (-16.0)).abs() < 0.2);

    // 音量の無いレイヤー（audio が無い）＝0 dB から
    let (mut e3, id3) = Env::new();
    e3.tx(json!([{ "op": "updateLayer", "layerId": id3, "patch": { "audio": null } }]));
    e3.tx(json!([{ "op": "normalizeLoudness", "layerId": id3 }]));
    let a = layer(&e3.video, &id3)["audio"].clone();
    assert_eq!(a["muted"], false);
    assert!((e3.loudness(&id3) - (-14.0)).abs() < 0.1, "{a}");

    // ほぼ無音は断る
    e.tx(json!([{ "op": "updateLayer", "layerId": id, "patch": { "audio": { "volumeDb": { "value": -120, "keyframes": null } } } }]));
    assert!(e
        .refuse(json!([{ "op": "normalizeLoudness", "layerId": id }]))
        .contains("ほぼ無音"));
}
