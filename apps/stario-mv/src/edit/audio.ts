// 音量の画面（MV-0022 決定5）の純粋な関数＝フェードと音量をそろえる取引を組み立てる。
// ⚠️ 書くのは取引（`fadeAudio`・`normalizeLoudness`）＝外部 AI と同じ道。キーを書く中身と、測るのは Rust。
import { hasSound } from "./props";
import type { Layer, Op } from "./types";

/** 画面のボタンで付けるフェードの長さ（秒）。長さを変えたいときは外部 AI か、キーを直接動かす。 */
export const FADE_SEC = 1;

/** 入り（`in`）か終わり（`out`）のフェード。音を持たない・錠のかかったレイヤーは null。長さは見える範囲を超えない。 */
export function fadeOp(
  l: Layer | null | undefined,
  side: "in" | "out",
  fps: number,
): Op | null {
  if (!l || !hasSound(l) || l.locked) return null;
  const frames = Math.min(
    Math.max(1, Math.round(FADE_SEC * fps)),
    l.outFrame - l.inFrame,
  );
  if (frames < 1) return null;
  return side === "in"
    ? { op: "fadeAudio", layerId: l.id, inFrames: frames }
    : { op: "fadeAudio", layerId: l.id, outFrames: frames };
}

/** 音量をそろえる（目標は既定の -14 LUFS＝Rust の `DEFAULT_LOUDNESS`）。音を持たない・錠のかかったレイヤーは null。 */
export function normalizeOp(l: Layer | null | undefined): Op | null {
  if (!l || !hasSound(l) || l.locked) return null;
  return { op: "normalizeLoudness", layerId: l.id };
}

/** コンポジションの fps（無ければ 30）。 */
export function fpsOf(
  c: { fps: { num: number; den: number } } | null | undefined,
): number {
  return c ? c.fps.num / c.fps.den : 30;
}
