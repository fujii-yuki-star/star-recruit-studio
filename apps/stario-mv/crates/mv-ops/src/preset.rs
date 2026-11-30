//! 動きのプリセット（MV-0017）＝値ごとのキーフレームか式を名前を付けて保存し、別のレイヤーへ当てる。
//!
//! - 形の正典は `docs/stario_mv_docs/schemas/mv-preset.schema.json`（[`SCHEMA_JSON`]）。読むときも保存するときも検査する。
//! - **位置と回転は差で持ち、当てるレイヤーの今の値に足す**（決定2）。ほかの値はそのまま書く。
//! - 作る（[`build`]）・当てる（[`apply_to_layer`]）は純粋。置き場の読み書きは [`list`]・[`find`]・[`save`]。

use mv_core::eval::value_at;
use mv_core::model::{AnimValue, Animatable};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 形の正典（γ の資料からそのまま埋め込む＝写しを作らない）。
pub const SCHEMA_JSON: &str =
    include_str!("../../../../../docs/stario_mv_docs/schemas/mv-preset.schema.json");
/// この形の版（新しく作るプリセットに書く）。
pub const SCHEMA_VERSION: &str = "0.1.0";
/// `format` の値。
pub const FORMAT: &str = "stario-mv-preset";
/// 利用者の置き場（設定の置き場の下）。
pub const DIR_NAME: &str = "presets";

/// 同梱のプリセット（決定4）。⚠️ `apps/stario-mv/presets/` を足したらここにも足す（検査が数を見る）。
pub const BUILTIN: &[(&str, &str)] = &[
    (
        "fade-in.json",
        include_str!("../../../presets/fade-in.json"),
    ),
    (
        "fade-out.json",
        include_str!("../../../presets/fade-out.json"),
    ),
    ("pop-in.json", include_str!("../../../presets/pop-in.json")),
    (
        "shrink-out.json",
        include_str!("../../../presets/shrink-out.json"),
    ),
    (
        "slide-in-left.json",
        include_str!("../../../presets/slide-in-left.json"),
    ),
    (
        "slide-in-right.json",
        include_str!("../../../presets/slide-in-right.json"),
    ),
    (
        "slide-in-top.json",
        include_str!("../../../presets/slide-in-top.json"),
    ),
    (
        "slide-in-bottom.json",
        include_str!("../../../presets/slide-in-bottom.json"),
    ),
    (
        "spin-in.json",
        include_str!("../../../presets/spin-in.json"),
    ),
    ("shake.json", include_str!("../../../presets/shake.json")),
];

/// 差で当てる値か（位置と回転＝決定2）。
pub fn is_relative_path(path: &str) -> bool {
    matches!(
        path,
        "/transform/position"
            | "/transform/rotation"
            | "/transform/rotationX"
            | "/transform/rotationY"
    )
}

fn validator() -> &'static jsonschema::Validator {
    static V: OnceLock<jsonschema::Validator> = OnceLock::new();
    V.get_or_init(|| {
        let s: Value =
            serde_json::from_str(SCHEMA_JSON).expect("プリセットの形の正典が JSON として読めない");
        jsonschema::draft202012::new(&s).expect("プリセットの形の正典が組み立てられない")
    })
}

/// 形の正典で確かめる。
pub fn check(preset: &Value) -> Result<(), String> {
    let problems: Vec<String> = validator()
        .iter_errors(preset)
        .take(5)
        .map(|e| format!("{}: {e}", e.instance_path))
        .collect();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "プリセットの形が正典（mv-preset.schema.json）と合いません：{}",
            problems.join("／")
        ))
    }
}

fn comps(v: &Value) -> Vec<f64> {
    match v {
        Value::Array(a) => a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect(),
        other => vec![other.as_f64().unwrap_or(0.0)],
    }
}

fn anim_comps(v: &AnimValue) -> Vec<f64> {
    match v {
        AnimValue::Number(n) => vec![*n],
        AnimValue::Vector(v) => v.clone(),
    }
}

/// 数値は1成分なら数・2つ以上なら並びに戻す（`like` の形に合わせる）。
fn shaped(c: Vec<f64>, like_number: bool) -> Value {
    if like_number && c.len() == 1 {
        json!(c[0])
    } else {
        json!(c)
    }
}

/// 6桁で丸める（0.30000000000000004 をファイルに書かない）。
fn r6(x: f64) -> f64 {
    let r = (x * 1e6).round() / 1e6;
    if r == 0.0 {
        0.0 // -0 を書かない
    } else {
        r
    }
}

fn animatable(v: &Value) -> Option<Animatable> {
    serde_json::from_value(v.clone()).ok()
}

/// レイヤーの選んだ値からプリセットを作る（`savePreset`）。
/// `fps`＝そのレイヤーのコンポジションのコマの速さ。`reference`＝差の基準のコマ（無ければ値ごとの最初のキー）。
pub fn build(
    layer: &Value,
    fps: f64,
    paths: &[String],
    name: &str,
    description: Option<&str>,
    reference: Option<i64>,
) -> Result<Value, String> {
    let mut props: Vec<(String, Value)> = Vec::new();
    for path in paths {
        let a = layer
            .pointer(path)
            .filter(|v| v.is_object())
            .ok_or_else(|| {
                format!(
                    "レイヤーに「{path}」の値がありません。inspect で値の道を確かめてください。"
                )
            })?;
        if a.get("keyframes")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty)
            && a.get("expression").is_none()
        {
            return Err(format!(
                "「{path}」は固定値だけで動きがありません。キーフレームか式のある値を選んでください。"
            ));
        }
        props.push((path.clone(), a.clone()));
    }
    // いちばん早いキーを 0 秒にする
    let t0 = props
        .iter()
        .filter_map(|(_, a)| {
            a["keyframes"]
                .as_array()?
                .iter()
                .filter_map(|k| k["frame"].as_i64())
                .min()
        })
        .min()
        .unwrap_or(0);
    let mut out = Vec::new();
    for (path, a) in props {
        if let Some(e) = a.get("expression") {
            // 式は差にしない（そのまま）
            out.push(json!({ "path": path, "expression": e }));
            continue;
        }
        let keys = a["keyframes"].as_array().cloned().unwrap_or_default();
        let relative = is_relative_path(&path);
        let base = if relative {
            let first = keys.first().and_then(|k| k["frame"].as_i64()).unwrap_or(0);
            let an = animatable(&a).ok_or_else(|| format!("「{path}」の値の形が読めません。"))?;
            anim_comps(
                &value_at(&an, reference.unwrap_or(first) as f64)
                    .map_err(|e| format!("「{path}」の値が求められません（{e:?}）。"))?,
            )
        } else {
            Vec::new()
        };
        let mut pk = Vec::new();
        for k in &keys {
            let mut m: Map<String, Value> = k.as_object().cloned().unwrap_or_default();
            let frame = m.remove("frame").and_then(|f| f.as_i64()).unwrap_or(0);
            m.insert("time".into(), json!(r6((frame - t0) as f64 / fps)));
            if relative {
                let v = comps(&k["value"]);
                let d: Vec<f64> = v
                    .iter()
                    .enumerate()
                    .map(|(i, x)| r6(x - base.get(i).copied().unwrap_or(0.0)))
                    .collect();
                m.insert("value".into(), shaped(d, k["value"].is_number()));
            }
            pk.push(Value::Object(m));
        }
        let mut p = json!({ "path": path, "keyframes": pk });
        if relative {
            p["relative"] = json!(true);
        }
        out.push(p);
    }
    let mut preset = json!({
        "schemaVersion": SCHEMA_VERSION, "format": FORMAT, "name": name, "properties": out,
    });
    if let Some(d) = description.filter(|d| !d.is_empty()) {
        preset["description"] = json!(d);
    }
    check(&preset)?;
    Ok(preset)
}

/// プリセットの長さ（秒＝いちばん遅いキー）。
pub fn duration_sec(preset: &Value) -> f64 {
    preset["properties"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p["keyframes"].as_array())
        .flatten()
        .filter_map(|k| k["time"].as_f64())
        .fold(0.0, f64::max)
}

/// 1つのレイヤーにプリセットを当てる（`applyPreset`・純粋）。当てられなかった値は `warnings` に足して飛ばす。
pub fn apply_to_layer(
    layer: &mut Value,
    preset: &Value,
    at: i64,
    fps: f64,
    warnings: &mut Vec<String>,
) {
    let lname = layer["name"].as_str().unwrap_or("").to_string();
    let pname = preset["name"].as_str().unwrap_or("").to_string();
    if layer["locked"].as_bool() == Some(true) {
        warnings.push(format!(
            "「{lname}」は錠がかかっているので、プリセット「{pname}」を当てませんでした。"
        ));
        return;
    }
    for p in preset["properties"].as_array().into_iter().flatten() {
        let path = p["path"].as_str().unwrap_or("");
        let Some(target) = layer.pointer_mut(path).filter(|v| v.is_object()) else {
            warnings.push(format!(
                "「{lname}」には「{path}」の値が無いので、そこは当てませんでした。"
            ));
            continue;
        };
        if let Some(e) = p.get("expression") {
            // 式は置き換える（数値は固定値・キー・式のどれか1つ）
            let m = target.as_object_mut().expect("直前で確かめた");
            m.remove("value");
            m.remove("keyframes");
            m.insert("expression".into(), e.clone());
            continue;
        }
        let cur = animatable(target);
        let cur_value = cur.as_ref().and_then(|a| value_at(a, at as f64).ok());
        let cur_comps = cur_value.as_ref().map(anim_comps);
        let cur_is_number = matches!(cur_value, Some(AnimValue::Number(_)));
        let relative = p["relative"].as_bool() == Some(true);
        if relative && cur_comps.is_none() {
            warnings.push(format!(
                "「{lname}」の「{path}」は式で動いているので、差で当てるプリセットは当てませんでした。"
            ));
            continue;
        }
        let mut dims_note = false;
        let mut new_keys: Vec<Value> = Vec::new();
        for k in p["keyframes"].as_array().into_iter().flatten() {
            let mut m: Map<String, Value> = k.as_object().cloned().unwrap_or_default();
            let time = m.remove("time").and_then(|t| t.as_f64()).unwrap_or(0.0);
            let frame = at + (time * fps).round() as i64;
            let v = comps(&k["value"]);
            let value = match &cur_comps {
                // 差＝今の値の次元に合わせて足す（足りない成分は 0・余る成分は捨てる）
                Some(base) if relative => {
                    if v.len() > base.len() {
                        dims_note = true;
                    }
                    let c: Vec<f64> = base
                        .iter()
                        .enumerate()
                        .map(|(i, b)| b + v.get(i).copied().unwrap_or(0.0))
                        .collect();
                    shaped(c, cur_is_number)
                }
                // そのまま＝次元が違えば今の値で埋める・余りは捨てる
                Some(base) if base.len() != v.len() => {
                    dims_note = true;
                    let c: Vec<f64> = base
                        .iter()
                        .enumerate()
                        .map(|(i, b)| v.get(i).copied().unwrap_or(*b))
                        .collect();
                    shaped(c, cur_is_number)
                }
                _ => k["value"].clone(),
            };
            m.insert("frame".into(), json!(frame));
            m.insert("value".into(), value);
            // 同じコマに丸まったキーは後のものを残す
            if let Some(last) = new_keys.last() {
                if last["frame"].as_i64() == Some(frame) {
                    new_keys.pop();
                    warnings.push(format!(
                        "プリセット「{pname}」の「{path}」のキーが、この動画のコマの速さでは同じコマに重なったので、後のキーを残しました。"
                    ));
                }
            }
            new_keys.push(Value::Object(m));
        }
        if dims_note {
            warnings.push(format!(
                "「{lname}」の「{path}」は次元がプリセットと違うので、今の値に合わせて当てました（足りない成分は今の値・余る成分は捨てた）。"
            ));
        }
        let (Some(first), Some(last)) = (
            new_keys.first().and_then(|k| k["frame"].as_i64()),
            new_keys.last().and_then(|k| k["frame"].as_i64()),
        ) else {
            continue;
        };
        // プリセットが覆う区間の今のキーを消して入れる（外のキーは残す）
        let mut keys: Vec<Value> = target["keyframes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|k| k["frame"].as_i64().is_some_and(|f| f < first || f > last))
            .cloned()
            .collect();
        keys.extend(new_keys);
        keys.sort_by_key(|k| k["frame"].as_i64().unwrap_or(0));
        let m = target.as_object_mut().expect("直前で確かめた");
        m.remove("value");
        m.remove("expression");
        m.insert("keyframes".into(), Value::Array(keys));
    }
}

/// 利用者の置き場。
pub fn user_dir(config: &Path) -> PathBuf {
    config.join(DIR_NAME)
}

/// 名前からファイル名を作る（Windows で使えない字は _）。
pub fn file_name_of(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if "\\/:*?\"<>|".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!("{}.json", s.trim().trim_end_matches('.'))
}

/// 一覧の1つ。
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub preset: Value,
    pub builtin: bool,
    pub file: Option<PathBuf>,
}

/// 同梱と利用者の一覧。読めないファイルは `(ファイル, 理由)` で返す（一覧には出さない）。
pub fn list(config: &Path) -> (Vec<Entry>, Vec<(PathBuf, String)>) {
    let mut out: Vec<Entry> = BUILTIN
        .iter()
        .map(|(f, s)| Entry {
            preset: serde_json::from_str(s)
                .unwrap_or_else(|e| panic!("同梱のプリセット {f} が読めない: {e}")),
            builtin: true,
            file: None,
        })
        .collect();
    let mut broken = Vec::new();
    let mut files: Vec<PathBuf> = fs::read_dir(user_dir(config))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();
    for f in files {
        let read = fs::read_to_string(&f)
            .map_err(|e| e.to_string())
            .and_then(|s| {
                serde_json::from_str::<Value>(&s)
                    .map_err(|e| format!("JSON として読めません（{e}）"))
            })
            .and_then(|v| check(&v).map(|_| v));
        match read {
            Ok(v) if out.iter().any(|e| e.preset["name"] == v["name"]) => broken.push((
                f,
                format!(
                    "名前「{}」が同梱か別のファイルと重なっています。名前を変えてください。",
                    v["name"].as_str().unwrap_or("")
                ),
            )),
            Ok(v) => out.push(Entry {
                preset: v,
                builtin: false,
                file: Some(f),
            }),
            Err(e) => broken.push((f, e)),
        }
    }
    (out, broken)
}

/// 名前で探す。
pub fn find(config: &Path, name: &str) -> Result<Entry, String> {
    let (all, _) = list(config);
    let names: Vec<String> = all
        .iter()
        .filter_map(|e| e.preset["name"].as_str().map(String::from))
        .collect();
    all.into_iter().find(|e| e.preset["name"].as_str() == Some(name)).ok_or_else(|| {
        format!("動きのプリセット「{name}」が見つかりません。listPresets で名前を確かめてください（今あるのは {}）。", names.join("・"))
    })
}

/// 利用者の置き場へ保存する。同梱の名前は断る・同じ名前は `overwrite` が無ければ断る。
pub fn save(config: &Path, preset: &Value, overwrite: bool) -> Result<PathBuf, String> {
    check(preset)?;
    let name = preset["name"].as_str().unwrap_or_default();
    let (all, _) = list(config);
    if let Some(e) = all.iter().find(|e| e.preset["name"].as_str() == Some(name)) {
        if e.builtin {
            return Err(format!(
                "「{name}」は同梱のプリセットの名前なので使えません。別の名前にしてください。"
            ));
        }
        if !overwrite {
            return Err(format!("「{name}」という動きのプリセットはもうあります。上書きするなら overwrite: true を付けてください。"));
        }
    }
    let dir = user_dir(config);
    let path = dir.join(file_name_of(name));
    // 別の名前のプリセットが同じファイル名になるときは断る（黙って消さない）
    if let Ok(s) = fs::read_to_string(&path) {
        let other: Value = serde_json::from_str(&s).unwrap_or(Value::Null);
        if other["name"].as_str() != Some(name) {
            return Err(format!(
                "「{name}」は、ファイル名が別のプリセット（{}）と同じになります。別の名前にしてください。",
                path.display()
            ));
        }
    }
    fs::create_dir_all(&dir)
        .map_err(|e| format!("置き場を作れません（{}・{e}）。", dir.display()))?;
    let mut s = serde_json::to_string_pretty(preset).map_err(|e| e.to_string())?;
    s.push('\n');
    fs::write(&path, s).map_err(|e| format!("保存できません（{}・{e}）。", path.display()))?;
    Ok(path)
}
