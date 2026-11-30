//! 動きのプリセット（MV-0017）の検査。作る・当てる（純粋）・置き場・AI のコマンドで通し。

use mv_ops::preset::{self, apply_to_layer, build, BUILTIN};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

fn layer(transform: Value) -> Value {
    json!({ "id": "lyr_x", "name": "赤", "type": "solid", "transform": transform })
}

fn rest() -> Value {
    json!({
        "anchor": { "value": [0, 0] }, "position": { "value": [500, 300] }, "scale": { "value": [1, 1] },
        "rotation": { "value": 10 }, "opacity": { "value": 1 },
    })
}

#[test]
fn 同梱のプリセットは全部正典の形で名前が重ならない() {
    let files: Vec<String> = fs::read_dir(repo().join("apps/stario-mv/presets"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(files.len(), BUILTIN.len(), "presets/ と BUILTIN の数が違う");
    assert_eq!(BUILTIN.len(), 10);
    let mut names = Vec::new();
    for (f, s) in BUILTIN {
        assert!(files.contains(&f.to_string()), "{f} が presets/ に無い");
        let v: Value = serde_json::from_str(s).unwrap();
        preset::check(&v).unwrap_or_else(|e| panic!("{f}: {e}"));
        // 差で当てるのは位置と回転だけ（決定2）
        for p in v["properties"].as_array().unwrap() {
            let path = p["path"].as_str().unwrap();
            assert_eq!(
                p["relative"].as_bool() == Some(true),
                preset::is_relative_path(path),
                "{f} の {path}"
            );
        }
        names.push(v["name"].as_str().unwrap().to_string());
    }
    names.sort();
    names.dedup();
    assert_eq!(names.len(), BUILTIN.len(), "同梱の名前が重なっている");
}

#[test]
fn 作る_時刻は秒で最初を0に_位置は基準からの差_固定値だけは断る() {
    let l = layer(json!({
        "position": { "keyframes": [
            { "frame": 30, "value": [100, 300], "interpolation": "bezier", "easeOut": [0.3, 1], "spatialOut": [10, 0] },
            { "frame": 48, "value": [500, 300], "interpolation": "linear" },
        ]},
        "opacity": { "keyframes": [
            { "frame": 36, "value": 0, "interpolation": "linear" }, { "frame": 45, "value": 1, "interpolation": "linear" },
        ]},
        "rotation": { "value": 0 },
        "scale": { "expression": { "language": "js", "source": "[1,1]" } },
    }));
    let paths: Vec<String> = [
        "/transform/position",
        "/transform/opacity",
        "/transform/scale",
    ]
    .map(String::from)
    .to_vec();
    // 基準＝止まった所（48）
    let p = build(&l, 30.0, &paths, "すべり", Some("説明"), Some(48)).unwrap();
    let pos = &p["properties"][0];
    assert_eq!(pos["relative"], true);
    assert_eq!(pos["keyframes"][0]["time"], 0.0);
    assert_eq!(pos["keyframes"][1]["time"], 0.6);
    assert_eq!(pos["keyframes"][0]["value"], json!([-400.0, 0.0]));
    assert_eq!(pos["keyframes"][1]["value"], json!([0.0, 0.0]));
    assert_eq!(
        pos["keyframes"][0]["spatialOut"],
        json!([10, 0]),
        "取っ手はそのまま"
    );
    assert!(pos["keyframes"][0].get("frame").is_none());
    let op = &p["properties"][1];
    assert!(op.get("relative").is_none(), "不透明度は差にしない");
    assert_eq!(
        op["keyframes"][0]["time"], 0.2,
        "いちばん早いキー（30）から数える"
    );
    assert_eq!(op["keyframes"][0]["value"], 0);
    assert_eq!(p["properties"][2]["expression"]["source"], "[1,1]");
    assert_eq!(p["description"], "説明");
    // 基準を省くと最初のキー
    let q = build(&l, 30.0, &paths[..1], "すべり", None, None).unwrap();
    assert_eq!(
        q["properties"][0]["keyframes"][0]["value"],
        json!([0.0, 0.0])
    );
    assert_eq!(
        q["properties"][0]["keyframes"][1]["value"],
        json!([400.0, 0.0])
    );
    // 固定値だけ・無い値は断る
    assert!(
        build(&l, 30.0, &["/transform/rotation".into()], "x", None, None)
            .unwrap_err()
            .contains("固定値")
    );
    assert!(build(&l, 30.0, &["/transform/zzz".into()], "x", None, None)
        .unwrap_err()
        .contains("ありません"));
}

#[test]
fn 当てる_位置は今の値に足し_ほかはそのまま_区間の中の今のキーだけ消す() {
    let slide: Value = serde_json::from_str(
        BUILTIN
            .iter()
            .find(|(f, _)| *f == "slide-in-left.json")
            .unwrap()
            .1,
    )
    .unwrap();
    let mut l = layer(rest());
    let mut w = Vec::new();
    apply_to_layer(&mut l, &slide, 10, 30.0, &mut w);
    assert!(w.is_empty(), "{w:?}");
    let ks = l["transform"]["position"]["keyframes"].as_array().unwrap();
    assert_eq!(ks.len(), 2);
    assert_eq!(ks[0]["frame"], 10);
    assert_eq!(ks[1]["frame"], 28);
    assert_eq!(
        ks[0]["value"],
        json!([100.0, 300.0]),
        "今いる所（500,300）の 400 左から"
    );
    assert_eq!(ks[1]["value"], json!([500.0, 300.0]));
    assert!(
        l["transform"]["position"].get("value").is_none(),
        "固定値はキーフレームに変わる"
    );
    assert_eq!(ks[0]["easeOut"], json!([0.33, 1]));

    // 不透明度はそのまま・区間の外のキーは残し、中のキーは消す
    let fade: Value = serde_json::from_str(
        BUILTIN
            .iter()
            .find(|(f, _)| *f == "fade-in.json")
            .unwrap()
            .1,
    )
    .unwrap();
    let mut l = layer(json!({ "opacity": { "keyframes": [
        { "frame": 0, "value": 0.5, "interpolation": "linear" },
        { "frame": 12, "value": 0.2, "interpolation": "linear" },
        { "frame": 40, "value": 0.7, "interpolation": "linear" },
    ]}}));
    apply_to_layer(&mut l, &fade, 10, 30.0, &mut w);
    let frames: Vec<i64> = l["transform"]["opacity"]["keyframes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["frame"].as_i64().unwrap())
        .collect();
    assert_eq!(frames, vec![0, 10, 25, 40]);
    let vals: Vec<f64> = l["transform"]["opacity"]["keyframes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["value"].as_f64().unwrap())
        .collect();
    assert_eq!(vals, vec![0.5, 0.0, 1.0, 0.7]);
    assert!(w.is_empty(), "{w:?}");
}

#[test]
fn 当てる_回転は今の値に足す_コマの速さで丸める() {
    let shake: Value =
        serde_json::from_str(BUILTIN.iter().find(|(f, _)| *f == "shake.json").unwrap().1).unwrap();
    let mut l = layer(rest());
    let mut w = Vec::new();
    apply_to_layer(&mut l, &shake, 0, 60.0, &mut w);
    let ks = l["transform"]["rotation"]["keyframes"].as_array().unwrap();
    let frames: Vec<i64> = ks.iter().map(|k| k["frame"].as_i64().unwrap()).collect();
    assert_eq!(
        frames,
        vec![0, 6, 12, 18, 24, 30, 36],
        "0.1 秒ごと＝60fps で 6 コマ"
    );
    assert_eq!(
        ks[1]["value"],
        json!(18.0),
        "今の 10° に 8° を足す（数のまま）"
    );
    assert_eq!(ks[6]["value"], json!(10.0));
    // 遅い動画では同じコマに重なる＝後のキーを残して知らせる
    let mut l = layer(rest());
    apply_to_layer(&mut l, &shake, 0, 5.0, &mut w);
    let n = l["transform"]["rotation"]["keyframes"]
        .as_array()
        .unwrap()
        .len();
    assert!(n < 7, "{n}");
    assert!(w.iter().any(|m| m.contains("同じコマ")), "{w:?}");
}

#[test]
fn 当てる_無い値_錠_次元の違い_式で動く値は飛ばして知らせる() {
    let pop: Value =
        serde_json::from_str(BUILTIN.iter().find(|(f, _)| *f == "pop-in.json").unwrap().1).unwrap();
    // 大きさの値が無い（不透明度だけ当たる）
    let mut l = layer(json!({ "opacity": { "value": 1 } }));
    let mut w = Vec::new();
    apply_to_layer(&mut l, &pop, 0, 30.0, &mut w);
    assert!(w.iter().any(|m| m.contains("/transform/scale")), "{w:?}");
    assert!(l["transform"]["opacity"]["keyframes"].is_array());
    // 錠
    let mut l = layer(rest());
    l["locked"] = json!(true);
    let before = l.clone();
    let mut w = Vec::new();
    apply_to_layer(&mut l, &pop, 0, 30.0, &mut w);
    assert_eq!(l, before);
    assert!(w[0].contains("錠"));
    // 3D の大きさに 2D のプリセット＝足りない成分は今の値
    let mut l = layer(json!({ "scale": { "value": [1, 1, 2] }, "opacity": { "value": 1 } }));
    let mut w = Vec::new();
    apply_to_layer(&mut l, &pop, 0, 30.0, &mut w);
    assert_eq!(
        l["transform"]["scale"]["keyframes"][0]["value"],
        json!([0.0, 0.0, 2.0])
    );
    assert!(w.iter().any(|m| m.contains("次元")), "{w:?}");
    // 3D の位置に 2D の差＝z はそのまま（知らせない）
    let slide: Value = serde_json::from_str(
        BUILTIN
            .iter()
            .find(|(f, _)| *f == "slide-in-top.json")
            .unwrap()
            .1,
    )
    .unwrap();
    let mut l = layer(json!({ "position": { "value": [1, 2, 3] } }));
    let mut w = Vec::new();
    apply_to_layer(&mut l, &slide, 0, 30.0, &mut w);
    assert_eq!(
        l["transform"]["position"]["keyframes"][0]["value"],
        json!([1.0, -298.0, 3.0])
    );
    assert!(w.is_empty(), "{w:?}");
    // 式で動く位置に差のプリセット＝当てない
    let mut l =
        layer(json!({ "position": { "expression": { "language": "js", "source": "[0,0]" } } }));
    let mut w = Vec::new();
    apply_to_layer(&mut l, &slide, 0, 30.0, &mut w);
    assert!(l["transform"]["position"].get("keyframes").is_none());
    assert!(w[0].contains("式"), "{w:?}");
    // 式のプリセットは置き換える
    let ex = json!({ "name": "式", "properties": [{ "path": "/transform/opacity", "expression": { "language": "js", "source": "0.5" } }] });
    let mut l = layer(rest());
    apply_to_layer(&mut l, &ex, 0, 30.0, &mut Vec::new());
    assert_eq!(
        l["transform"]["opacity"],
        json!({ "expression": { "language": "js", "source": "0.5" } })
    );
}

#[test]
fn 置き場_保存して一覧に出る_同梱と同じ名前と重ねがきは断る_壊れたファイルは別に返す() {
    let d = tempfile::tempdir().unwrap();
    let cfg = d.path();
    let l = layer(json!({ "opacity": { "keyframes": [
        { "frame": 0, "value": 0, "interpolation": "linear" }, { "frame": 15, "value": 1, "interpolation": "linear" },
    ]}}));
    let p = build(
        &l,
        30.0,
        &["/transform/opacity".into()],
        "私の: フェード?",
        None,
        None,
    )
    .unwrap();
    let f = preset::save(cfg, &p, false).unwrap();
    assert_eq!(f.file_name().unwrap(), "私の_ フェード_.json");
    assert!(preset::save(cfg, &p, false)
        .unwrap_err()
        .contains("もうあります"));
    preset::save(cfg, &p, true).unwrap();
    let mut same = p.clone();
    same["name"] = json!("フェードイン");
    assert!(preset::save(cfg, &same, true).unwrap_err().contains("同梱"));
    // ファイル名が同じになる別の名前
    let mut other = p.clone();
    other["name"] = json!("私の* フェード?");
    assert!(preset::save(cfg, &other, true)
        .unwrap_err()
        .contains("ファイル名"));
    fs::write(preset::user_dir(cfg).join("壊れ.json"), "{").unwrap();
    let (all, broken) = preset::list(cfg);
    assert_eq!(all.len(), BUILTIN.len() + 1);
    assert!(!all.last().unwrap().builtin);
    assert_eq!(broken.len(), 1);
    assert!(preset::find(cfg, "私の: フェード?").is_ok());
    assert!(preset::find(cfg, "無い")
        .unwrap_err()
        .contains("listPresets"));
    assert!((preset::duration_sec(&p) - 0.5).abs() < 1e-9);
}

/// AI のコマンドで：一覧 → 保存 → 当てる（取引）→ 元に戻す。
#[test]
fn コマンドで一覧と保存と当てる() {
    let root = tempfile::tempdir().unwrap();
    let cfg = root.path().join("cfg");
    let video = root.path().join("video");
    fs::create_dir_all(&video).unwrap();
    fs::copy(
        repo().join("docs/stario_mv_docs/schemas/examples/minimal.json"),
        video.join("project.json"),
    )
    .unwrap();
    let bin = env!("CARGO_BIN_EXE_stario-mv-ai");
    let run = |name: &str, args: Value| -> (Option<i32>, Value) {
        let o = std::process::Command::new(bin)
            .args(["call", name, &args.to_string()])
            .env("STARIO_MV_CONFIG_DIR", &cfg)
            .output()
            .unwrap();
        (
            o.status.code(),
            serde_json::from_slice(&o.stdout).unwrap_or(Value::Null),
        )
    };
    let v = video.display().to_string();
    let (code, j) = run("listPresets", json!({}));
    assert_eq!(code, Some(0), "{j}");
    assert_eq!(j["presets"].as_array().unwrap().len(), BUILTIN.len());
    assert!(
        j["presets"][0].get("preset").is_none(),
        "full が無ければ中身は返さない"
    );
    // 見出しの位置（0→20）から保存
    let (code, j) = run(
        "savePreset",
        json!({ "project": v, "layerId": "lyr_01JDQ0000000000000000000Y1", "properties": ["/transform/position"], "name": "浮く", "referenceFrame": 20 }),
    );
    assert_eq!(code, Some(0), "{j}");
    assert_eq!(
        j["preset"]["properties"][0]["keyframes"][0]["value"],
        json!([0.0, 60.0])
    );
    let (_, j) = run("listPresets", json!({ "full": true }));
    assert_eq!(j["presets"].as_array().unwrap().len(), BUILTIN.len() + 1);
    assert!(j["presets"][BUILTIN.len()]["preset"].is_object());
    // 背景（960,540・固定値）に、今のコマ 30 から当てる
    let (code, j) = run(
        "applyTransaction",
        json!({ "project": v, "ops": [
            { "op": "applyPreset", "layerIds": ["lyr_01JDQ0000000000000000000Y2"], "preset": "浮く", "atFrame": 30 },
        ]}),
    );
    assert_eq!(code, Some(0), "{j}");
    assert_eq!(j["applied"], true, "{j}");
    let doc: Value =
        serde_json::from_str(&fs::read_to_string(video.join("project.json")).unwrap()).unwrap();
    let ks = &doc["compositions"][0]["layers"][1]["transform"]["position"]["keyframes"];
    assert_eq!(ks[0]["frame"], 30);
    assert_eq!(ks[0]["value"], json!([960.0, 600.0]));
    assert_eq!(ks[1]["frame"], 50);
    assert_eq!(ks[1]["value"], json!([960.0, 540.0]));
    assert_eq!(j["history"]["undo"], "AI：動きのプリセット", "{j}");
    // 無い名前は何も変えずに断る
    let (code, j) = run(
        "applyTransaction",
        json!({ "project": v, "ops": [
            { "op": "applyPreset", "layerIds": ["lyr_01JDQ0000000000000000000Y2"], "preset": "無い", "atFrame": 0 },
        ]}),
    );
    assert_eq!(code, Some(1));
    assert!(j.to_string().contains("listPresets"), "{j}");
    // 同梱の名前では保存できない
    let (code, j) = run(
        "savePreset",
        json!({ "project": v, "layerId": "lyr_01JDQ0000000000000000000Y1", "properties": ["/transform/position"], "name": "ゆれる" }),
    );
    assert_eq!(code, Some(1), "{j}");
}

#[test]
fn 差の次元が多いと知らせる_同梱と同じ名前のファイルと形の合わないファイルは一覧に出さない() {
    // 2D の位置に 3D の差＝z は捨てて知らせる
    let p3 = json!({ "name": "奥へ", "properties": [{ "path": "/transform/position", "relative": true, "keyframes": [
        { "time": 0, "value": [0, 0, 100], "interpolation": "linear" }, { "time": 1, "value": [0, 0, 0], "interpolation": "linear" },
    ]}]});
    let mut l = layer(rest());
    let mut w = Vec::new();
    apply_to_layer(&mut l, &p3, 0, 30.0, &mut w);
    assert_eq!(
        l["transform"]["position"]["keyframes"][0]["value"],
        json!([500.0, 300.0])
    );
    assert!(w.iter().any(|m| m.contains("次元")), "{w:?}");
    let d = tempfile::tempdir().unwrap();
    let dir = preset::user_dir(d.path());
    fs::create_dir_all(&dir).unwrap();
    let mut same: Value = serde_json::from_str(BUILTIN[0].1).unwrap();
    fs::write(dir.join("a.json"), same.to_string()).unwrap();
    same.as_object_mut().unwrap().remove("name");
    fs::write(dir.join("b.json"), same.to_string()).unwrap();
    let (all, broken) = preset::list(d.path());
    assert_eq!(all.len(), BUILTIN.len());
    assert_eq!(broken.len(), 2, "{broken:?}");
    assert!(broken[0].1.contains("重なって"), "{broken:?}");
    assert!(broken[1].1.contains("正典"), "{broken:?}");
}

#[test]
fn 基準を省くと最初のキー_キーが負のコマから始まっても() {
    // 最初のキーが 0 より前＝「0 のコマの値」とは違う値になる
    let l = layer(json!({ "position": { "keyframes": [
        { "frame": -10, "value": [0, 0], "interpolation": "linear" },
        { "frame": 10, "value": [200, 0], "interpolation": "linear" },
    ]}}));
    let p = build(&l, 10.0, &["/transform/position".into()], "負", None, None).unwrap();
    assert_eq!(
        p["properties"][0]["keyframes"][0]["value"],
        json!([0.0, 0.0])
    );
    assert_eq!(
        p["properties"][0]["keyframes"][1]["value"],
        json!([200.0, 0.0])
    );
    assert_eq!(p["properties"][0]["keyframes"][1]["time"], 2.0);
}
