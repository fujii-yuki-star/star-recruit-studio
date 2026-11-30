//! マーカー（MV-0021）＝拍・小節をマーカーに・打つ・直す・消す。取り込んだ音で通しで確かめる。

use mv_ops::settings::Settings;
use mv_ops::{read_doc, Ops};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

/// 120 BPM のクリック（0.3 秒から・12 秒・4 拍ごとに強い・2 チャンネル・22050 Hz）。
fn click_wav() -> Vec<u8> {
    let sr = 22050usize;
    let mut pcm = vec![0.0f32; 12 * sr];
    let mut seed: u32 = 7;
    let (mut t, mut i) = (0.3, 0);
    while t < 11.9 {
        let s = (t * sr as f64) as usize;
        let loud = if i % 4 == 0 { 0.9 } else { 0.4 };
        for k in 0..800 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let n = ((seed >> 16) as f32 / 32768.0) - 1.0;
            if let Some(p) = pcm.get_mut(s + k) {
                *p += loud * n * (-(k as f32) / 150.0).exp();
            }
        }
        t += 0.5;
        i += 1;
    }
    let stereo: Vec<f32> = pcm.iter().flat_map(|x| [*x, *x]).collect();
    mv_export::wav_f32(sr as u32, &stereo)
}

fn markers(dir: &Path) -> Vec<Value> {
    read_doc(dir).unwrap().0["compositions"][0]["markers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn frames(ms: &[Value], kind: &str) -> Vec<i64> {
    ms.iter()
        .filter(|m| m["kind"] == kind)
        .map(|m| m["frame"].as_i64().unwrap())
        .collect()
}

#[test]
fn 拍と小節をマーカーに_置き換え_速度と範囲_打つ直す消す() {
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
    let tx = |ops: &mut Ops, list: Value| {
        let out = ops
            .call("applyTransaction", &json!({ "project": p, "ops": list }))
            .unwrap();
        assert!(!out.is_error, "{}", out.json);
        out.json
    };
    ops.call("createProject", &json!({ "dir": p, "name": "拍", "width": 320, "height": 180, "fps": { "num": 30, "den": 1 }, "durationFrames": 450 })).unwrap();
    let j = tx(
        &mut ops,
        json!([{ "op": "importAsset", "path": work.join("click.wav").display().to_string() }]),
    );
    let asset = j["created"][0]["id"].as_str().unwrap().to_string();
    // 1 秒（30 フレーム）から置く
    let j = tx(
        &mut ops,
        json!([{ "op": "addLayer", "layer": { "name": "曲", "type": "audio", "assetId": asset, "startFrame": 30, "inFrame": 30, "outFrame": 390 } }]),
    );
    let layer = j["created"][0]["id"].as_str().unwrap().to_string();
    // 自由のマーカーを1つ先に打っておく（置き換えでも残る）
    let j = tx(
        &mut ops,
        json!([{ "op": "addMarker", "frame": 5, "kind": "free", "label": "頭" }]),
    );
    let free = j["created"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(j["created"][0]["kind"], "marker");
    // 名前が書かれる・同じ ID は断る
    assert_eq!(
        markers(&video)
            .iter()
            .find(|m| m["id"] == free.as_str())
            .unwrap()["label"],
        "頭"
    );
    assert!(ops
        .call(
            "applyTransaction",
            &json!({ "project": p, "ops": [{ "op": "addMarker", "frame": 6, "kind": "free", "id": free }] }),
        )
        .is_err());

    let j = tx(
        &mut ops,
        json!([{ "op": "beatsToMarkers", "layerId": layer }]),
    );
    assert_eq!(j["history"]["undo"], "AI：拍をマーカーに");
    let ms = markers(&video);
    let (beat, bar) = (frames(&ms, "beat"), frames(&ms, "bar"));
    // 拍＝30 ＋ (0.3 ＋ 0.5k) × 30＝39・54・69…（小節の頭は「小節」だけ＝拍は重ねない）
    // 解析は約 23 ms 刻み＝最初の拍は 1 フレームずれうる
    assert!((bar[0] - 39).abs() <= 1, "{bar:?}");
    assert_eq!(bar[1], 99, "{bar:?}");
    assert!(bar[1..].windows(2).all(|w| w[1] - w[0] == 60), "{bar:?}");
    assert!(
        beat.contains(&54) && beat.contains(&69) && !beat.contains(&39),
        "{beat:?}"
    );
    assert_eq!(
        beat.len() + bar.len(),
        24,
        "0.3〜11.8 秒の 24 拍: {beat:?} {bar:?}"
    );
    let labels: Vec<&str> = ms
        .iter()
        .filter(|m| m["kind"] == "bar")
        .map(|m| m["label"].as_str().unwrap())
        .collect();
    assert_eq!(&labels[..3], &["1", "2", "3"]);
    assert!(
        ms.windows(2)
            .all(|w| w[0]["frame"].as_i64() <= w[1]["frame"].as_i64()),
        "フレームの順"
    );
    assert_eq!(frames(&ms, "free"), vec![5]);

    // 区切りの候補（クリックには無い＝解析の結果を直に渡して取引だけを見る）＝素材の 2.01 秒・3.99 秒 → 近いコマの 90・150（90.3 と 149.7）。
    // 同じ所に区切りがあれば重ねない・`sections: false` なら置かない
    let mut doc = read_doc(&video).unwrap().0;
    let with_sections = |extra: Value| {
        let mut op = json!({ "op": "beatsToMarkers", "layerId": layer, "$beats": { "beats": [], "downbeats": [], "sections": [2.01, 3.99] } });
        op.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        op
    };
    mv_ops::tx::apply_ops(
        &mut doc,
        &[
            json!({ "op": "addMarker", "frame": 90, "kind": "section" }),
            with_sections(json!({})),
        ],
    )
    .unwrap();
    assert_eq!(
        frames(
            doc["compositions"][0]["markers"].as_array().unwrap(),
            "section"
        ),
        vec![90, 150]
    );
    let mut doc = read_doc(&video).unwrap().0;
    mv_ops::tx::apply_ops(&mut doc, &[with_sections(json!({ "sections": false }))]).unwrap();
    assert!(frames(
        doc["compositions"][0]["markers"].as_array().unwrap(),
        "section"
    )
    .is_empty());

    // もう一度＝今の拍・小節を置き換える（増えない）・自由は残る
    tx(
        &mut ops,
        json!([{ "op": "beatsToMarkers", "layerId": layer }]),
    );
    let ms2 = markers(&video);
    assert_eq!(frames(&ms2, "beat"), beat);
    assert_eq!(frames(&ms2, "bar"), bar);
    assert_eq!(frames(&ms2, "free"), vec![5]);
    // 置き換えない＝足す
    tx(
        &mut ops,
        json!([{ "op": "beatsToMarkers", "layerId": layer, "replace": false, "sections": false }]),
    );
    assert_eq!(frames(&markers(&video), "beat").len(), beat.len() * 2);

    // 倍速＝間隔は半分（0.5 秒＝15 フレーム → 7〜8 フレーム）
    tx(
        &mut ops,
        json!([{ "op": "setSpeed", "layerId": layer, "percent": 200 }]),
    );
    tx(
        &mut ops,
        json!([{ "op": "beatsToMarkers", "layerId": layer, "sections": false }]),
    );
    let fast = frames(&markers(&video), "beat");
    assert!(
        fast.windows(2)
            .all(|w| (7..=8).contains(&(w[1] - w[0])) || w[1] - w[0] == 15),
        "{fast:?}"
    );
    // 見える範囲を縮める＝外の拍は置かない
    tx(
        &mut ops,
        json!([{ "op": "setSpeed", "layerId": layer, "percent": 100 }, { "op": "updateLayer", "layerId": layer, "patch": { "inFrame": 45, "outFrame": 60 } }]),
    );
    tx(
        &mut ops,
        json!([{ "op": "beatsToMarkers", "layerId": layer, "sections": false }]),
    );
    // 45〜59 フレーム＝素材の 0.5〜0.97 秒（倍速の前に戻す）＝拍は 0.8 秒の 54 だけ。前の 0.3 秒の拍を入り口に寄せない
    let short = markers(&video);
    let mut seen: Vec<i64> = frames(&short, "beat");
    seen.extend(frames(&short, "bar"));
    assert_eq!(seen, vec![54], "{short:?}");

    // 直す（フレームを動かすと並び直す）・ID は変えられない
    tx(
        &mut ops,
        json!([{ "op": "updateMarker", "markerId": free, "patch": { "frame": 400, "kind": "section", "label": "サビ" } }]),
    );
    let ms = markers(&video);
    let last = ms.last().unwrap();
    assert_eq!(
        (
            last["id"].as_str(),
            last["frame"].as_i64(),
            last["kind"].as_str(),
            last["label"].as_str()
        ),
        (
            Some(free.as_str()),
            Some(400),
            Some("section"),
            Some("サビ")
        )
    );
    assert!(ops.call("applyTransaction", &json!({ "project": p, "ops": [{ "op": "updateMarker", "markerId": free, "patch": { "id": "mrk_x" } }] })).is_err());
    // 消す（無い ID があれば何も変えない）
    let before = markers(&video).len();
    assert!(ops.call("applyTransaction", &json!({ "project": p, "ops": [{ "op": "removeMarkers", "markerIds": [free, "mrk_無い"] }] })).is_err());
    assert_eq!(markers(&video).len(), before);
    tx(
        &mut ops,
        json!([{ "op": "removeMarkers", "markerIds": [free] }]),
    );
    assert_eq!(markers(&video).len(), before - 1);
    // 音の素材を指さないレイヤー・形の違う ID は断る
    let j = tx(
        &mut ops,
        json!([{ "op": "addLayer", "layer": { "name": "地", "type": "solid", "solid": { "color": [1, 1, 1, 1] } } }]),
    );
    let solid = j["created"][0]["id"].as_str().unwrap().to_string();
    let e = ops
        .call(
            "applyTransaction",
            &json!({ "project": p, "ops": [{ "op": "beatsToMarkers", "layerId": solid }] }),
        )
        .unwrap_err();
    assert!(
        e.message.contains("音の素材を指すレイヤー"),
        "{}",
        e.message
    );
    assert!(ops.call("applyTransaction", &json!({ "project": p, "ops": [{ "op": "addMarker", "frame": 1, "kind": "free", "id": "x" }] })).is_err());
}
