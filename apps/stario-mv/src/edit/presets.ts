// 動きのプリセット（MV-0017 ⑧-2）の画面の純粋な関数＝一覧を絞る・保存する値を決める・当てる取引を作る。
// ⚠️ 作る・当てる計算は Rust（`mv-ops::preset`）＝外部 AI と同じ道。ここは何を渡すかを決めるだけ。
import type { PresetInfo } from "./api";
import { propRowsFor, type KeyRef } from "./keyframes";
import { animAt, hasExpression, isAnimated } from "./props";
import type { Composition, Op } from "./types";

/** 一覧を言葉で絞る（名前と説明・大文字小文字を問わない）。空なら全部。 */
export function filterPresets(
  list: readonly PresetInfo[],
  query: string,
): PresetInfo[] {
  const q = query.trim().toLowerCase();
  if (!q) return [...list];
  return list.filter(
    (p) =>
      p.name.toLowerCase().includes(q) ||
      (p.description ?? "").toLowerCase().includes(q),
  );
}

/** 保存する値（どのレイヤーの・どの値か）か、保存できない理由。 */
export type PresetSource =
  { layerId: string; paths: string[] } | { error: string };

/**
 * 保存する値を決める（AE と同じ＝選んだ値を保存）。
 * キーを選んでいれば、そのキーの値だけ（1つのレイヤーに限る）。選んでいなければ、選んだレイヤー1つの動いている値全部。
 */
export function presetSource(
  comp: Composition,
  keys: readonly KeyRef[],
  selected: ReadonlySet<string>,
): PresetSource {
  if (keys.length > 0) {
    const layers = new Set(keys.map((k) => k.layerId));
    if (layers.size > 1)
      return {
        error:
          "保存できるのは1つのレイヤーの動きです。キーを1つのレイヤーにしぼってください。",
      };
    const paths: string[] = [];
    for (const k of keys) if (!paths.includes(k.path)) paths.push(k.path);
    return { layerId: keys[0].layerId, paths };
  }
  const ls = comp.layers.filter((l) => selected.has(l.id));
  if (ls.length !== 1)
    return {
      error:
        "動きを保存するレイヤーを1つ選んでください（キーを選べば、その値だけを保存します）。",
    };
  const l = ls[0];
  const paths = propRowsFor(l, "all").filter((p) => {
    const a = animAt(l, p);
    return isAnimated(a) || hasExpression(a);
  });
  if (paths.length === 0)
    return { error: `「${l.name}」には動き（キーフレームか式）がありません。` };
  return { layerId: l.id, paths };
}

/** 選んだレイヤー（重なりの順）に、今の時刻から当てる取引。錠は Rust が飛ばして知らせる。選んでいなければ空。 */
export function applyPresetOps(
  comp: Composition,
  selected: ReadonlySet<string>,
  name: string,
  frame: number,
): Op[] {
  const layerIds = comp.layers
    .filter((l) => selected.has(l.id))
    .map((l) => l.id);
  return layerIds.length === 0
    ? []
    : [{ op: "applyPreset", layerIds, preset: name, atFrame: frame }];
}

/** 一覧の1行に添える文（長さ・中の値）。 */
export function presetSummary(p: PresetInfo): string {
  const kinds = [
    ...new Set(p.properties.map((q) => q.path.split("/").pop() ?? q.path)),
  ];
  return `${p.durationSec.toFixed(2).replace(/\.?0+$/, "")} 秒・${kinds.map(propWord).join("・")}`;
}

const WORDS: Record<string, string> = {
  position: "位置",
  scale: "大きさ",
  rotation: "回転",
  rotationX: "X 回転",
  rotationY: "Y 回転",
  opacity: "不透明度",
  anchor: "アンカー",
  timeRemap: "タイムリマップ",
};

function propWord(k: string): string {
  return WORDS[k] ?? k;
}
