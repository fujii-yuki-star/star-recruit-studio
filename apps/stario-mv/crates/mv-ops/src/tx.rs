//! 取引の中の編集を、プロジェクトの JSON（写し）に当てる（純粋＝ファイルに触らない・MV-0005 決定2・3）。
//!
//! ⚠️ ここでは**当てるだけ**。形と中身の検査は呼ぶ側（[`crate::Ops`]）が当てたあとに必ずする。
//! 既定を入れる・参照先を探すなど「意味の単位」の手伝いだけをし、正典の形を二重に決めない。

use mv_core::id::{new_id, IdKind};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// 当てられなかった操作。`index`＝`ops` の何番目か（0 から）。
#[derive(Debug, Clone, PartialEq)]
pub struct OpFailure {
    pub index: usize,
    pub message: String,
}

/// 取引の中の編集の名前（正典＝`mv-operations.json` の `applyTransaction` の `ops`）。⚠️ 一覧と食い違うと検査が落ちる。
pub const TX_OPS: &[&str] = &[
    "addLayer",
    "updateLayer",
    "removeLayer",
    "moveLayer",
    "splitLayer",
    "setParent",
    "precompose",
    "setSpeed",
    "enableTimeRemap",
    "addComposition",
    "updateComposition",
    "removeComposition",
    "updateProject",
    "importAsset",
    "removeAsset",
    "applyPreset",
    "addMarker",
    "updateMarker",
    "removeMarkers",
    "beatsToMarkers",
    "fadeAudio",
    "normalizeLoudness",
];

/// 取り込みの下ごしらえ（[`crate::import`]）が `importAsset` に書き足す、素材の記録の鍵。
/// ⚠️ ここ（純粋）ではファイルを調べない・写さない＝調べた結果だけを受け取る。
pub const RESOLVED_ASSET: &str = "$asset";
/// プリセットの中身（取引の外で名前から読んで `applyPreset` に書き足す＝MV-0017 決定5）。
pub const RESOLVED_PRESET: &str = "$preset";
/// 拍の解析の結果（取引の外で解析して `beatsToMarkers` に書き足す＝MV-0021 決定1）。`{ beats, downbeats, sections }`（素材の秒）。
pub const RESOLVED_BEATS: &str = "$beats";

/// レイヤーの音の大きさを測った結果（取引の外で測って `normalizeLoudness` に書き足す＝MV-0022 決定3）。`{ measuredLufs }`。
pub const RESOLVED_LOUDNESS: &str = "$loudness";
/// フェードの「消えている音量」（dB は 0 にできない・-60 dB は曲の中ではほぼ聞こえない＝MV-0022 決定2）。
pub const FADE_FLOOR_DB: f64 = -60.0;

/// 新しく発行した ID（何番目の操作が、何を作ったか）。
#[derive(Debug, Clone, PartialEq)]
pub struct Created {
    pub index: usize,
    pub kind: &'static str,
    pub id: String,
}

/// `ops` を順に当てる。1つでも当てられなければ、そこで止めて理由を返す（写しは捨てる前提）。
pub fn apply_ops(doc: &mut Value, ops: &[Value]) -> Result<Vec<Created>, OpFailure> {
    apply_ops_warn(doc, ops, &mut Vec::new())
}

/// [`apply_ops`] と同じ。当てられたが知らせたいこと（見た目を保てなかった など）を `warnings` に足す。
pub fn apply_ops_warn(
    doc: &mut Value,
    ops: &[Value],
    warnings: &mut Vec<String>,
) -> Result<Vec<Created>, OpFailure> {
    let mut created = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        let fail = |message: String| OpFailure { index, message };
        let name = op.get("op").and_then(Value::as_str).unwrap_or("");
        match name {
            "addLayer" => {
                let comp_id = comp_id_or_main(doc, op.get("compositionId"));
                let ci = find_comp(doc, &comp_id).ok_or_else(|| {
                    fail(format!(
                        "コンポジション {comp_id} が見つかりません。inspect で ID を確かめてください。"
                    ))
                })?;
                let Some(Value::Object(src)) = op.get("layer") else {
                    return Err(fail(
                        "layer にレイヤーの中身（オブジェクト）を書いてください。".into(),
                    ));
                };
                let mut layer = src.clone();
                let asset = layer
                    .get("assetId")
                    .and_then(Value::as_str)
                    .and_then(|aid| {
                        doc["assets"]
                            .as_array()?
                            .iter()
                            .find(|a| a["id"].as_str() == Some(aid))
                            .cloned()
                    });
                // 入れ子のレイヤー＝中の中心をアンカーに・中の長さ（MV-0011 決定3）
                let nested = layer
                    .get("compositionId")
                    .and_then(Value::as_str)
                    .and_then(|cid| find_comp(doc, cid))
                    .map(|i| doc["compositions"][i].clone());
                let comp = &doc["compositions"][ci];
                if let Some(n) = &nested {
                    fill_nested_defaults(&mut layer, comp, n);
                }
                fill_layer_defaults(&mut layer, comp, asset.as_ref());
                let id = layer["id"].as_str().unwrap_or_default().to_string();
                let layers = comp_layers_mut(doc, ci);
                let at = op
                    .get("index")
                    .and_then(Value::as_u64)
                    .map(|i| i as usize)
                    .unwrap_or(0)
                    .min(layers.len());
                layers.insert(at, Value::Object(layer));
                created.push(Created {
                    index,
                    kind: "layer",
                    id,
                });
            }
            "updateLayer" => {
                let id = str_arg(op, "layerId");
                let (ci, li) = find_layer(doc, id).ok_or_else(|| fail(layer_missing(id)))?;
                let patch = op.get("patch").cloned().unwrap_or(Value::Null);
                forbid_keys(&patch, &["id"], "レイヤーの ID は変えられません。").map_err(&fail)?;
                merge_patch(&mut doc["compositions"][ci]["layers"][li], &patch);
            }
            "removeLayer" => {
                let id = str_arg(op, "layerId");
                let (ci, li) = find_layer(doc, id).ok_or_else(|| fail(layer_missing(id)))?;
                comp_layers_mut(doc, ci).remove(li);
            }
            "moveLayer" => {
                let id = str_arg(op, "layerId");
                let (ci, li) = find_layer(doc, id).ok_or_else(|| fail(layer_missing(id)))?;
                let layers = comp_layers_mut(doc, ci);
                let l = layers.remove(li);
                let at = op
                    .get("index")
                    .and_then(Value::as_u64)
                    .map(|i| i as usize)
                    .unwrap_or(0)
                    .min(layers.len());
                layers.insert(at, l);
            }
            "splitLayer" => {
                // AE の「レイヤーを分割」（MV-0008 決定4）＝元は frame で終わり、写しが frame から始まって元の1つ上に置かれる
                let id = str_arg(op, "layerId");
                let (ci, li) = find_layer(doc, id).ok_or_else(|| fail(layer_missing(id)))?;
                let at = op.get("frame").and_then(Value::as_i64).unwrap_or(-1);
                let orig = &doc["compositions"][ci]["layers"][li];
                let (inf, outf) = (
                    orig["inFrame"].as_i64().unwrap_or(0),
                    orig["outFrame"].as_i64().unwrap_or(0),
                );
                if !(inf < at && at < outf) {
                    return Err(fail(format!(
                        "フレーム {at} はレイヤー {id} の見えている範囲（inFrame {inf}〜outFrame {outf}）の内側ではありません。分けるフレームは inFrame より後・outFrame より前にしてください。"
                    )));
                }
                let new_layer_id = match op.get("id").and_then(Value::as_str) {
                    Some(given) if mv_core::id::is_valid_id(IdKind::Layer, given) => given.to_string(),
                    Some(given) => {
                        return Err(fail(format!(
                            "id「{given}」はレイヤーの ID の形ではありません。newIds（kind: layer）で発行した ID を渡すか、id を省いてください。"
                        )))
                    }
                    None => new_id(IdKind::Layer),
                };
                let mut copy = orig.clone();
                copy["id"] = json!(new_layer_id);
                copy["inFrame"] = json!(at);
                doc["compositions"][ci]["layers"][li]["outFrame"] = json!(at);
                // 0＝最前面＝元の位置に入れると、元は1つ下（奥）へずれる＝写しが元の上
                comp_layers_mut(doc, ci).insert(li, copy);
                created.push(Created {
                    index,
                    kind: "layer",
                    id: new_layer_id,
                });
            }
            "setParent" => {
                // 親を付ける・外す（MV-0010 決定5）。既定は見た目を保つ（AE で親を選んだときと同じ）
                let id = str_arg(op, "layerId");
                let (ci, li) = find_layer(doc, id).ok_or_else(|| fail(layer_missing(id)))?;
                let parent = op
                    .get("parentId")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if let Some(pid) = &parent {
                    if pid == id {
                        return Err(fail("自分自身を親にはできません。".into()));
                    }
                    let layers = doc["compositions"][ci]["layers"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    if !layers.iter().any(|l| l["id"].as_str() == Some(pid)) {
                        return Err(fail(format!(
                            "親のレイヤー {pid} が同じコンポジションに見つかりません（親は同じコンポジションのレイヤーだけ）。"
                        )));
                    }
                    // 親の親をたどって自分に戻るなら循環
                    let mut cur = Some(pid.clone());
                    for _ in 0..=layers.len() {
                        let Some(c) = cur else { break };
                        if c == id {
                            return Err(fail(format!(
                                "{pid} を親にすると、親子が輪になります（{pid} の親をたどると {id} に戻る）。"
                            )));
                        }
                        cur = layers
                            .iter()
                            .find(|l| l["id"].as_str() == Some(c.as_str()))
                            .and_then(|l| l["parentId"].as_str())
                            .map(str::to_string);
                    }
                }
                let keep = op.get("keepAppearance").and_then(Value::as_bool) != Some(false);
                if keep {
                    let frame = op.get("frame").and_then(Value::as_i64).unwrap_or(0);
                    if let Some((patch, warn)) =
                        keep_appearance(&doc["compositions"][ci], id, parent.as_deref(), frame)
                            .map_err(&fail)?
                    {
                        merge_patch(&mut doc["compositions"][ci]["layers"][li], &patch);
                        warnings.extend(warn);
                    } else {
                        warnings.push(format!(
                            "「{}」の位置・大きさ・回転のどれかがキーフレームか式なので、見た目を保たずに親を付け替えました（親の変形がそのまま掛かります）。",
                            doc["compositions"][ci]["layers"][li]["name"].as_str().unwrap_or(id)
                        ));
                    }
                }
                doc["compositions"][ci]["layers"][li]["parentId"] =
                    parent.map_or(Value::Null, Value::String);
            }
            "precompose" => {
                // 選んだレイヤーを新しいコンポジションへ移し、入れ子のレイヤー1つに置き換える（MV-0011 決定5）
                let ids: Vec<String> = op["layerIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect();
                let Some(first) = ids.first() else {
                    return Err(fail(
                        "layerIds に移すレイヤーを1つ以上書いてください。".into(),
                    ));
                };
                let (ci, _) = find_layer(doc, first).ok_or_else(|| fail(layer_missing(first)))?;
                for id in &ids {
                    match find_layer(doc, id) {
                        Some((c, _)) if c == ci => {}
                        Some(_) => {
                            return Err(fail(
                                "プリコンポーズできるのは同じコンポジションのレイヤーだけです。"
                                    .into(),
                            ))
                        }
                        None => return Err(fail(layer_missing(id))),
                    }
                }
                let outer = doc["compositions"][ci].clone();
                let picked: std::collections::HashSet<&str> =
                    ids.iter().map(String::as_str).collect();
                let layers = outer["layers"].as_array().cloned().unwrap_or_default();
                let at = layers
                    .iter()
                    .position(|l| picked.contains(l["id"].as_str().unwrap_or("")))
                    .unwrap_or(0);
                let (mut moved, mut kept): (Vec<Value>, Vec<Value>) = layers
                    .into_iter()
                    .partition(|l| picked.contains(l["id"].as_str().unwrap_or("")));
                // 親子付けが外と中にまたがるときは切る（知らせる＝見た目が変わりうる）
                for l in &mut moved {
                    if let Some(p) = l["parentId"].as_str() {
                        if !picked.contains(p) {
                            warnings.push(format!(
                                "「{}」の親は移さなかったので、親子付けを切りました（見た目が変わることがあります）。",
                                l["name"].as_str().unwrap_or("")
                            ));
                            l["parentId"] = Value::Null;
                        }
                    }
                }
                for l in &mut kept {
                    if l["parentId"].as_str().is_some_and(|p| picked.contains(p)) {
                        warnings.push(format!(
                            "「{}」の親を入れ子へ移したので、親子付けを切りました（見た目が変わることがあります）。",
                            l["name"].as_str().unwrap_or("")
                        ));
                        l["parentId"] = Value::Null;
                    }
                }
                let comp_new_id = match op.get("id").and_then(Value::as_str) {
                    Some(g) if mv_core::id::is_valid_id(IdKind::Composition, g) => g.to_string(),
                    Some(g) => {
                        return Err(fail(format!(
                            "id「{g}」はコンポジションの ID の形ではありません。"
                        )))
                    }
                    None => new_id(IdKind::Composition),
                };
                let name = op.get("name").and_then(Value::as_str).unwrap_or("入れ子");
                let inner = json!({
                    "id": comp_new_id, "name": name,
                    "width": outer["width"], "height": outer["height"], "fps": outer["fps"],
                    "durationFrames": outer["durationFrames"], "background": outer["background"],
                    "markers": [], "layers": moved,
                });
                let mut pre =
                    json!({ "name": name, "type": "precomp", "compositionId": comp_new_id })
                        .as_object()
                        .cloned()
                        .unwrap_or_default();
                if let Some(lid) = op.get("layerId").and_then(Value::as_str) {
                    pre.insert("id".into(), json!(lid));
                }
                fill_nested_defaults(&mut pre, &outer, &inner);
                fill_layer_defaults(&mut pre, &outer, None);
                let pre_id = pre["id"].as_str().unwrap_or_default().to_string();
                kept.insert(at.min(kept.len()), Value::Object(pre));
                doc["compositions"][ci]["layers"] = Value::Array(kept);
                compositions_mut(doc).push(inner);
                created.push(Created {
                    index,
                    kind: "composition",
                    id: comp_new_id,
                });
                created.push(Created {
                    index,
                    kind: "layer",
                    id: pre_id,
                });
            }
            "setSpeed" => {
                // 速度＝見える範囲の始めと終わりの直線のキーフレーム2つ（MV-0012 決定3）
                let id = str_arg(op, "layerId");
                let (ci, li) = find_layer(doc, id).ok_or_else(|| fail(layer_missing(id)))?;
                let percent = op
                    .get("percent")
                    .and_then(Value::as_f64)
                    .filter(|p| p.is_finite() && *p != 0.0)
                    .ok_or_else(|| {
                        fail(
                            "percent に 0 でない数を書いてください（100 で等速・負で逆再生）。"
                                .into(),
                        )
                    })?;
                let (c, l) = timed_layer(&doc["compositions"][ci], id).map_err(&fail)?;
                let fps = f64::from(c.fps.num) / f64::from(c.fps.den);
                let (a, b) = (
                    source_sec_or(&c, &l, l.in_frame).map_err(&fail)?,
                    source_sec_or(&c, &l, l.out_frame).map_err(&fail)?,
                );
                // 見せていた素材の長さを保つ（止まっていたら見える範囲の長さ）
                let span = match (b - a).abs() {
                    s if s > 1e-9 => s,
                    _ => (l.out_frame - l.in_frame) as f64 / fps,
                };
                let n = ((span * fps * 100.0 / percent.abs()).round() as i64).max(1);
                // 逆再生は、見えていた区間の終わりから始める
                let s0 = if percent > 0.0 { a.min(b) } else { a.max(b) };
                let s1 = s0 + n as f64 / fps * percent / 100.0;
                let layer = &mut doc["compositions"][ci]["layers"][li];
                layer["timeRemap"] = remap_keys(l.in_frame, s0, l.in_frame + n, s1);
                layer["outFrame"] = json!(l.in_frame + n);
                if moving_transform(layer) {
                    warnings.push(format!(
                        "「{}」の変形にキーフレームか式があります。速度を変えても、それらの時刻は動きません（AE の時間伸縮と違います）。",
                        l.name
                    ));
                }
            }
            "addMarker" => {
                // マーカーを打つ（MV-0021 決定2）
                let comp_id = comp_id_or_main(doc, op.get("compositionId"));
                let ci = find_comp(doc, &comp_id).ok_or_else(|| fail(comp_missing(&comp_id)))?;
                let id = match op.get("id").and_then(Value::as_str) {
                    Some(g) if mv_core::id::is_valid_id(IdKind::Marker, g) => g.to_string(),
                    Some(g) => {
                        return Err(fail(format!(
                            "マーカーの ID（{g}）の形が違います。newIds（kind: marker）で発行してください。"
                        )))
                    }
                    None => new_id(IdKind::Marker),
                };
                if find_marker(doc, &id).is_some() {
                    return Err(fail(format!("マーカーの ID（{id}）はもう使われています。")));
                }
                let mut m = json!({ "id": id, "frame": op["frame"], "kind": op["kind"] });
                for k in ["label", "durationFrames", "color"] {
                    if let Some(v) = op.get(k) {
                        m[k] = v.clone();
                    }
                }
                push_marker(doc, ci, m);
                created.push(Created {
                    index,
                    kind: "marker",
                    id,
                });
            }
            "updateMarker" => {
                let id = str_arg(op, "markerId");
                let (ci, mi) = find_marker(doc, id).ok_or_else(|| fail(marker_missing(id)))?;
                let patch = op.get("patch").cloned().unwrap_or(Value::Null);
                forbid_keys(&patch, &["id"], "マーカーの ID は変えられません。").map_err(&fail)?;
                merge_patch(&mut doc["compositions"][ci]["markers"][mi], &patch);
                sort_markers(doc, ci);
            }
            "removeMarkers" => {
                let ids: Vec<String> = op["markerIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect();
                for id in &ids {
                    find_marker(doc, id).ok_or_else(|| fail(marker_missing(id)))?;
                }
                for c in compositions_mut(doc) {
                    if let Some(ms) = c["markers"].as_array_mut() {
                        ms.retain(|m| !ids.iter().any(|id| m["id"].as_str() == Some(id)));
                    }
                }
            }
            "beatsToMarkers" => {
                // 拍・小節・区切りの候補をコンポジションのマーカーに（MV-0021 決定1）。解析は取引の外で済んでいる
                let id = str_arg(op, "layerId");
                let (ci, _) = find_layer(doc, id).ok_or_else(|| fail(layer_missing(id)))?;
                let beats = op.get(RESOLVED_BEATS).cloned().ok_or_else(|| {
                    fail("拍の解析の結果がありません（すたりおMV の不具合）。".into())
                })?;
                let (c, l) = timed_layer(&doc["compositions"][ci], id).map_err(&fail)?;
                let secs = |k: &str| -> Vec<f64> {
                    beats[k]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_f64)
                        .collect()
                };
                let frames = |v: &[f64]| -> Result<Vec<i64>, String> {
                    let mut out = Vec::new();
                    for s in v {
                        if let Some(f) = frame_of_source_sec(&c, &l, *s)? {
                            out.push(f);
                        }
                    }
                    Ok(out)
                };
                let beat_frames = frames(&secs("beats")).map_err(&fail)?;
                let bar_frames = frames(&secs("downbeats")).map_err(&fail)?;
                let section_frames = frames(&secs("sections")).map_err(&fail)?;
                if op.get("replace").and_then(Value::as_bool) != Some(false) {
                    if let Some(ms) = doc["compositions"][ci]["markers"].as_array_mut() {
                        ms.retain(|m| m["kind"] != "beat" && m["kind"] != "bar");
                    }
                }
                // 小節の頭は「小節」だけ（同じフレームに拍は重ねない）・番号は 1 から
                for f in beat_frames.iter().filter(|f| !bar_frames.contains(f)) {
                    push_marker(
                        doc,
                        ci,
                        json!({ "id": new_id(IdKind::Marker), "frame": f, "kind": "beat" }),
                    );
                }
                for (n, f) in bar_frames.iter().enumerate() {
                    push_marker(
                        doc,
                        ci,
                        json!({ "id": new_id(IdKind::Marker), "frame": f, "kind": "bar", "label": (n + 1).to_string() }),
                    );
                }
                if op.get("sections").and_then(Value::as_bool) != Some(false) {
                    for f in section_frames {
                        let dup = doc["compositions"][ci]["markers"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|m| m["kind"] == "section" && m["frame"].as_i64() == Some(f));
                        if !dup {
                            push_marker(
                                doc,
                                ci,
                                json!({ "id": new_id(IdKind::Marker), "frame": f, "kind": "section" }),
                            );
                        }
                    }
                }
                if beat_frames.is_empty() {
                    warnings.push(format!(
                        "「{}」の見える範囲に拍がありませんでした（無音・とても静か・見える範囲が短い）。マーカーは置いていません。",
                        l.name
                    ));
                }
                sort_markers(doc, ci);
            }
            "fadeAudio" => {
                // 音のフェード＝音量のキーフレーム（MV-0022 決定2）
                let id = str_arg(op, "layerId");
                let (ci, li) = find_layer(doc, id).ok_or_else(|| fail(layer_missing(id)))?;
                let (_, l) = timed_layer(&doc["compositions"][ci], id).map_err(&fail)?;
                let len = |k: &str| op.get(k).and_then(Value::as_i64);
                let (fin, fout) = (len("inFrames"), len("outFrames"));
                let span = l.out_frame - l.in_frame;
                if fin.is_none() && fout.is_none() {
                    return Err(fail(
                        "inFrames か outFrames のどちらかを渡してください。".into(),
                    ));
                }
                if fin.unwrap_or(0) + fout.unwrap_or(0) > span {
                    return Err(fail(format!(
                        "フェードの長さ（入り {}・終わり {}）が「{}」の見える範囲（{span} コマ）より長いか、入りと終わりが重なります。短くしてください。",
                        fin.unwrap_or(0),
                        fout.unwrap_or(0),
                        l.name
                    )));
                }
                let base = l
                    .audio
                    .as_ref()
                    .map(|a| a.volume_db.clone())
                    .unwrap_or_else(|| mv_core::model::Animatable::number(0.0));
                let at = |f: i64| {
                    mv_core::eval::number_at(&base, f as f64).map_err(|e| {
                        fail(format!(
                            "「{}」の音量を求められません（{e:?}）。音量の値かキーを直してください。",
                            l.name
                        ))
                    })
                };
                // 今のキー（固定値なら無い＝形が両方は許さない）。フェードの範囲の中のキーは消す
                let mut keys: Vec<Value> =
                    serde_json::to_value(base.keyframes.clone().unwrap_or_default())
                        .ok()
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default();
                let mut add: Vec<(i64, f64)> = Vec::new();
                let mut drop: Vec<(i64, i64)> = Vec::new();
                if let Some(n) = fin {
                    let a = l.in_frame + n;
                    add.extend([(l.in_frame, FADE_FLOOR_DB), (a, at(a)?)]);
                    drop.push((l.in_frame, a));
                }
                if let Some(n) = fout {
                    let b = l.out_frame - n;
                    add.extend([(b, at(b)?), (l.out_frame, FADE_FLOOR_DB)]);
                    drop.push((b, l.out_frame));
                }
                keys.retain(|k| {
                    let f = k["frame"].as_i64().unwrap_or(i64::MIN);
                    !drop.iter().any(|(a, b)| (*a..=*b).contains(&f))
                });
                for (f, v) in add {
                    if !keys.iter().any(|k| k["frame"].as_i64() == Some(f)) {
                        keys.push(json!({ "frame": f, "value": v, "interpolation": "linear" }));
                    }
                }
                keys.sort_by_key(|k| k["frame"].as_i64().unwrap_or(0));
                let layer = &mut doc["compositions"][ci]["layers"][li];
                let muted = layer["audio"]["muted"].as_bool().unwrap_or(false);
                layer["audio"] = json!({ "volumeDb": { "keyframes": keys }, "muted": muted });
            }
            "normalizeLoudness" => {
                // レイヤーの音の大きさをそろえる（MV-0022 決定3）。測るのは取引の外
                let id = str_arg(op, "layerId");
                let (ci, li) = find_layer(doc, id).ok_or_else(|| fail(layer_missing(id)))?;
                let measured = op
                    .get(RESOLVED_LOUDNESS)
                    .and_then(|m| m["measuredLufs"].as_f64())
                    .ok_or_else(|| {
                        fail("音の大きさを測った結果がありません（すたりおMV の不具合）。".into())
                    })?;
                if measured <= mv_export::SILENT_LUFS {
                    return Err(fail("このレイヤーの音はほぼ無音なので、そろえられません（大きく上げると雑音だけが大きくなる）。".into()));
                }
                let target = op
                    .get("targetLufs")
                    .and_then(Value::as_f64)
                    .unwrap_or(mv_export::DEFAULT_LOUDNESS.target_lufs);
                let delta = target - measured;
                let layer = &mut doc["compositions"][ci]["layers"][li];
                if !layer["audio"].is_object() {
                    layer["audio"] = json!({ "volumeDb": { "value": 0.0 }, "muted": false });
                }
                let vol = &mut layer["audio"]["volumeDb"];
                // 固定値があれば固定値に（固定値が勝つ）・無ければ全部のキーに同じだけ（動きの形は保つ）
                if let Some(v) = vol.get("value").and_then(Value::as_f64) {
                    vol["value"] = json!(v + delta);
                } else if let Some(ks) = vol.get_mut("keyframes").and_then(Value::as_array_mut) {
                    for k in ks {
                        if let Some(v) = k["value"].as_f64() {
                            k["value"] = json!(v + delta);
                        }
                    }
                } else {
                    vol["value"] = json!(delta);
                }
            }
            "applyPreset" => {
                // 動きのプリセットを今の時刻から当てる（MV-0017 決定3）。中身は取引の外で読んである
                let preset = op.get(RESOLVED_PRESET).cloned().ok_or_else(|| {
                    fail("プリセットの中身がありません（すたりおMV の不具合）。".into())
                })?;
                let at = op.get("atFrame").and_then(Value::as_i64).unwrap_or(0);
                for id in op["layerIds"].as_array().into_iter().flatten() {
                    let id = id.as_str().unwrap_or_default();
                    let (ci, li) = find_layer(doc, id).ok_or_else(|| fail(layer_missing(id)))?;
                    let fps = {
                        let f = &doc["compositions"][ci]["fps"];
                        f["num"].as_f64().unwrap_or(30.0) / f["den"].as_f64().unwrap_or(1.0)
                    };
                    crate::preset::apply_to_layer(
                        &mut doc["compositions"][ci]["layers"][li],
                        &preset,
                        at,
                        fps,
                        warnings,
                    );
                }
            }
            "enableTimeRemap" => {
                // タイムリマップの入り切り（MV-0012 決定3＝AE の「タイムリマップ使用可能」）
                let id = str_arg(op, "layerId");
                let (ci, li) = find_layer(doc, id).ok_or_else(|| fail(layer_missing(id)))?;
                let enabled = op.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                let (c, l) = timed_layer(&doc["compositions"][ci], id).map_err(&fail)?;
                let layer = &mut doc["compositions"][ci]["layers"][li];
                if !enabled {
                    if let Value::Object(m) = layer {
                        m.remove("timeRemap");
                    }
                } else if l.time_remap.is_none() {
                    // 今の見え方のまま＝始めと終わりに、今見せている秒のキーフレーム
                    let a = source_sec_or(&c, &l, l.in_frame).map_err(&fail)?;
                    let b = source_sec_or(&c, &l, l.out_frame).map_err(&fail)?;
                    layer["timeRemap"] = remap_keys(l.in_frame, a, l.out_frame, b);
                }
            }
            "addComposition" => {
                let Some(Value::Object(src)) = op.get("composition") else {
                    return Err(fail(
                        "composition にコンポジションの中身（オブジェクト）を書いてください。"
                            .into(),
                    ));
                };
                let mut c = src.clone();
                forbid_keys(
                    &Value::Object(c.clone()),
                    &["layers"],
                    "レイヤーは addLayer で足してください（addComposition の layers は使えません）。",
                )
                .map_err(&fail)?;
                c.entry("id")
                    .or_insert_with(|| json!(new_id(IdKind::Composition)));
                c.entry("background").or_insert_with(|| json!([0, 0, 0, 1]));
                c.entry("markers").or_insert_with(|| json!([]));
                c.insert("layers".into(), json!([]));
                let id = c["id"].as_str().unwrap_or_default().to_string();
                compositions_mut(doc).push(Value::Object(c));
                created.push(Created {
                    index,
                    kind: "composition",
                    id,
                });
            }
            "updateComposition" => {
                let id = str_arg(op, "compositionId");
                let ci = find_comp(doc, id).ok_or_else(|| fail(comp_missing(id)))?;
                let patch = op.get("patch").cloned().unwrap_or(Value::Null);
                forbid_keys(
                    &patch,
                    &["id", "layers"],
                    "コンポジションの ID と layers は updateComposition では変えられません（レイヤーはレイヤーの操作で）。",
                )
                .map_err(&fail)?;
                merge_patch(&mut doc["compositions"][ci], &patch);
            }
            "removeComposition" => {
                let id = str_arg(op, "compositionId");
                let ci = find_comp(doc, id).ok_or_else(|| fail(comp_missing(id)))?;
                if doc["mainCompositionId"].as_str() == Some(id) {
                    return Err(fail(
                        "書き出しの既定のコンポジションは外せません。先に updateProject で mainCompositionId を別のものにしてください。".into(),
                    ));
                }
                compositions_mut(doc).remove(ci);
            }
            "updateProject" => {
                let patch = op.get("patch").cloned().unwrap_or(Value::Null);
                if let Value::Object(m) = &patch {
                    if let Some(k) = m
                        .keys()
                        .find(|k| !["name", "settings", "mainCompositionId"].contains(&k.as_str()))
                    {
                        return Err(fail(format!(
                            "updateProject で変えられるのは name・settings・mainCompositionId だけです（{k} は変えられません）。"
                        )));
                    }
                }
                merge_patch(doc, &patch);
            }
            "importAsset" => {
                let Some(Value::Object(a)) = op.get(RESOLVED_ASSET) else {
                    return Err(fail(
                        "素材を調べられていません（すたりおMV の不具合）。".into(),
                    ));
                };
                let id = a["id"].as_str().unwrap_or_default().to_string();
                assets_mut(doc).push(Value::Object(a.clone()));
                created.push(Created {
                    index,
                    kind: "asset",
                    id,
                });
            }
            "removeAsset" => {
                let id = str_arg(op, "assetId");
                let i = doc["assets"]
                    .as_array()
                    .and_then(|v| v.iter().position(|a| a["id"].as_str() == Some(id)))
                    .ok_or_else(|| {
                        fail(format!(
                            "素材 {id} が見つかりません。inspect で ID を確かめてください。"
                        ))
                    })?;
                assets_mut(doc).remove(i);
            }
            other => {
                return Err(fail(format!(
                    "「{other}」という編集はありません（使えるのは {}）。",
                    TX_OPS.join("・")
                )))
            }
        }
    }
    Ok(created)
}

/// 見た目を保って親を付け替えるための、子の変形の差分（MV-0010 決定5）。
/// `None`＝子の位置・大きさ・回転が動く（キーフレーム・式）ので保てない。2つ目の値＝知らせること（ゆがみを近い形にした）。
fn keep_appearance(
    comp: &Value,
    id: &str,
    parent: Option<&str>,
    frame: i64,
) -> Result<Option<(Value, Vec<String>)>, String> {
    use mv_core::eval::{apply, invert, mul, world_matrix, IDENTITY};
    let c: mv_core::model::Composition = serde_json::from_value(comp.clone()).map_err(|e| {
        format!("コンポジションが形に入らないので、見た目を保てません（{e}）。keepAppearance: false で付けるか、先に形を直してください。")
    })?;
    let child = c
        .layers
        .iter()
        .find(|l| l.id == id)
        .ok_or_else(|| layer_missing(id))?;
    let t = &child.transform;
    let moving = |a: &mv_core::model::Animatable| a.value.is_none();
    if moving(&t.position) || moving(&t.scale) || moving(&t.rotation) || moving(&t.anchor) {
        return Ok(None);
    }
    let f = frame as f64;
    let world = world_matrix(&c, child, f).map_err(|e| format!("値を求められません（{e:?}）。"))?;
    let p = match parent.and_then(|pid| c.layers.iter().find(|l| l.id == pid)) {
        Some(pl) => {
            world_matrix(&c, pl, f).map_err(|e| format!("値を求められません（{e:?}）。"))?
        }
        None => IDENTITY,
    };
    let inv = invert(p).ok_or(
        "親の大きさが 0 なので、見た目を保てません。keepAppearance: false で付けてください。",
    )?;
    let m = mul(inv, world);
    let anchor = mv_core::eval::vec_at::<2>(&t.anchor, f)
        .map_err(|e| format!("値を求められません（{e:?}）。"))?;
    let (a, b, cc, d) = (m[0], m[1], m[2], m[3]);
    let sx = a.hypot(b);
    if sx < 1e-12 {
        return Err("大きさが 0 なので、見た目を保てません。".into());
    }
    let sy = (a * d - b * cc) / sx;
    let rot = b.atan2(a).to_degrees();
    let pos = apply(m, anchor);
    let mut warn = Vec::new();
    // 2つの軸が直角でない＝ゆがみ（親の大きさが縦横で違い、回転もしている）
    if (a * cc + b * d).abs() > 1e-6 * sx * sy.abs().max(1e-12) {
        warn.push(format!(
            "「{}」は親の縦横の大きさの違いと回転のため、見た目を傾き（ゆがみ）なしには保てません。いちばん近い位置・大きさ・回転にしました。",
            child.name
        ));
    }
    let r = |x: f64| (x * 1e6).round() / 1e6;
    Ok(Some((
        json!({ "transform": {
            "position": { "value": [r(pos[0]), r(pos[1])] },
            "scale": { "value": [r(sx), r(sy)] },
            "rotation": { "value": r(rot) },
        }}),
        warn,
    )))
}

/// JSON Merge Patch（RFC 7386）。
pub fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(p) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let t = target.as_object_mut().expect("直前でオブジェクトにした");
    for (k, v) in p {
        if v.is_null() {
            t.remove(k);
        } else {
            merge_patch(t.entry(k.clone()).or_insert(Value::Null), v);
        }
    }
}

/// 時刻を持つレイヤー（映像・音・入れ子）を形どおりに読む（MV-0012 決定3）。他の種類は断る。
fn timed_layer(
    comp: &Value,
    id: &str,
) -> Result<(mv_core::model::Composition, mv_core::model::Layer), String> {
    use mv_core::model::LayerType;
    let c: mv_core::model::Composition = serde_json::from_value(comp.clone())
        .map_err(|e| format!("コンポジションが形に入らないので、速度を決められません（{e}）。先に形を直してください。"))?;
    let l = c
        .layers
        .iter()
        .find(|l| l.id == id)
        .cloned()
        .ok_or_else(|| layer_missing(id))?;
    if !matches!(
        l.layer_type,
        LayerType::Video | LayerType::Audio | LayerType::Precomp
    ) {
        return Err(format!(
            "「{}」は時刻を持たないレイヤーです。速度・タイムリマップは映像・音・入れ子のレイヤーだけです。",
            l.name
        ));
    }
    Ok((c, l))
}

fn source_sec_or(
    c: &mv_core::model::Composition,
    l: &mv_core::model::Layer,
    frame: i64,
) -> Result<f64, String> {
    mv_core::eval::source_sec(c, l, frame as f64).map_err(|e| {
        format!(
            "「{}」のタイムリマップの値を求められません（{e:?}）。値かキーフレームを書いてください。",
            l.name
        )
    })
}

/// 直線のキーフレーム2つのタイムリマップ。
fn remap_keys(f0: i64, s0: f64, f1: i64, s1: f64) -> Value {
    json!({ "keyframes": [
        { "frame": f0, "value": s0, "interpolation": "linear" },
        { "frame": f1, "value": s1, "interpolation": "linear" },
    ]})
}

/// 変形のどれかがキーフレームか式か。
fn moving_transform(layer: &Value) -> bool {
    layer["transform"].as_object().is_some_and(|t| {
        t.values()
            .any(|a| a.get("keyframes").is_some() || a.get("expression").is_some())
    })
}

/// 入れ子のレイヤーの既定（MV-0011 決定3）＝種類・アンカーは中の中心・長さは中の長さ（外の fps に直す・外の終わりで止める）。
/// ⚠️ [`fill_layer_defaults`] の前に呼ぶ（書かれていない所だけ入れる）。
pub fn fill_nested_defaults(layer: &mut Map<String, Value>, comp: &Value, nested: &Value) {
    layer.entry("type").or_insert(json!("precomp"));
    let fps = |c: &Value| {
        c["fps"]["num"].as_f64().unwrap_or(0.0) / c["fps"]["den"].as_f64().unwrap_or(1.0)
    };
    let comp_dur = comp["durationFrames"].as_i64().unwrap_or(0);
    let start = layer.get("inFrame").and_then(Value::as_i64).unwrap_or(0);
    let nf = fps(nested);
    if nf > 0.0 {
        let secs = nested["durationFrames"].as_f64().unwrap_or(0.0) / nf;
        let len = (secs * fps(comp) - 1e-6).ceil().max(1.0) as i64;
        let out = if start + len <= comp_dur || start >= comp_dur {
            start + len
        } else {
            comp_dur
        };
        layer.entry("outFrame").or_insert(json!(out));
    }
    let (nw, nh) = (
        nested["width"].as_f64().unwrap_or(0.0),
        nested["height"].as_f64().unwrap_or(0.0),
    );
    if let Value::Object(t) = layer
        .entry("transform")
        .or_insert_with(|| Value::Object(Map::new()))
    {
        t.entry("anchor")
            .or_insert(json!({ "value": [nw / 2.0, nh / 2.0] }));
    }
}

/// 新しいレイヤーに、書かれなかった項目の既定を入れる（AE が新しいレイヤーに入れる値に合わせる＝MV-0005 決定2）。
/// 素材を指すレイヤー（`asset`）は、種類を素材から決め、アンカーを素材の中心・長さを素材の長さにする（MV-0006 決定3）。
pub fn fill_layer_defaults(layer: &mut Map<String, Value>, comp: &Value, asset: Option<&Value>) {
    let w = comp["width"].as_f64().unwrap_or(0.0);
    let h = comp["height"].as_f64().unwrap_or(0.0);
    let comp_dur = comp["durationFrames"].as_i64().unwrap_or(0);
    // 始まり（書かれていれば、そこから＝素材をタイムラインの途中へ置く・MV-0008 決定4）
    let start = layer.get("inFrame").and_then(Value::as_i64).unwrap_or(0);
    // 長さ（素材の長さ・無ければコンポジションの終わりまで）
    let mut len: Option<i64> = None;
    let mut asset_center = None;
    if let Some(a) = asset {
        let kind = a["kind"].as_str().unwrap_or_default();
        let ty = match kind {
            "video" | "imageSequence" => "video",
            "audio" => "audio",
            _ => "image",
        };
        layer.entry("type").or_insert(json!(ty));
        let m = &a["meta"];
        if let (Some(aw), Some(ah)) = (m["width"].as_f64(), m["height"].as_f64()) {
            asset_center = Some([aw / 2.0, ah / 2.0]);
        }
        // 素材の長さ（秒）→ コンポジションのコマ数（コンポジションより長ければそこまで）
        let comp_fps =
            comp["fps"]["num"].as_f64().unwrap_or(0.0) / comp["fps"]["den"].as_f64().unwrap_or(1.0);
        let fps_of =
            |f: &Value| f["num"].as_f64().unwrap_or(0.0) / f["den"].as_f64().unwrap_or(1.0);
        let secs = match kind {
            "imageSequence" => m["frameCount"]
                .as_f64()
                .zip(Some(fps_of(&m["fps"])).filter(|f| *f > 0.0))
                .map(|(n, f)| n / f),
            "video" | "audio" => m["durationSec"].as_f64(),
            _ => None,
        };
        if let Some(secs) = secs {
            len = Some((secs * comp_fps - 1e-6).ceil().max(1.0) as i64);
        }
    }
    layer
        .entry("id")
        .or_insert_with(|| json!(new_id(IdKind::Layer)));
    // 終わり＝始まり＋素材の長さ（コンポジションの終わりまで）。素材の長さが無ければコンポジションの終わり。
    // ⚠️ 終わりより後に始めたときは、素材の長さ（無ければ1コマ）だけ見せる＝空の範囲を作らない
    let out = match len {
        Some(n) if start + n <= comp_dur || start >= comp_dur => start + n,
        Some(_) => comp_dur,
        None if start < comp_dur => comp_dur,
        None => start + 1,
    };
    for (k, v) in [
        ("enabled", json!(true)),
        ("locked", json!(false)),
        ("inFrame", json!(start)),
        ("outFrame", json!(out)),
        ("startFrame", json!(start)),
        ("parentId", Value::Null),
        ("blendMode", json!("normal")),
        ("trackMatte", Value::Null),
        ("masks", json!([])),
        ("effects", json!([])),
        ("markers", json!([])),
    ] {
        layer.entry(k).or_insert(v);
    }
    // 単色の大きさ＝書かなければコンポジションと同じ
    if layer.get("type").and_then(Value::as_str) == Some("solid") {
        if let Some(Value::Object(s)) = layer.get_mut("solid") {
            s.entry("width").or_insert(json!(w as u64));
            s.entry("height").or_insert(json!(h as u64));
        }
    }
    let anchor = match layer.get("type").and_then(Value::as_str) {
        Some("solid") => {
            let s = &layer["solid"];
            [
                s["width"].as_f64().unwrap_or(w) / 2.0,
                s["height"].as_f64().unwrap_or(h) / 2.0,
            ]
        }
        _ => asset_center.unwrap_or([0.0, 0.0]),
    };
    let t = layer
        .entry("transform")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Value::Object(t) = t {
        for (k, v) in [
            ("anchor", json!({ "value": anchor })),
            ("position", json!({ "value": [w / 2.0, h / 2.0] })),
            ("scale", json!({ "value": [1, 1] })),
            ("rotation", json!({ "value": 0 })),
            ("opacity", json!({ "value": 1 })),
        ] {
            t.entry(k).or_insert(v);
        }
    }
}

/// 2つのプロジェクトの JSON の差（足した・消した・変わった ID）。
pub fn diff(before: &Value, after: &Value) -> Value {
    let comps = |d: &Value| -> BTreeMap<String, Value> {
        d["compositions"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| {
                let mut c = c.clone();
                // コンポジションの「変わった」＝レイヤー以外の項目か、レイヤーの並び
                let order: Vec<Value> = c["layers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|l| l["id"].clone())
                    .collect();
                c["layers"] = Value::Array(order);
                (c["id"].as_str().unwrap_or_default().to_string(), c)
            })
            .collect()
    };
    let layers = |d: &Value| -> BTreeMap<String, Value> {
        let mut m = BTreeMap::new();
        for c in d["compositions"].as_array().into_iter().flatten() {
            for l in c["layers"].as_array().into_iter().flatten() {
                let mut l = l.clone();
                l["$composition"] = c["id"].clone();
                m.insert(l["id"].as_str().unwrap_or_default().to_string(), l);
            }
        }
        m
    };
    let project_changed = ["name", "settings", "mainCompositionId"]
        .iter()
        .any(|k| before[k] != after[k]);
    let assets = |d: &Value| -> BTreeMap<String, Value> {
        d["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| (a["id"].as_str().unwrap_or_default().to_string(), a.clone()))
            .collect()
    };
    json!({
        "project": project_changed,
        "assets": id_diff(&assets(before), &assets(after)),
        "compositions": id_diff(&comps(before), &comps(after)),
        "layers": id_diff(&layers(before), &layers(after)),
    })
}

fn id_diff(a: &BTreeMap<String, Value>, b: &BTreeMap<String, Value>) -> Value {
    let ka: BTreeSet<&String> = a.keys().collect();
    let kb: BTreeSet<&String> = b.keys().collect();
    json!({
        "added": kb.difference(&ka).collect::<Vec<_>>(),
        "removed": ka.difference(&kb).collect::<Vec<_>>(),
        "changed": ka.intersection(&kb).filter(|k| a[**k] != b[**k]).collect::<Vec<_>>(),
    })
}

fn str_arg<'a>(op: &'a Value, key: &str) -> &'a str {
    op.get(key).and_then(Value::as_str).unwrap_or("")
}

fn layer_missing(id: &str) -> String {
    format!("レイヤー {id} が見つかりません。inspect で ID を確かめてください。")
}

fn marker_missing(id: &str) -> String {
    format!("マーカー {id} が見つかりません。inspect（compositionId）で ID を確かめてください。")
}

/// マーカーの場所（コンポジションの番号・並びの番号）。
fn find_marker(doc: &Value, id: &str) -> Option<(usize, usize)> {
    for (ci, c) in doc["compositions"].as_array()?.iter().enumerate() {
        if let Some(mi) = c["markers"]
            .as_array()
            .and_then(|ms| ms.iter().position(|m| m["id"].as_str() == Some(id)))
        {
            return Some((ci, mi));
        }
    }
    None
}

fn push_marker(doc: &mut Value, ci: usize, m: Value) {
    let c = &mut doc["compositions"][ci];
    if !c["markers"].is_array() {
        c["markers"] = json!([]);
    }
    c["markers"]
        .as_array_mut()
        .expect("直前で並びにした")
        .push(m);
    sort_markers(doc, ci);
}

/// マーカーをフレームの順に（同じフレームは入れた順）。
fn sort_markers(doc: &mut Value, ci: usize) {
    if let Some(ms) = doc["compositions"][ci]["markers"].as_array_mut() {
        ms.sort_by_key(|m| m["frame"].as_i64().unwrap_or(0));
    }
}

/// 素材の秒 `s` を見せるコンポジションのフレーム（見える範囲の中・速度とタイムリマップも＝`source_sec` が `s` をまたぐコマのうち近い方）。無ければ None。
pub fn frame_of_source_sec(
    c: &mv_core::model::Composition,
    l: &mv_core::model::Layer,
    s: f64,
) -> Result<Option<i64>, String> {
    let at = |f: i64| {
        mv_core::eval::source_sec(c, l, f as f64)
            .map_err(|e| format!("「{}」の素材の時刻を求められません（{e:?}）。", l.name))
    };
    let mut prev = at(l.in_frame)?;
    if (prev - s).abs() < 1e-9 {
        return Ok(Some(l.in_frame));
    }
    for f in l.in_frame + 1..l.out_frame {
        let cur = at(f)?;
        if (prev - s) * (cur - s) <= 0.0 {
            return Ok(Some(if (prev - s).abs() <= (cur - s).abs() {
                f - 1
            } else {
                f
            }));
        }
        prev = cur;
    }
    Ok(None)
}

fn comp_missing(id: &str) -> String {
    format!("コンポジション {id} が見つかりません。inspect で ID を確かめてください。")
}

fn forbid_keys(patch: &Value, keys: &[&str], message: &str) -> Result<(), String> {
    match patch {
        Value::Object(m) if keys.iter().any(|k| m.contains_key(*k)) => Err(message.into()),
        Value::Object(_) => Ok(()),
        _ => Err("patch にはオブジェクトを書いてください（JSON Merge Patch）。".into()),
    }
}

fn comp_id_or_main(doc: &Value, given: Option<&Value>) -> String {
    given
        .and_then(Value::as_str)
        .or_else(|| doc["mainCompositionId"].as_str())
        .unwrap_or_default()
        .to_string()
}

fn find_comp(doc: &Value, id: &str) -> Option<usize> {
    doc["compositions"]
        .as_array()?
        .iter()
        .position(|c| c["id"].as_str() == Some(id))
}

fn find_layer(doc: &Value, id: &str) -> Option<(usize, usize)> {
    for (ci, c) in doc["compositions"].as_array()?.iter().enumerate() {
        if let Some(li) = c["layers"]
            .as_array()
            .and_then(|ls| ls.iter().position(|l| l["id"].as_str() == Some(id)))
        {
            return Some((ci, li));
        }
    }
    None
}

fn assets_mut(doc: &mut Value) -> &mut Vec<Value> {
    if !doc["assets"].is_array() {
        doc["assets"] = json!([]);
    }
    doc["assets"].as_array_mut().expect("直前で配列にした")
}

fn compositions_mut(doc: &mut Value) -> &mut Vec<Value> {
    if !doc["compositions"].is_array() {
        doc["compositions"] = json!([]);
    }
    doc["compositions"]
        .as_array_mut()
        .expect("直前で配列にした")
}

fn comp_layers_mut(doc: &mut Value, ci: usize) -> &mut Vec<Value> {
    let c = &mut doc["compositions"][ci];
    if !c["layers"].is_array() {
        c["layers"] = json!([]);
    }
    c["layers"].as_array_mut().expect("直前で配列にした")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_layers() -> Value {
        json!({"compositions": [{"id": "cmp_A", "layers": [
            {"id": "lyr_FRONT", "inFrame": 0, "outFrame": 100, "startFrame": 0},
            {"id": "lyr_X", "inFrame": 10, "outFrame": 50, "startFrame": 5, "name": "x",
             "transform": {"opacity": {"keyframes": [{"frame": 12, "value": 0}]}}}
        ]}]})
    }

    #[test]
    fn splitlayer_は元を今の時刻で終え_写しを元の上に置く() {
        let mut d = two_layers();
        let c = apply_ops(
            &mut d,
            &[json!({"op": "splitLayer", "layerId": "lyr_X", "frame": 30})],
        )
        .unwrap();
        let ls = d["compositions"][0]["layers"].as_array().unwrap();
        assert_eq!(ls.len(), 3);
        assert_eq!(ls[0]["id"], "lyr_FRONT", "ほかのレイヤーの並びは変えない");
        let copy = &ls[1];
        let orig = &ls[2];
        assert_eq!(orig["id"], "lyr_X");
        assert_eq!(
            (orig["inFrame"].as_i64(), orig["outFrame"].as_i64()),
            (Some(10), Some(30))
        );
        assert_eq!(
            (copy["inFrame"].as_i64(), copy["outFrame"].as_i64()),
            (Some(30), Some(50))
        );
        assert_eq!(
            copy["startFrame"], 5,
            "素材の時刻はずらさない＝絵は切れ目でつながる"
        );
        assert_eq!(copy["transform"], orig["transform"], "キーフレームも同じ");
        assert_eq!(copy["name"], "x");
        assert_ne!(copy["id"], orig["id"]);
        assert!(mv_core::id::is_valid_id(
            IdKind::Layer,
            copy["id"].as_str().unwrap()
        ));
        assert_eq!(
            c,
            vec![Created {
                index: 0,
                kind: "layer",
                id: copy["id"].as_str().unwrap().into()
            }]
        );
    }

    #[test]
    fn splitlayer_は範囲の外と端では断り_渡した_id_を使う() {
        for at in [10, 50, 9, 51] {
            let mut d = two_layers();
            let e = apply_ops(
                &mut d,
                &[json!({"op": "splitLayer", "layerId": "lyr_X", "frame": at})],
            )
            .unwrap_err();
            assert!(
                e.message.contains("内側ではありません"),
                "{at}: {}",
                e.message
            );
        }
        let mut d = two_layers();
        let given = new_id(IdKind::Layer);
        apply_ops(
            &mut d,
            &[json!({"op": "splitLayer", "layerId": "lyr_X", "frame": 11, "id": given})],
        )
        .unwrap();
        assert_eq!(d["compositions"][0]["layers"][1]["id"], json!(given));
        let mut d = two_layers();
        let e = apply_ops(
            &mut d,
            &[json!({"op": "splitLayer", "layerId": "lyr_X", "frame": 11, "id": "bad"})],
        )
        .unwrap_err();
        assert!(e.message.contains("ID の形ではありません"));
        let e = apply_ops(
            &mut d,
            &[json!({"op": "splitLayer", "layerId": "lyr_NONE", "frame": 11})],
        )
        .unwrap_err();
        assert!(e.message.contains("見つかりません"));
    }

    #[test]
    fn merge_patch_は_rfc7386_どおり() {
        let mut t = json!({"a": 1, "b": {"c": 2, "d": 3}, "e": [1, 2]});
        merge_patch(
            &mut t,
            &json!({"a": null, "b": {"c": 9}, "e": [3], "f": {"g": 1}}),
        );
        assert_eq!(t, json!({"b": {"c": 9, "d": 3}, "e": [3], "f": {"g": 1}}));
        // オブジェクトでない所へオブジェクトを当てると、置き換えてから当てる
        let mut t = json!({"a": 1});
        merge_patch(&mut t, &json!({"a": {"b": null, "c": 1}}));
        assert_eq!(t, json!({"a": {"c": 1}}));
    }

    #[test]
    fn 既定は書かれていない項目にだけ入る() {
        let comp = json!({"width": 1280, "height": 720, "durationFrames": 60});
        let mut l =
            json!({"name": "x", "type": "solid", "solid": {"color": [1,0,0,1]}, "locked": true,
            "transform": {"opacity": {"value": 0.5}}})
            .as_object()
            .unwrap()
            .clone();
        fill_layer_defaults(&mut l, &comp, None);
        assert_eq!(l["locked"], json!(true), "書いた値は残す");
        assert_eq!(l["enabled"], json!(true));
        assert_eq!(l["outFrame"], json!(60));
        assert_eq!(l["solid"]["width"], json!(1280));
        assert_eq!(l["solid"]["height"], json!(720));
        assert_eq!(l["transform"]["anchor"], json!({"value": [640.0, 360.0]}));
        assert_eq!(l["transform"]["position"], json!({"value": [640.0, 360.0]}));
        assert_eq!(l["transform"]["opacity"], json!({"value": 0.5}));
        assert!(mv_core::id::is_valid_id(
            IdKind::Layer,
            l["id"].as_str().unwrap()
        ));
        // 文字のアンカーは (0,0)
        let mut t = json!({"name": "t", "type": "text"})
            .as_object()
            .unwrap()
            .clone();
        fill_layer_defaults(&mut t, &comp, None);
        assert_eq!(t["transform"]["anchor"], json!({"value": [0.0, 0.0]}));
        // 素材を指すレイヤー＝種類は素材から・アンカーは素材の中心・長さは素材の長さ
        let comp = json!({"width": 1280, "height": 720, "durationFrames": 300, "fps": {"num": 30, "den": 1}});
        let video = json!({"id": "ast_X", "kind": "video", "meta": {"width": 640, "height": 360, "durationSec": 2.5}});
        let mut v = json!({"name": "v", "assetId": "ast_X"})
            .as_object()
            .unwrap()
            .clone();
        fill_layer_defaults(&mut v, &comp, Some(&video));
        assert_eq!(v["type"], "video");
        assert_eq!(v["outFrame"], json!(75));
        assert_eq!(v["transform"]["anchor"], json!({"value": [320.0, 180.0]}));
        let seq = json!({"id": "ast_S", "kind": "imageSequence", "meta": {"width": 10, "height": 10, "frameCount": 48, "fps": {"num": 24, "den": 1}}});
        let mut q = json!({"name": "q", "assetId": "ast_S"})
            .as_object()
            .unwrap()
            .clone();
        fill_layer_defaults(&mut q, &comp, Some(&seq));
        assert_eq!(
            q["outFrame"],
            json!(60),
            "48 コマ÷24fps＝2 秒＝30fps で 60 コマ"
        );
        let long = json!({"id": "ast_A", "kind": "audio", "meta": {"durationSec": 600.0}});
        let mut a = json!({"name": "a", "assetId": "ast_A"})
            .as_object()
            .unwrap()
            .clone();
        fill_layer_defaults(&mut a, &comp, Some(&long));
        assert_eq!(a["type"], "audio");
        assert_eq!(
            a["outFrame"],
            json!(300),
            "コンポジションより長ければそこまで"
        );
        // 途中から始める＝終わりと素材の時刻 0 もそこから（コンポジションの終わりで止める）
        let mut late = json!({"name": "v", "assetId": "ast_X", "inFrame": 100})
            .as_object()
            .unwrap()
            .clone();
        fill_layer_defaults(&mut late, &comp, Some(&video));
        assert_eq!(
            (
                late["inFrame"].as_i64(),
                late["outFrame"].as_i64(),
                late["startFrame"].as_i64()
            ),
            (Some(100), Some(175), Some(100))
        );
        let mut end = json!({"name": "v", "assetId": "ast_X", "inFrame": 260})
            .as_object()
            .unwrap()
            .clone();
        fill_layer_defaults(&mut end, &comp, Some(&video));
        assert_eq!(
            end["outFrame"],
            json!(300),
            "コンポジションの終わりで止める"
        );
        let mut past = json!({"name": "v", "assetId": "ast_X", "inFrame": 320})
            .as_object()
            .unwrap()
            .clone();
        fill_layer_defaults(&mut past, &comp, Some(&video));
        assert_eq!(
            past["outFrame"],
            json!(395),
            "終わりより後なら素材の長さだけ（空にしない）"
        );
        let mut solid_late =
            json!({"name": "s", "type": "solid", "solid": {"color": [1,0,0,1]}, "inFrame": 50})
                .as_object()
                .unwrap()
                .clone();
        fill_layer_defaults(&mut solid_late, &comp, None);
        assert_eq!(
            solid_late["outFrame"],
            json!(300),
            "素材の無いものはコンポジションの終わりまで"
        );
        let img = json!({"id": "ast_I", "kind": "svg", "meta": {"width": 100, "height": 50}});
        let mut i = json!({"name": "i", "assetId": "ast_I", "type": "image"})
            .as_object()
            .unwrap()
            .clone();
        fill_layer_defaults(&mut i, &comp, Some(&img));
        assert_eq!(i["outFrame"], json!(300), "画像はコンポジションの全体");
        assert_eq!(t["transform"]["anchor"], json!({"value": [0.0, 0.0]}));
    }
}
